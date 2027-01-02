// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Playlist arrangement authoring. Preview and apply consume the same native project.
mod bass_tracker;
pub(crate) mod band;
mod band_plan;
pub(crate) mod clip_edit;
pub(crate) mod chord_chart;
pub(crate) mod drafts;
mod drums;
mod editor;
mod guide;
mod meter;
mod midi;
mod music;
pub(crate) mod note_editor;
pub(crate) mod performance;
mod player_edit;
pub(crate) mod quick;
mod rhythm_match;
mod sequence;
mod sound_setup;
pub(crate) mod styles;
mod timeline;
use ml_pure_player::studio_packs as packs;
mod voicing;
mod workbench;
mod workspace;
use crate::{
    app::{App, State},
    dialog::Body,
    history::{self, Snap, Tail},
    playlist as pl,
};
pub use editor::paint;
use music::{GENRES, ROLES, SOUNDS};
use os_model::{
    Channel, ChannelKind, Clip, ClipSource, Pattern, Project, TimeMarker, timeline::Chord,
};
use serde::{Deserialize, Serialize};
use std::sync::mpsc;
const PLAYERS: usize = 5;
const BEAT: usize = PLAYERS;
// Three-player projects predate the synth and guitar lanes.
fn player_array<'de, D, T>(d: D) -> Result<[T; PLAYERS], D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    let values = Vec::<T>::deserialize(d)?;
    if values.len() != 3 && values.len() != PLAYERS {
        return Err(serde::de::Error::custom("Invalid Arranger player count"));
    }
    let mut values = values.into_iter();
    Ok(std::array::from_fn(|_| values.next().unwrap_or_default()))
}
mod link_role {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(role: &usize, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(match *role {
            super::BEAT => 3,
            3 => 4,
            4 => 5,
            n => n,
        } as u64)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
        Ok(match usize::deserialize(d)? {
            3 => super::BEAT,
            4 => 3,
            5 => 4,
            n => n,
        })
    }
}
const SECTION_TYPES: &[&str] = &["Intro","Verse","Verse 1","Verse 2","Pre-chorus","Chorus","Chorus 2","Bridge","Fill","Breakdown","Build","Drop","Outro"];
pub const BAND_VISIBLE: &str = "visible_arranger-band";
pub const HARMONY_VISIBLE: &str = "visible_arranger-harmony-source";
pub const QUICK_VISIBLE: &str = "visible_arranger-quick-parts";
pub const VISIBLE: &str = "visible_playlist-arranger";
pub const NOTES_VISIBLE: &str = "visible_arranger-note-editor";
pub const TOOLS_VISIBLE: &str = "visible_arranger-performance-tools";
pub const CLIP_TOOLS_VISIBLE: &str = "visible_arranger-clip-tools";
pub const PLAYBACK_VISIBLE: &str = "visible_arranger-playlist-playback";
pub const DRUMS_VISIBLE: &str = "visible_arranger-drum-parts";
pub const MIX_VISIBLE: &str = "visible_arranger-player-mix";
pub const CHART_VISIBLE: &str = "visible_arranger-shared-chord-chart";
// Keep existing player-line visibility preferences when moving them to their own lane.
pub const ARRANGEMENT_VISIBLE: &str = "visible_arranger-chord-chart-player-lines";
pub const OVERVIEW_VISIBLE: &str = "visible_arranger-song-overview";
pub const MIDI_VISIBLE: &str = "visible_arranger-midi-phrases";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Section {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clip_group: Option<u16>,
    #[serde(default)]
    clip_muted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    playlist_timing: Option<(i64, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repeat_cycle: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    drum_source: Option<(Pattern,bool)>,
    #[serde(skip)]
    held: [Option<Pattern>; PLAYERS],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    midi_phrase: Option<String>,
    #[serde(default)]
    direction: performance::Direction,
    name: String,
    bars: u32,
    mask: u8,
    #[serde(deserialize_with = "player_array")]
    seeds: [u32; PLAYERS],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Link {
    #[serde(skip)]
    normalize: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clip: Option<Clip>,
    number: u16,
    section: usize,
    #[serde(with = "link_role")]
    role: usize,
    digest: String,
    track: u16,
    placements: Vec<(u32, u32)>,
    sound: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Settings {
    #[serde(default)]
    edition: u8,
    #[serde(default)]
    grid: meter::Grid,
    #[serde(default)]
    ppq: u16,
    genre: usize,
    mask: u8,
    #[serde(deserialize_with = "player_array")]
    sound: [usize; PLAYERS],
    #[serde(default)]
    player_volume: [Option<u8>; PLAYERS],
    #[serde(default)]
    bank_patch: [Option<ml_pure_player::catalog::BankPreset>; PLAYERS],
    #[serde(default)]
    player_route: [Option<u16>; PLAYERS],
    #[serde(default)]
    pieces: ml_pure_player::drummer::Pieces,
    source: Option<u16>,
    // Track, source, start and length of guides picked directly in the Playlist.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    clip_guides: Vec<(u16, ClipSource, u32, u32)>,
    rhythm: Option<u16>,
    pattern: Option<u16>,
    mode: usize,
    exact: bool,
    key: usize,
    progression: usize,
    #[serde(default)]
    custom_form: bool,
    #[serde(default)]
    manual_bars: bool,
    #[serde(default)]
    no_parts: bool,
    sections: Vec<Section>,
    links: Vec<Link>,
    start: u32,
    length: u32,
    locked: Vec<(u32, String)>,
    #[serde(default)]
    written: Vec<Chord>,
    #[serde(default)]
    markers: Vec<TimeMarker>,
    #[serde(default)]
    inputs: Vec<String>,
    #[serde(default)]
    detached: Vec<(usize, usize)>,
    #[serde(default)]
    sequence: Option<u16>,
    #[serde(default = "normal_follow")]
    follow: u8,
    #[serde(default)]
    ignore_arranger_chords: bool,
    #[serde(default)]
    chart_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scale: Option<usize>,
    #[serde(default)]
    guide_arr: Option<u16>,
    #[serde(default)]
    #[serde(deserialize_with = "player_array")]
    player_guides: [Option<u16>; PLAYERS],
    #[serde(default)]
    #[serde(deserialize_with = "player_array")]
    output: [Destination; PLAYERS],
    #[serde(default)]
    #[serde(deserialize_with = "player_array")]
    external: [Option<u16>; PLAYERS],

    #[serde(default)]
    song_form: u8,
    #[serde(default)]
    focus: (usize, usize),
}
fn normal_follow() -> u8 {
    1
}
impl Settings {
    fn clear_parts(&mut self) {
        // Section-based editors still keep a placeholder for their selection state.
        self.no_parts = true;
        self.custom_form = true;
        self.sections = vec![Section {
            clip_group: None,
            clip_muted: false,
            playlist_timing: None,
            repeat_cycle: None,
            drum_source: None,
            held: Default::default(),
            midi_phrase: None,
            direction: Default::default(),
            name: String::new(),
            bars: 1,
            mask: 0,
            seeds: [0; PLAYERS],
        }];
    }
    fn player_guide(&self, role: usize) -> Option<u16> {
        if self.edition >= 3 {
            self.player_guides[role]
        } else {
            self.player_guides[role].or(self.rhythm)
        }
    }
    fn sections(&mut self) {
        self.custom_form = false;
        self.manual_bars = false;
        self.no_parts = false;
        let names = if self.mode == 0 {
            vec!["Verse", "Chorus"]
        } else if self.mode == 2 && self.edition >= 3 {
            match self.song_form {
                1 => vec!["Intro", "Verse", "Chorus", "Bridge", "Chorus", "Outro"],
                2 => vec![
                    "Intro",
                    "Build",
                    "Drop",
                    "Breakdown",
                    "Build",
                    "Drop",
                    "Outro",
                ],
                3 => vec!["Intro", "Verse", "Chorus", "Outro"],
                4 => vec!["Verse", "Verse", "Bridge", "Verse"],
                5 => vec!["Verse", "Verse", "Chorus", "Verse", "Chorus", "Bridge"],
                _ => vec!["Intro", "Verse", "Chorus", "Verse", "Chorus", "Outro"],
            }
        } else if self.genre >= 5 {
            vec!["Intro", "Build", "Drop", "Breakdown"]
        } else {
            vec!["Intro", "Verse", "Chorus", "Outro"]
        };
        self.sections = names
            .into_iter()
            .map(|s| Section {
                clip_group: None,
                clip_muted: false,
                playlist_timing: None,
                repeat_cycle: None,
                drum_source: None,
                held: Default::default(),
                midi_phrase: None,
                direction: performance::Direction { drums: Some(Default::default()), rhythm_id: (self.edition >= 5).then(|| performance::starter(self.genre, s)), ..Default::default() },
                name: s.into(),
                bars: 4,
                mask: 31,
                seeds: [0; PLAYERS],
            })
            .collect()
    }
    fn valid(&self) -> bool {
        self.genre < 8
            && self.mode < 3
            && self.key < 12
            && self.scale.is_none_or(|i| i < music::SCALES.len())
            && !self.sections.is_empty()
            && self.sections.len() <= 64
            && self.progression < 4
            && self
                .links
                .iter()
                .all(|l| l.section < self.sections.len() && l.role <= BEAT)
            && self
                .sections
                .iter()
                .all(|s| s.bars > 0 && s.bars <= if self.manual_bars { 8192 } else { 128 })
            && self
                .sound
                .iter()
                .enumerate()
                .all(|(r, &i)| i < SOUNDS[r].len())
    }
    fn duration(&self, bar: u32) -> u32 {
        if self.sections.iter().any(|s| s.playlist_timing.is_some()) && !self.fits_guide() {
            self.ranges(bar).iter().map(|r| r.1).max().unwrap_or(self.start).saturating_sub(self.start)
        } else if self.fits_guide() {
            self.length
        } else {
            self.grid
                .advance(self.start, self.sections.iter().map(|s| s.bars).sum(), bar)
                - self.start
        }
    }
    fn ranges(&self, bar: u32) -> Vec<(u32, u32)> {
        self.display_ranges(bar, None)
    }
    fn fits_guide(&self) -> bool {
        self.mode == 0 && self.length > 0 && !self.manual_bars
    }
    fn bar_counts(&self, bar: u32) -> Vec<u32> {
        self.ranges(bar)
            .into_iter()
            .map(|(start, end)| {
                if start >= end {
                    1
                } else {
                    self.grid
                        .number(end - 1, bar)
                        .saturating_sub(self.grid.number(start, bar))
                        + 1
                }
            })
            .collect()
    }
    fn set_section_bars(&mut self, index: usize, bars: u32, bar: u32) {
        self.sections[index].bars = bars;
        if let Some((gap, length)) = self.sections[index].playlist_timing {
            let start = self.ranges(bar)[index].0;
            let resized = self.grid.advance(start, bars, bar).saturating_sub(start).max(1);
            self.sections[index].playlist_timing = Some((gap, resized));
            if let Some((next_gap, _)) = self.sections.get_mut(index + 1).and_then(|s| s.playlist_timing.as_mut()) {
                *next_gap = next_gap.saturating_add(i64::from(length) - i64::from(resized));
            }
        }
    }
    fn display_ranges(&self, bar: u32, preview: Option<(usize, u32)>) -> Vec<(u32, u32)> {
        let fitted = (preview.is_some() && self.fits_guide()).then(|| self.bar_counts(bar));
        let bars = |i: usize| {
            preview.filter(|p| p.0 == i).map_or_else(
                || fitted.as_ref().map_or(self.sections[i].bars, |v| v[i]),
                |p| p.1,
            )
        };
        let total: u32 = (0..self.sections.len()).map(bars).sum();
        let fixed = self.fits_guide() && preview.is_none();
        let end = if fixed {
            self.start.saturating_add(self.length)
        } else {
            self.grid.advance(self.start, total, bar)
        };
        if !fixed {
            let mut start = self.start;
            return (0..self.sections.len())
                .map(|i| {
                    let timing = self.sections[i].playlist_timing;
                    if let Some((gap,_)) = timing { start = i64::from(start).saturating_add(gap).clamp(i64::from(self.start),i64::from(u32::MAX)) as u32; }
                    let stop = if let Some((_,length)) = timing.filter(|_| !preview.is_some_and(|(row,_)|row == i)) {
                        start.saturating_add(length)
                    } else { self.grid.advance(start,bars(i),bar) };
                    let range = (start, stop);
                    start = if preview.is_some_and(|(row, _)| row == i)
                        && let Some((_, length)) = timing
                        && self.sections.get(i + 1).is_some_and(|s| s.playlist_timing.is_some())
                    {
                        start.saturating_add(length)
                    } else {
                        stop
                    };
                    range
                })
                .collect();
        }
        let lines = self.grid.lines(self.start, end, bar);

        let mut cumulative = 0;
        let mut start = self.start;
        self.sections
            .iter()
            .enumerate()
            .map(|(i, _)| {
                cumulative += bars(i);
                let stop = if cumulative == total {
                    end
                } else {
                    let index = lines.len() * cumulative as usize / total as usize;
                    lines.get(index).copied().unwrap_or(end)
                };
                let range = (start, stop);
                start = stop;
                range
            })
            .collect()
    }
}
#[derive(Default, Serialize, Deserialize)]
struct PlayerSessions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style_genre: Option<usize>,
    players: [Option<Settings>; PLAYERS],
    focus: usize,
}

fn session_data(project: &Project) -> Option<&str> {
    project.arrangement()?.timeline.arranger.as_deref()
}

pub(crate) fn playback_channels(project: &Project) -> [Option<u16>; PLAYERS] {
    let mut ids = [None; PLAYERS];
    let Some(data) = session_data(project) else { return ids; };
    let mut collect = |cfg: &Settings, role: usize| {
        if cfg.mask & (1 << role) != 0 {
            ids[role] = cfg.external[role].or_else(|| cfg.links.iter().filter(|l| l.role == role)
                .find_map(|l| project.pattern(l.number)?.notes.first().map(|n| n.channel)));
        }
    };
    if let Ok(players) = serde_json::from_str::<PlayerSessions>(data) {
        for (role, cfg) in players.players.iter().enumerate() {
            if let Some(cfg) = cfg { collect(cfg,role); }
        }
    } else if let Ok(cfg) = serde_json::from_str::<Settings>(data) {
        for role in 0..PLAYERS { collect(&cfg, role); }
    }
    ids
}

fn read_settings(data: Option<&str>, role: Option<usize>) -> Option<Settings> {
    let data = data?;
    let settings = if let Some(role) = role {
        serde_json::from_str::<PlayerSessions>(data).ok()?.players.get_mut(role)?.take()
    } else {
        serde_json::from_str::<Settings>(data).ok()
    }?;
    settings.valid().then_some(settings)
}

fn write_settings(
    arrangement: &mut os_model::Arrangement,
    settings: Settings,
    role: Option<usize>,
    style_genre: Option<usize>,
) -> Result<(), String> {
    let data = if let Some(role) = role {
        let mut sessions = arrangement.timeline.arranger.as_deref()
            .and_then(|data| serde_json::from_str::<PlayerSessions>(data).ok())
            .unwrap_or_default();
        sessions.focus = role;
        if let Some(genre) = style_genre { sessions.style_genre = Some(genre); }
        sessions.players[role] = Some(settings);
        serde_json::to_string(&sessions)
    } else {
        serde_json::to_string(&settings)
    };
    arrangement.timeline.arranger = Some(data.map_err(|error| error.to_string())?);
    Ok(())
}

struct ParkedPlayer {
    settings: Settings,
    updating: bool,
    section: usize,
    bar: u32,
    deleted: Vec<Link>,
    touched: Vec<(usize, performance::CellEdit)>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Destination {
    #[default]
    Both,
    Internal,
    Playlist,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picker {
    ClipTools,
    Harmony,
    Tonic,
    Scale(usize),
    Bank,
    Mixer,
    Band,
    SectionType,
    Style,
    Form,
    Groove,
    Drum(drums::Control),
    Fills,
    Ghosts,
    Technique,
    Density,
    Brush,
    Monitor,
    Piece,
    Activity(usize),
    Feel,
    Meter,
    Part,
    FillGroove,
    RhythmFamilies(bool),
    LibraryClips(bool, usize),
    LibrarySearch(bool),
    Midi,
    Presets(bool, usize),
    Scope(bool),
    SongEdit,
    Options,
    Output,
    Instrument,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollList { Styles, Filters, Notes, Packs, Menu }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerTab {
    Instrument,
    Drums,
    Styles,
    Edit,
    Chart,
    Overview,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Band(band::Action),
    PlayerTab(PlayerTab),
    Chart(chord_chart::Hit),
    OverviewPart(usize, Option<u32>),
    DrumPreset(bool),
    HearTransition(bool),
    EditSectionNotes(usize),
    Notes(note_editor::Hit),
    PlaylistTransport,
    UndoSection,
    RedoSection,
    CopySection,
    CutSection,
    PasteSection,
    SectionType(usize),
    SplitSection,
    Menu(Option<Picker>),
    SearchCaret(usize),
    Select(Picker, usize),
    Locate(usize, u32),

    Home,
    SongForm,
    QuickApply,
    FocusPitch(u16),
    Rename,
    FinishRename(bool),
    ClearFilters,
    Resize(usize, u16),
    ClipEdge(usize, bool),
    ResizeClip(bool, u32),
    SetBars(u32),
    MoveNote(u32, u8, u16, u32, u8, u16),
    HitDrum(u16),
    PieceMenu(u16),
    FitSong,
    ZoomSong(i8),
    PanSong(u32, u32),
    SongZoomEdge { right: bool, edge: u32, fixed: u32, total: u32, width: u32 },
    SongViewport(u32, u32),
    ScrollTo(u32),
    SectionMenu(usize),
    AskPhrase(Picker, usize),
    ApplyPhrase(u8),
    ImportMidi,
    ImportBassAudio,
    Workbench(workbench::Hit),
    Styles(styles::Hit),
    TimelineArea,
    TimelineSpan(u32, u32),
    ListArea(ScrollList, usize, usize),
    ListThumb(ScrollList, usize, u32, usize),
    ListOffset(ScrollList, usize),
    PatternBar(i8),
    DropStyle(usize),
    DropStyleAt(u32),
    MoveClip(u32, bool),
    SliceClip(u32),
    ClipTool(bool),
    SelectTool,
    TimelineTool(pl::PlTool),
    ClipLane,
    Selection(clip_edit::Action),
    NudgeClip(i8),
    TogglePlaylistPlayback,
    ResetArranger(bool),
    LoadMidi(usize),
    MigratePlayers,
    LoopSection,
    AddSection,
    RemoveSection,
    MoveTo(usize),
    ScrollSong(i8),
    PlayerVolume(u8),
    VolumeKnob,
    BrowseBank,
    SharedBank(usize),
    StrengthKnob,
    Strength(u8),
    PlayerGuide,
    Groove,
    Fills,
    Ghosts,
    GridCell(u32, u8, u16, bool),
    BarMove(i8),
    SoundsPage,
    PackDownload(usize),
    PackCheck(usize),
    PackCore,
    PackAll,
    PackInstall,
    PackLater,
    OriginalMidi,
    BundledPreview,
    Performances,
    Choose(usize),
    Role(usize),
    Technique,
    Dynamics,
    Density,
    Keep,
    CueStep(u8),
    CueMode,
    Mode(usize),
    Genre(usize),
    Player(usize),
    Sound(usize),
    Preview,
    PreviewBar,
    Apply,
    Close,
    Stop,
    Previous,
    Page(bool),
    PickSection(usize),
    SectionName,
    Follow,
    Section,
    SectionBars(i8),
    Duplicate,
    Move,
    SectionRole(usize),
    Variation(usize),
    Source,
    Rhythm,
    Pattern,
    Exact,
    Key,
    Progression,
    Lock,
    Bar,
    ChordRoot,
    ChordQuality,
    Solo(usize),
    MutePlayer(usize),
    GuideListen(u16, bool),
    Unlink(usize),
}
struct SectionState {
    selected: Option<u64>,
    cursor: Option<u32>,
    cfg: Settings,
    deleted: Vec<Link>,
    touched: Vec<(usize,performance::CellEdit)>,
    section: usize,
    bar: u32,
}
#[derive(Clone, Copy)]
pub(crate) enum DragLabel {
    Style(usize),
    Section(usize, bool),
}
pub struct Form {
    pub(crate) band: Option<band::View>,
    notes: note_editor::View,
    pub(crate) drag_label: Option<DragLabel>,
    section_undo: Vec<SectionState>,
    section_redo: Vec<SectionState>,
    workbench: workbench::View,
    styles: styles::Browser,
    copied_section: Option<(usize, Section, Vec<(usize, String)>)>,
    player_tab: PlayerTab,
    chord_editor: chord_chart::View,
    host_tick: Option<u32>,
    lane_scroll: [Option<usize>; PLAYERS],
    style_genre: usize,
    last_section_click: Option<(usize, std::time::Instant, f32, f32)>,
    independent: bool,
    parked: [Option<ParkedPlayer>; PLAYERS],
    workspace: bool,
    shared_banks: Vec<std::path::PathBuf>,
    bank_presets: Vec<ml_pure_player::catalog::BankPreset>,
    picker: Option<Picker>,
    picker_page: usize,
    rhythm_search: crate::dialog::Field,
    brush: [usize; PLAYERS],
    touched: Vec<(usize, performance::CellEdit)>,
    focus_pitch: [Option<u16>; PLAYERS],
    quick_add: bool,
    needs_score: bool,
    draft_links: Vec<Link>,
    preview_from: Option<u32>,
    queued_take: Option<std::time::Instant>,
    pack_status: Vec<String>,
    welcome: bool,
    pack_page: usize,
    checked: Vec<usize>,
    pack_refresh: std::time::Instant,
    packs_page: bool,
    performance_page: bool,
    edit_role: usize,
    cue_mode: u8,
    cfg: Settings,
    section: usize,
    guide: guide::Guide,
    timeline: timeline::Tracker,
    worker: Option<mpsc::Receiver<Result<guide::Guide, String>>>,
    draft: Option<Project>,
    previous: Option<(Settings, Project)>,
    monitor: usize,
    loop_section: bool,
    fit_song: bool,
    view_bar: u32,
    zoom_bars: u32,
    resize_preview: Option<(usize, u32)>,
    pub(crate) edge_preview: Option<u32>,
    move_preview: Option<usize>,
    style_place_preview: Option<u32>,
    clip_move_preview: Option<(u32, u32)>,
    slicing: bool,
    pub(crate) select_tool: bool,
    pub(crate) extra_tool: Option<pl::PlTool>,
    selected: Option<u64>,
    paste_tick: Option<u32>,
    pub(crate) marquee: Option<os_ui::Rect>,
    clip_buffer: Option<(usize, Vec<clip_edit::Copied>)>,
    draft_dirty: bool,
    confirm_reset: bool,
    menu_position: Option<(f32, f32)>,
    phrase: Option<(Picker, usize)>,
    preview_tick: Option<u32>,
    tap_voice: Option<(usize, u16, std::time::Instant)>,
    filters: [usize; 3],
    pub(crate) rename: Option<crate::dialog::Field>,
    deleted: Vec<Link>,
    piece_undo: Option<(usize, ml_pure_player::drummer::Pieces, Option<ml_pure_player::catalog::BankPreset>, Option<u16>)>,
    solo: Option<usize>,
    muted_players: [bool; PLAYERS],
    guide_listen: Option<(u16, bool)>,
    message: String,
    analysis_error: Option<String>,
    origin: u16,
    origin_session: Option<String>,
    bar: u32,
    bar_index: u32,
    sections_page: bool,
    chart: Vec<Chord>,
    source_name: String,
    rhythm_name: String,
    pattern_name: String,
    sequences: Vec<sequence::Source>,
    updating: bool,
}
impl Form {
    pub(crate) fn leave_controls(&mut self) {
        self.picker = None;
        self.styles.search_focus = false;
        self.notes.focused = false;
        self.chord_editor.focused = false;
    }
    pub(crate) fn chord_editor_focused(&self) -> bool {
        self.independent && self.chord_editor.focused
    }
    pub(crate) fn chord_editor_drag_at(&mut self, at: Option<u32>) {self.chord_editor.drag_at=at;}
    pub(crate) fn chord_drag(&mut self, at: Option<u32>) {
        self.chord_editor.drag_at = at.map(|tick| self.cfg.grid.floor(tick, self.bar));
    }
    pub(crate) fn note_editor_focused(&self) -> bool {
        self.player_tab == PlayerTab::Edit && self.notes.focused && note_editor::enabled(self)
    }
    fn section_state(&self) -> SectionState {
        SectionState { selected:self.selected, cursor:self.paste_tick, cfg:self.cfg.clone(), deleted:self.deleted.clone(), touched:self.touched.clone(), section:self.section, bar:self.bar_index }
    }
    fn remember_edit(&mut self, prior:SectionState) {
        self.draft_dirty = true;
        if self.section_undo.len() >= 16 {self.section_undo.remove(0);}
        self.section_undo.push(prior);
        self.section_redo.clear();
    }
    fn session_role(&self) -> Option<usize> {
        self.independent.then_some(self.edit_role)
    }

    fn settings_in(&self, project: &Project) -> Option<Settings> {
        read_settings(session_data(project), self.session_role())
    }

    pub(crate) fn inline_styles(&self) -> bool {
        self.independent && !self.welcome && crate::workspace_visibility::shown(MIDI_VISIBLE)
    }
    pub(crate) fn styles_open(&self) -> bool {
        self.inline_styles() && self.player_tab == PlayerTab::Styles && self.styles.search_focus && self.picker.is_none()
    }
    pub(crate) fn section_double_click(&mut self, index: usize, x: f32, y: f32) -> bool {
        let now = std::time::Instant::now();
        let double = self.last_section_click.is_some_and(|(previous, at, old_x, old_y)| {
            index == previous && now.duration_since(at).as_millis() < 450
                && (x - old_x).abs() <= 6. && (y - old_y).abs() <= 6.
        });
        self.last_section_click = (!double).then_some((index, now, x, y));
        double
    }
    pub(crate) fn clear_section_click(&mut self) {
        self.last_section_click = None;
    }
    pub(crate) fn tools_open(&self) -> bool {
        self.workbench.open
    }
    pub(crate) fn menu_open(&self) -> bool {
        self.picker.is_some()
    }
    pub(crate) fn rhythm_search_open(&self) -> bool {
        matches!(self.picker, Some(Picker::LibrarySearch(_) | Picker::Midi))
    }
    pub(crate) fn rhythm_search_key(
        &mut self,
        key: &winit::keyboard::Key,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) {
        let before = self.rhythm_search.text.clone();
        self.rhythm_search.key_limited(key, ctrl, alt, shift, 96);
        if self.rhythm_search.text != before {
            self.picker_page = 0;
            if self.styles_open() { self.styles.clear_selection(); }
            self.styles.page = 0;
        }
    }
    pub(crate) fn section_drag(&self) -> bool {
        self.workspace || self.independent
    }
    pub(crate) fn set_drag_preview(&mut self, resize: Option<(usize, u32)>, target: Option<usize>) {
        self.resize_preview = resize;
        self.move_preview = target;
        self.style_place_preview = None;
        self.clip_move_preview = None;
    }
    pub(crate) fn clip_drag_preview(&mut self, start: Option<u32>) {
        self.clip_move_preview = start.map(|start| {
            let (a, b) = self.cfg.ranges(self.bar)[self.section];
            (start, start.saturating_add(b - a))
        });
    }
    pub(crate) fn edits_clips(&self) -> bool { self.independent }
    fn mix_channel<'a>(&self, project: &'a Project) -> Option<&'a Channel> {
        let role = self.edit_role;
        let id = self.cfg.external[role].or_else(|| self.cfg.links.iter().filter(|l| l.role == role)
            .find_map(|l| project.pattern(l.number)?.notes.first().map(|n| n.channel)))?;
        project.channel(id)
    }
    pub(crate) fn player_volume(&self, project: &Project) -> u8 {
        self.cfg.player_volume[self.edit_role].unwrap_or_else(|| self.mix_channel(project)
            .map_or(75, |c| (c.volume * 100.).round().clamp(0., 100.) as u8))
    }
    pub(crate) fn player_route(&self, project: &Project) -> Option<u16> {
        self.cfg.player_route[self.edit_role].or_else(|| self.mix_channel(project).map(|c| c.mixer_track))
    }
    pub(crate) fn all_clips(&self) -> u64 {
        if self.cfg.no_parts { 0 } else { u64::MAX >> (64 - self.cfg.sections.len()) }
    }
    pub(crate) fn clip_selection(&self) -> u64 {
        self.selected.unwrap_or_else(||self.with_groups(1u64 << self.section)) & self.all_clips()
    }
    fn with_groups(&self, mask:u64)->u64 {
        let mut result=mask;
        for (i,s) in self.cfg.sections.iter().enumerate() {
            if mask & (1<<i)!=0 && let Some(group)=s.clip_group {
                for (j,t) in self.cfg.sections.iter().enumerate() {
                    if t.clip_group==Some(group) {result |= 1<<j;}
                }
            }
        }
        result
    }
    pub(crate) fn select_clips(&mut self, mask: u64, cursor: Option<u32>) {
        let selected = mask & self.all_clips();
        if selected != 0 && selected & (1 << self.section) == 0 {
            self.section = selected.trailing_zeros() as usize;
            self.bar_index = 0;
            self.workbench = Default::default();
            self.styles.reset_context();
        }
        self.selected = Some(selected);
        self.paste_tick = cursor;
        self.notes.focused = false;
        self.chord_editor.focused = false;
    }
    pub(crate) fn has_clips(&self) -> bool { !self.cfg.no_parts }
    pub(crate) fn slicing(&self) -> bool { self.slicing }
    pub(crate) fn clip_start(&self, index: usize) -> u32 { self.cfg.ranges(self.bar)[index].0 }
    pub(crate) fn style_drag_target(&mut self, target: Option<Hit>) {
        self.set_drag_preview(None, match target {
            Some(Hit::DropStyle(i)) => Some(i),
            _ => None,
        });
        self.style_place_preview = match target {
            Some(Hit::DropStyleAt(tick)) => Some(tick),
            _ => None,
        };
    }
    pub(crate) fn style_target_at(&self, tick: u32) -> Hit {
        if !self.cfg.no_parts
            && let Some(index) = self.cfg.ranges(self.bar).iter().rposition(|&(a, b)| (a..b).contains(&tick))
        {
            return Hit::DropStyle(index);
        }
        Hit::DropStyleAt(tick)
    }
    fn empty_placement(&self, tick: u32, ranges: &[(u32, u32)]) -> (u32, u32) {
        let previous = ranges.iter().filter(|r| r.1 <= tick).map(|r| r.1).max().unwrap_or(0);
        let next = ranges.iter().filter(|r| r.0 > tick).map(|r| r.0).min().unwrap_or(u32::MAX);
        let start = self.cfg.grid.floor(tick, self.bar).max(previous);
        let end = self.cfg.grid.advance(start, 4, self.bar).min(next);
        (start, end)
    }
    fn insert_style_section(&mut self, tick: u32, name: &str) -> Result<(), String> {
        let mut ranges = if self.cfg.no_parts { Vec::new() } else { self.cfg.ranges(self.bar) };
        if ranges.len() >= 64 {
            return Err("This player already has 64 sections.".into());
        }
        let (start, end) = self.empty_placement(tick, &ranges);
        if start >= end {
            return Err("Choose an open position in the timeline.".into());
        }
        let index = ranges.iter().position(|r| r.0 > start).unwrap_or(ranges.len());
        ranges.insert(index, (start, end));
        let section = Section {
            clip_group: None,
            clip_muted: false,
            playlist_timing: None,
            repeat_cycle: None,
            drum_source: None,
            held: Default::default(),
            midi_phrase: None,
            direction: Default::default(),
            name: name.into(),
            bars: self.cfg.grid.number(end - 1, self.bar) - self.cfg.grid.number(start, self.bar) + 1,
            mask: 1 << self.edit_role,
            seeds: [0; PLAYERS],
        };
        if self.cfg.no_parts {
            self.cfg.sections[0] = section;
            self.cfg.no_parts = false;
        } else {
            self.cfg.sections.insert(index, section);
        }
        self.cfg.start = ranges.iter().map(|r| r.0).min().unwrap();
        self.cfg.manual_bars = true;
        self.cfg.custom_form = true;
        let mut previous = self.cfg.start;
        for (section, (start, end)) in self.cfg.sections.iter_mut().zip(ranges) {
            section.playlist_timing = Some((i64::from(start) - i64::from(previous), end - start));
            previous = end;
        }
        for link in &mut self.cfg.links {
            link.section += usize::from(link.section >= index);
        }
        for (section, _) in &mut self.cfg.detached {
            *section += usize::from(*section >= index);
        }
        for (section, _) in &mut self.touched {
            *section += usize::from(*section >= index);
        }
        self.selected=None; self.paste_tick=None;
        self.section = index;
        self.bar_index = 0;
        Ok(())
    }
    pub(crate) fn legacy_drum_kit(&self) -> Option<usize> {
        (self.cfg.bank_patch[0].is_none() && self.cfg.external[0].is_none() && self.cfg.sound[0] < 4).then_some(self.cfg.sound[0])
    }
    fn song_bars(&self) -> u32 {
        self
            .cfg
            .grid
            .number(self.cfg.start.saturating_add(self.cfg.duration(self.bar)).saturating_sub(1), self.bar)
            .saturating_sub(self.cfg.grid.number(self.cfg.start, self.bar))
            + 1
    }
    fn song_bounds(&self, s: &State) -> (u32, u32, u32) {
        if !self.independent {
            let bars = self.song_bars();
            return (self.cfg.start, bars, bars);
        }
        let playlist_end = s.project.arrangement().into_iter()
            .flat_map(|a| a.clips.iter().chain(&a.timeline.arranger_clips))
            .map(Clip::end).max().unwrap_or(0);
        let player_end = if self.cfg.no_parts { 0 } else {
            self.cfg.start.saturating_add(self.cfg.duration(self.bar))
        };
        let chord_end = s.project.arrangement().into_iter().flat_map(|a| &a.timeline.arranger_chords)
            .map(|c| c.end()).max().unwrap_or(0);
        let end = playlist_end.max(player_end).max(chord_end)
            .max(self.chord_editor.overview_end(s)).max(self.cfg.start);
        let used = self.cfg.grid.number(end.saturating_sub(1), self.bar);
        let limit = self.cfg.grid.number(u32::MAX - 1, self.bar);
        (0, used.saturating_add(8).max(32).min(limit), used.saturating_add(32).max(256).min(limit))
    }
    fn view_start(&self, s: &State) -> u32 {
        if self.fit_song { 0 } else { self.view_bar.min(self.song_bounds(s).2.saturating_sub(self.zoom_bars)) }
    }
    fn phrase_name(&self) -> &str {
        match self.phrase {
            Some((Picker::Presets(_, g), i)) => {
                &performance::player_preset(g, self.edit_role, i).name
            }
            Some((Picker::LibraryClips(..) | Picker::LibrarySearch(_), i)) => {
                &performance::rhythm_library()[i].name
            }
            _ => "Match current groove",
        }
    }
    fn section_label(&self) -> String {
        format!(
            "{} · {}",
            self.section + 1,
            self.cfg.sections[self.section].name
        )
    }
    fn reveal_bar(&mut self) {
        let tick = self.cfg.bar_cursor(self.section, self.bar_index, self.bar);
        self.reveal_tick(tick);
    }
    fn reveal_tick(&mut self, tick: u32) {
        let origin = if self.independent { 0 } else { self.cfg.start };
        let index = self.cfg.grid.number(tick, self.bar)
            .saturating_sub(self.cfg.grid.number(origin, self.bar));
        if index < self.view_bar || index >= self.view_bar.saturating_add(self.zoom_bars) {
            self.view_bar = index;
        }
    }
    pub(crate) fn section_bars(&self, i: usize) -> u32 {
        if self.cfg.fits_guide() {
            self.cfg.bar_counts(self.bar)[i]
        } else {
            self.cfg.sections[i].bars
        }
    }
    fn index_draft(&mut self) {
        self.draft_links = self
            .draft
            .as_ref()
            .and_then(|project| self.settings_in(project))
            .map(|s| s.links)
            .unwrap_or_default();
    }
    pub(crate) fn strength(&self) -> u8 {
        self.cfg.sections[self.section].direction.strength[self.edit_role]
    }
}
fn selection(s: &State, track: Option<u16>) -> Option<(u32, u32)> {
    if let Some(r) = s.project.playlist_loop.filter(|(a, b)| a < b) {
        return Some(r);
    }
    let clips = pl::clips(s);
    let range = |items: Vec<&Clip>| {
        Some((
            items.iter().map(|c| c.position).min()?,
            items.iter().map(|c| c.end()).max()?,
        ))
    };
    range(
        s.playlist
            .sel
            .iter()
            .filter_map(|i| clips.get(*i))
            .filter(|c| track.is_none_or(|t| t == c.track))
            .collect(),
    )
    .or_else(|| range(clips.iter().filter(|c| Some(c.track) == track).collect()))
}
fn player_selection(s: &State, track: u16) -> Option<(u32, u32)> {
    let clips = pl::clips(s);
    let is_guide = |c: &Clip| {
        c.track == track && !c.muted && pl::source_kind(s, c.source) != pl::PickKind::Automation
    };
    let extent = |items: &[&Clip]| {
        Some((items.iter().map(|c| c.position).min()?, items.iter().map(|c| c.end()).max()?))
    };
    let eligible: Vec<_> = clips.iter().filter(|c| is_guide(c)).collect();
    if let Some((lo, hi)) = s.project.playlist_loop.filter(|(lo, hi)| lo < hi) {
        let overlap: Vec<_> = eligible.iter().copied().filter(|c| c.end() > lo && c.position < hi).collect();
        if let Some((a, b)) = extent(&overlap) {
            return Some((a.max(lo), b.min(hi)));
        }
    }
    let selected: Vec<_> = s.playlist.sel.iter().filter_map(|&i| clips.get(i)).filter(|c| is_guide(c)).collect();
    extent(&selected).or_else(|| extent(&eligible))
}

fn refresh_sources(s: &State, f: &mut Form) {
    f.source_name = f
        .cfg
        .source
        .map(|t| pl::track_name(s, t))
        .unwrap_or_else(|| "Chord Chart".into());
    f.rhythm_name = f
        .cfg
        .rhythm
        .map(|t| pl::track_name(s, t))
        .unwrap_or_else(|| "Style groove".into());
    f.pattern_name = f
        .cfg
        .sequence
        .and_then(|id| {
            f.sequences
                .iter()
                .find(|s| s.id == id)
                .map(|s| s.name.clone())
        })
        .or_else(|| {
            f.cfg.pattern.and_then(|n| {
                s.project
                    .pattern(n)
                    .map(|p| p.name.clone().unwrap_or_else(|| format!("Pattern {n}")))
            })
        })
        .unwrap_or_else(|| "Select pattern".into());
    f.analysis_error = None;
    f.timeline.pending = None;
    f.timeline.stamp = None;
    f.guide = Default::default();
    if timeline::active(f) {
        let stamp = timeline::stamp(s, &f.cfg);
        f.timeline.stamp = Some(stamp);
        f.timeline.checked = Some(std::time::Instant::now());
        if let Some((_, g)) = f.timeline.cache.as_ref().filter(|(id,_)| *id == stamp) {
            f.guide = g.clone();
            f.worker = None;
            timeline::infer(f);
        } else {
            f.worker = guide::playlist(s, &f.cfg);
        }
    } else if timeline::available(f) && f.cfg.chart_only {
        f.worker = None;
    } else {
        f.worker = guide::analyze(s, &f.cfg, &f.sequences, None);
    }
}
#[cfg(test)]
fn open(app: &mut App, track: Option<u16>, mask: u8) {
    open_workspace(app, track, mask, false, None);
}

pub(crate) fn open_players(app: &mut App, track: Option<u16>, mask: u8) {
    if track.is_none() && let Some(pending) = &mut app.state.playlist.arranger_pending {
        pending.open_after = true;
        return;
    }
    open_workspace(app, track, mask, track.is_none() || mask.count_ones() == 1, None);
}

fn initial_settings(s: &State, track: Option<u16>, selected: Option<u16>, mask: u8, range: Option<(u32, u32)>) -> Settings {
    let mut cfg = Settings {
        edition: 5,
        grid: Default::default(),
        ppq: s.project.ppq.max(1),
        genre: 0,
        mask,
        bank_patch: Default::default(),
        player_volume: [None; PLAYERS],
        player_route: [None; PLAYERS],
        sound: [5, 0, 0, 0, 0],
        pieces: Default::default(),
        source: selected,
        clip_guides: Vec::new(),
        rhythm: selected,
        pattern: Some(s.pattern),
        mode: if range.is_some() && track.is_none_or(|t| pl::clips(s).iter().any(|c| c.track == t))
        {
            0
        } else {
            2
        },
        exact: true,
        key: 0,
        progression: 0,
        custom_form: false,
        manual_bars: false,
        no_parts: false,
        sections: Vec::new(),
        links: Vec::new(),
        start: range.map_or(0, |r| r.0),
        length: range.map_or(0, |r| r.1 - r.0),
        locked: Vec::new(),
        written: vec![],
        markers: vec![],
        inputs: vec![],
        detached: vec![],
        sequence: None,
        player_guides: [selected; PLAYERS],
        output: Default::default(),
        external: [None; PLAYERS],
        song_form: 0,
        focus: (0, 0),
        follow: 0,
        ignore_arranger_chords: false,
        chart_only: false,
        scale: None,
        guide_arr: s.project.arrangement().map(|a| a.number),
    };
    cfg.sections();
    cfg
}

fn open_workspace(app: &mut App, track: Option<u16>, mask: u8, prefer_players: bool, clip: Option<(u32, u32)>) {
    if !crate::workspace_visibility::shown(VISIBLE) {
        return;
    }
    if app.arranger_open() {
        focus_open_arranger(app,track,mask,clip);
        return;
    }
    let s = &app.state;
    let selected = track.or_else(|| {
        s.playlist
            .sel
            .first()
            .and_then(|i| pl::clips(s).get(*i))
            .map(|c| c.track)
    });
    let range = clip.or_else(|| selection(s, selected));
    let mut cfg = initial_settings(s, track, selected, mask, range);
    let data = session_data(&s.project);
    let legacy = read_settings(data, None);
    let saved_players = data.and_then(|data| serde_json::from_str::<PlayerSessions>(data).ok());
    let mut working = drafts::read(&s.project);
    let independent = saved_players.is_some() || (prefer_players && legacy.is_none());
    let saved_focus = working.focus.or_else(|| saved_players.as_ref().map(|sessions| sessions.focus))
        .unwrap_or(0).min(PLAYERS - 1);
    let recent_focus = s.playlist.arranger_focus
        .filter(|(arrangement, _, _)| Some(*arrangement) == s.project.arrangement().map(|a| a.number));
    let selected_part = s.playlist.sel.iter()
        .filter_map(|&i| pl::clips(s).get(i))
        .find_map(|clip| {
            saved_players.as_ref()?.players.iter().flatten()
                .flat_map(|cfg| &cfg.links)
                .find(|link| clip.source == ClipSource::Pattern(link.number) && link.role < PLAYERS)
                .map(|link| (link.role, link.section))
        });
    let focus = if track.is_some() && mask.count_ones() == 1 {
        (mask.trailing_zeros().min(4) as usize, 0)
    } else {
        selected_part.or(recent_focus.map(|(_, role, section)| (role.min(4), section)))
            .unwrap_or((saved_focus, 0))
    };
    let saved = if independent {
        let saved = playlist_player(&s.project,focus.0);
        cfg = fresh_player(s, cfg, focus.0, track, clip);
        saved
    } else {
        legacy
    };
    let updating = saved.is_some();
    if let Some(saved) = saved {
        cfg = saved;
        for role in 0..PLAYERS {
            if cfg.external[role].is_some() {
                if let Some(channel) = cfg.links.iter().filter(|l| l.role == role).find_map(|l| {
                    s.project
                        .pattern(l.number)?
                        .notes
                        .first()
                        .map(|n| n.channel)
                }) {
                    cfg.external[role] = Some(channel);
                }
            }
        }
    }
    let player_focus = focus;
    let single = track.is_some() && mask.count_ones() == 1;
    let requested = mask.trailing_zeros().min(4) as usize;
    let clip_link = s
        .playlist
        .sel
        .iter()
        .filter_map(|&i| pl::clips(s).get(i))
        .filter(|c| track.is_none_or(|t| c.track == t))
        .find_map(|c| {
            cfg.links
                .iter()
                .find(|l| l.role < PLAYERS && c.source == ClipSource::Pattern(l.number))
        });
    let linked_row =
        track.and_then(|t| cfg.links.iter().find(|l| l.track == t && l.role < PLAYERS));
    let focus = clip_link
        .or(linked_row)
        .map(|l| (l.role, l.section))
        .or_else(|| {
            s.playlist
                .arranger_focus
                .filter(|(a, _, _)| {
                    updating && Some(*a) == s.project.arrangement().map(|arr| arr.number)
                })
                .map(|(_, r, i)| (r, i))
        })
        .unwrap_or(cfg.focus);
    let role = if independent { player_focus.0 } else if single { requested } else { focus.0.min(4) };
    let mut section = if independent { clip_link.map_or(player_focus.1,|link|link.section) } else { focus.1 }.min(cfg.sections.len() - 1);
    if independent && updating && let Some(range) = clip.or_else(|| track.and_then(|row| player_selection(s, row))) {
        let ranges = cfg.ranges(s.project.bar_ticks().max(1));
        if let Some((index, _)) = ranges.iter().enumerate()
            .find(|(_, (a, b))| *a < range.1 && *b > range.0)
        {
            section = index;
        }
    }
    let guide = if linked_row.is_some() {
        cfg.rhythm
    } else {
        track
    };
    let quick_add = !independent && single
        && (!updating
            || cfg.mask & mask == 0
            || (guide.is_some() && guide != cfg.player_guide(role)));
    if independent && track.is_some() && linked_row.is_none() {
        if role != 0 {
            cfg.source = track;
            cfg.chart_only = false;
            cfg.scale = None;
            cfg.clip_guides.clear();
            if let Some((lo,hi)) = clip && let Some(chosen) = s.playlist.sel.iter()
                .filter_map(|&i| pl::clips(s).get(i))
                .find(|c| Some(c.track)==track && c.position==lo && c.end()==hi) {
                cfg.clip_guides.push((chosen.track,chosen.source,lo,hi-lo));
            }
        }
        cfg.player_guides[role] = track;
        cfg.rhythm = track;
    }
    if quick_add {
        cfg.player_guides[role] = guide;
        cfg.mask |= mask;
        for sec in &mut cfg.sections {
            sec.mask |= mask;
        }
        // Reusing a guide to add another player must preserve its bandmates' existing takes.
        for l in &cfg.links {
            if l.role < PLAYERS && l.role != role {
                cfg.sections[l.section].held[l.role] = s.project.pattern(l.number).cloned();
            }
        }
    }
    cfg.refresh_timebase(&s.project);
    if !updating && cfg.mode == 0 && !(independent && role == 0) {
        let bars = cfg
            .grid
            .lines(
                cfg.start,
                cfg.start.saturating_add(cfg.length),
                s.project.bar_ticks(),
            )
            .len()
            .max(1) as u32;
        if bars == 1 {
            cfg.sections.truncate(1);
            cfg.sections[0].bars = 1;
        } else {
            cfg.sections[0].bars = (bars / 2).clamp(1, 128);
            cfg.sections[1].bars = (bars - bars / 2).clamp(1, 128);
        }
    }
    let style_genre = saved_players.as_ref().and_then(|sessions| sessions.style_genre)
        .filter(|&genre| genre <= styles::ALL).unwrap_or(cfg.genre);
    let fit_song = independent || cfg.duration(s.project.bar_ticks().max(1)) <= s.project.bar_ticks().max(1) * 8;
    let mut f = Form {
        band: None,
        origin_session: session_data(&s.project).map(str::to_owned),
        workbench: Default::default(),
        styles: Default::default(),
        drag_label: None,
        notes: Default::default(),
        section_undo: Vec::new(),
        section_redo: Vec::new(),
        copied_section: None,
        player_tab: PlayerTab::Instrument,
        chord_editor: Default::default(),
        host_tick: None,
        lane_scroll: [None; PLAYERS],
        style_genre,
        last_section_click: None,
        independent,
        parked: Default::default(),
        preview_from: None,
        queued_take: None,
        pack_status: sound_setup::statuses(),
        welcome: !updating && sound_setup::first_open(),
        pack_page: 0,
        checked: Vec::new(),
        pack_refresh: std::time::Instant::now(),
        packs_page: false,
        performance_page: false,
        edit_role: role,
        workspace: true,
        shared_banks: Vec::new(),
        bank_presets: Vec::new(),
        picker: None,
        picker_page: 0,
        rhythm_search: Default::default(),
        brush: [0; PLAYERS],
        touched: Vec::new(),
        focus_pitch: [None; PLAYERS],
        needs_score: !updating,
        draft_links: vec![],
        quick_add,
        cue_mode: 2,
        cfg,
        section,
        guide: Default::default(),
        timeline: Default::default(),
        worker: None,
        draft: None,
        previous: None,
        monitor: if track.is_some() { 1 } else if independent { 0 } else { 2 },
        loop_section: false,
        fit_song,
        view_bar: 0,
        zoom_bars: 8,
        resize_preview: None,
        edge_preview: None,
        move_preview: None,
        style_place_preview: None,
        clip_move_preview: None,
        slicing: false, select_tool: false, extra_tool: None, selected: None, paste_tick: None, marquee: None, clip_buffer: None,
        draft_dirty: false,
        confirm_reset: false,
        menu_position: None,
        phrase: None,
        preview_tick: None,
        tap_voice: None,
        filters: [0; 3],
        rename: None,
        deleted: vec![],
        piece_undo: None,
        solo: None,
        muted_players: [false; PLAYERS],
        guide_listen: None,
        message: String::new(),
        analysis_error: None,
        bar_index: 0,
        sections_page: false,
        chart: vec![],
        origin: s.project.arrangement().map_or(0, |a| a.number),
        bar: s.project.bar_ticks().max(1),
        source_name: String::new(),
        rhythm_name: String::new(),
        pattern_name: String::new(),
        sequences: sequence::available(app),
        updating,
    };
    if independent && let Some(draft) = working.players[role].take() {
        drafts::restore(s, &mut f, draft);
    } else {
        refresh_sources(s, &mut f);
    }
    if independent { timeline::sync_key(&mut f); }
    update_chart(&mut f, &s.project);
    if f.worker.is_none() {
        f.message = changed_sections(
            &f,
            s.project
                .arrangement()
                .map_or(&[][..], |a| &a.timeline.chords),
        );
    }
    if updating && let Some(name) = if independent {
        music::pack_for(role, f.cfg.sound[role]).map(|index| &packs::PACKS[index])
            .filter(|pack| f.cfg.external[role].is_none() && !pack.installed()).map(|pack| pack.name)
    } else { missing_pack(&s.project) } {
        f.workspace = false;
        f.packs_page = true;
        f.welcome = false;
        if let Some(patch) = packs::PACKS.iter().position(|p| p.name == name) {
            let index = packs::archive_index(patch);
            f.checked = vec![index];
            f.pack_page = sound_setup::archives().iter().position(|&v| v == index).unwrap_or(0);
        }
        f.message = format!("Restore {name} or preview with the bundled sounds.");
    }
    let ready = f.quick_add && f.worker.is_none();
    app.show_form(Body::Arranger(Box::new(f)));
    if ready {
        command(app, Hit::QuickApply);
    }
}
fn focus_open_arranger(app:&mut App,track:Option<u16>,mask:u8,clip:Option<(u32,u32)>) {
    app.focus_arranger(true);
    let Some(mut modal) = app.state.dialogs.pop() else {return;};
    if let Body::Arranger(f) = &mut modal.body && f.independent {
        let linked = if track.is_none() {
            app.state.playlist.sel.iter().filter_map(|&i|pl::clips(&app.state).get(i))
                .filter_map(|c|match c.source {ClipSource::Pattern(n)=>Some((n,c.position)),_=>None})
                .find_map(|(n,at)| (0..PLAYERS).find(|&role|read_settings(session_data(&app.state.project),Some(role))
                    .is_some_and(|cfg|cfg.links.iter().any(|link|link.number == n))).map(|role|(role,at)))
        } else {None};
        let requested = if track.is_some() && mask.count_ones()==1 {Some(mask.trailing_zeros().min(4) as usize)} else {None};
        if let Some(role) = requested.or(linked.map(|l|l.0)) {
            switch_player(app,f,role);
            if let Some(row) = track {
                if !f.updating && f.cfg.links.is_empty() && f.draft.is_none() && f.section_undo.is_empty() {
                    f.cfg = fresh_player(&app.state,f.cfg.clone(),role,Some(row),clip);
                    f.section=0;
                } else {
                    f.cfg.player_guides[role]=Some(row);
                    f.cfg.rhythm=Some(row);
                }
                if role != 0 && !f.cfg.links.iter().any(|link| link.track == row) {
                    f.cfg.source=Some(row);
                    f.cfg.chart_only=false;
                    f.cfg.scale=None;
                    f.cfg.clip_guides.clear();
                    timeline::sync_key(f);
                }
                f.draft=None;
                f.notes.clear();
                f.needs_score=true;
                refresh_sources(&app.state,f);
            }
            if let Some(at) = linked.map(|l|l.1).or(clip.map(|range|range.0))
                && let Some(section) = f.cfg.ranges(f.bar).iter().position(|&(a,b)|(a..b).contains(&at)) {
                f.section=section;
                f.bar_index=0;
                f.notes.clear();
                f.notes.reveal_selected_bar();
                f.reveal_bar();
            }
        }
    }
    app.state.dialogs.push(modal);
    app.invalidate();
}

fn fresh_player(s: &State, mut settings: Settings, role: usize, track: Option<u16>, clip: Option<(u32, u32)>) -> Settings {
    let range = clip.or_else(|| track.and_then(|row| player_selection(s, row)));
    settings.mask = 1 << role;
    settings.source = track;
    settings.clip_guides.clear();
    settings.rhythm = track;
    settings.player_guides = [None; PLAYERS];
    settings.player_guides[role] = track;
    settings.mode = if range.is_some() { 0 } else { 2 };
    settings.start = range.map_or(s.playlist.pos, |range| range.0);
    settings.length = range.map_or(0, |(start, end)| end - start);
    settings.sound = [5, 0, 0, 0, 0];
    settings.external = [None; PLAYERS];
    settings.output = Default::default();
    settings.pieces = Default::default();
    settings.links.clear();
    settings.locked.clear();
    settings.written.clear();
    settings.markers.clear();
    settings.inputs.clear();
    settings.detached.clear();
    settings.sequence = None;
    settings.focus = (role, 0);
    settings.follow = 0;
    settings.ignore_arranger_chords = false;
    if range.is_some() { settings.scale = None; }
    settings.chart_only = settings.scale.is_some();
    settings.song_form = 0;
    if range.is_none() {
        settings.clear_parts();
    } else {
        settings.sections();
        if role==0 && let Some((start,end))=range {
            settings.sections.truncate(1);
            settings.sections[0].name="Drums".into();
            settings.sections[0].playlist_timing=Some((0,end-start));
            settings.manual_bars=true;
            let clips=pl::clips(s);
            if let Some(c)=s.playlist.sel.iter().filter_map(|&i|clips.get(i)).chain(clips)
                .find(|c|!c.muted && Some(c.track)==track && c.position==start && c.end()==end) {
                settings.clip_guides.push((c.track,c.source,start,end-start));
            }
        }
    }
    settings.refresh_timebase(&s.project);
    if role==0 && let Some((start,end))=range {
        settings.sections[0].bars=settings.grid.lines(start,end,s.project.bar_ticks()).len().clamp(1,512) as u32;
    }
    settings
}

fn migrate_players(app: &mut App, focus: usize) -> Result<(), String> {
    let source = read_settings(session_data(&app.state.project), None)
        .ok_or("Apply the current arrangement before converting it.")?;
    let mut sessions = PlayerSessions { focus, style_genre: Some(source.genre), ..Default::default() };
    for role in 0..PLAYERS {
        if source.mask & (1 << role) == 0 && !source.links.iter().any(|link| link.role == role) {
            continue;
        }
        let mut settings = source.clone();
        settings.mask = 1 << role;
        settings.links.retain(|link| link.role == role);
        settings.detached.retain(|(_, player)| *player == role);
        settings.markers.clear();
        settings.written.clear();
        settings.inputs.clear();
        settings.sequence = None;
        settings.player_guides = [None; PLAYERS];
        settings.player_guides[role] = source.player_guide(role);
        settings.focus.0 = role;
        if settings.mode == 1 { settings.mode = 2; }
        if role != 0 { settings.pieces.clear(); }
        for link in &settings.links {
            settings.sections[link.section].direction.keep[role] = true;
        }
        sessions.players[role] = Some(settings);
    }
    let data = serde_json::to_string(&sessions).map_err(|error| error.to_string())?;
    let state = &mut app.state;
    let snapshot = Snap::ScoreArrangement(state.project.arrangements.clone(), state.project.current_arrangement, state.song_mode);
    history::record(state, "Convert Arranger to independent players", snapshot);
    state.project.arrangement_mut().unwrap().timeline.arranger = Some(data);
    Ok(())
}

fn switch_player(app: &mut App, form: &mut Form, role: usize) {
    let role = role.min(PLAYERS - 1);
    if role == form.edit_role {
        return;
    }
    app.transport.stop_preview();
    let state = &app.state;
    let next = form.parked[role].take().unwrap_or_else(|| {
        let saved = playlist_player(&state.project,role);
        let updating = saved.is_some();
        let settings = saved.unwrap_or_else(|| fresh_player(state, form.cfg.clone(), role, None, None));
        let section = settings.focus.1.min(settings.sections.len() - 1);
        ParkedPlayer { settings, updating, section, bar: 0, deleted: Vec::new(), touched: Vec::new() }
    });
    let previous = ParkedPlayer {
        settings: std::mem::replace(&mut form.cfg, next.settings),
        updating: std::mem::replace(&mut form.updating, next.updating),
        section: std::mem::replace(&mut form.section, next.section),
        bar: std::mem::replace(&mut form.bar_index, next.bar),
        deleted: std::mem::replace(&mut form.deleted, next.deleted),
        touched: std::mem::replace(&mut form.touched, next.touched),
    };
    form.parked[form.edit_role] = Some(previous);
    form.selected = None; form.paste_tick = None; form.marquee = None;
    form.section_undo.clear();
    form.section_redo.clear();
    form.edit_role = role;
    if role == 0 && form.player_tab == PlayerTab::Chart || role != 0 && form.player_tab == PlayerTab::Drums {
        form.player_tab = PlayerTab::Instrument;
    }
    form.chord_editor.focused = false;
    form.notes.clear();
    form.styles = Default::default();
    form.workbench = Default::default();
    form.rhythm_search.set("");
    form.draft = None;
    form.draft_links.clear();
    form.previous = None;
    form.piece_undo = None;
    form.preview_from = None;
    form.preview_tick = None;
    form.queued_take = None;
    form.solo = None;
    form.guide_listen = None;
    form.muted_players = [false; PLAYERS];
    form.needs_score = !form.updating;
    form.monitor = usize::from(form.cfg.player_guide(role).is_some());
    form.message.clear();
    form.workspace = true;
    form.performance_page = false;
    form.sections_page = false;
    form.packs_page = false;
    form.view_bar = 0;
    form.last_section_click = None;
    if let Some(draft) = drafts::read(&state.project).players[role].take() {
        drafts::restore(state, form, draft);
    } else {
        refresh_sources(state, form);
    }
    if form.cfg.no_parts && let Some((key,scale,progression)) = form.timeline.song {
        form.cfg.key = key;
        form.cfg.scale = Some(scale);
        form.cfg.progression = progression;
        form.cfg.chart_only = true;
        refresh_sources(state,form);
    }
    if form.cfg.scale.is_some() { timeline::sync_key(form); }
    update_chart(form,&state.project);
    form.reveal_bar();
}

pub(crate) fn linked_clip(s: &State, c: &Clip) -> bool {
    let ClipSource::Pattern(id) = c.source else {
        return false;
    };
    let data = session_data(&s.project);
    let contains = |cfg: Settings| cfg.links.iter().any(|l| l.number == id && l.role < PLAYERS);
    read_settings(data, None).is_some_and(contains)
        || data.and_then(|data| serde_json::from_str::<PlayerSessions>(data).ok())
            .is_some_and(|sessions| sessions.players.into_iter().flatten().any(contains))
}
// Rebuild the independent player's section order from its current Playlist placements.
fn playlist_player(project: &Project, role: usize) -> Option<Settings> {
    let mut cfg = read_settings(session_data(project), Some(role))?;
    let arr = project.arrangement()?;
    cfg.refresh_timebase(project);
    if cfg.output[role] == Destination::Internal
        || cfg.links.is_empty()
        || !cfg.detached.is_empty()
        || cfg.links.iter().any(|l| l.role != role)
    {
        return Some(cfg);
    }
    let original = cfg.ranges(project.bar_ticks().max(1));
    let mut entries = Vec::new();
    let mut changed = false;
    let mut counts = vec![0usize; cfg.sections.len()];
    for clip in &arr.clips {
        let ClipSource::Pattern(number) = clip.source else {
            continue;
        };
        // Copies may initially share a pattern. Prefer the previous exact placement.
        let Some(link) = cfg
            .links
            .iter()
            .find(|l| l.number == number && l.matches(clip))
            .or_else(|| cfg.links.iter().find(|l| l.number == number))
        else {
            continue;
        };
        if clip.length == 0 || clip.position.checked_add(clip.length).is_none() {
            continue;
        }
        let Some(pattern) = project.pattern(number) else {
            continue;
        };
        let mut section = cfg.sections[link.section].clone();
        let mut link = link.clone();
        let digest = fingerprint(pattern);
        let group=(clip.group()!=0).then(||clip.group());
        changed |= section.clip_group != group || section.clip_muted != clip.muted;
        section.clip_muted=clip.muted;
        section.clip_group = group;
        let different_notes = digest != link.digest;
        let different_clip = !link.matches(clip);
        changed |= different_clip || different_notes
            || link.clip.as_ref().map_or_else(|| clip_has_level_edits(clip), |old| old != clip);
        if different_notes { section.direction.follow_harmony = false; }
        if different_notes && role == 0 {
            // The Piano Roll take already contains every previously applied grid
            // and performance edit. Replaying them can resurrect deleted hits.
            section.drum_source = None;
            let d = &mut section.direction;
            d.edits.retain(|e| e.role != 0);
            d.activity = [0; 3];
            d.ghosts = 0;
            d.fills = 1;
            d.drums = Some(drums::Style {
                crashes: drums::Crashes::Source,
                opening: drums::Opening::None,
                lead: drums::Transition::Straight,
                end: drums::Transition::Straight,
                ..Default::default()
            });
        }
        if different_notes || different_clip || clip.window.is_some() || clip.pattern_rate() != 1. {
            section.direction.keep[role] = true;
            section.held[role] = Some(pattern.clone());
        }
        if let Some(name) = &clip.name {
            section.name = name.to_string();
        }
        link.digest = digest;
        link.track = clip.track;
        link.placements = vec![(clip.position, clip.length)];
        link.clip = Some(clip.clone());
        counts[link.section] += 1;
        entries.push((clip.position, clip.length, section, Some(link)));
    }
    for (i, part) in cfg.sections.iter().enumerate() {
        if cfg.links.iter().any(|l| l.section == i) {
            changed |= counts[i] != 1;
        } else {
            let (a, b) = original[i];
            entries.push((a, b - a, part.clone(), None));
        }
    }
    if !changed || entries.len() > 64 {
        return Some(cfg);
    }
    if entries.is_empty() {
        cfg.links.clear();
        cfg.clear_parts();
        cfg.focus.1 = 0;
        return Some(cfg);
    }
    entries.sort_by_key(|entry| entry.0);
    cfg.start = entries[0].0;
    cfg.sections.clear();
    cfg.links.clear();
    cfg.manual_bars = true;
    cfg.custom_form = true;
    let mut previous_end = cfg.start;
    let bar = project.bar_ticks().max(1);
    for (i, (start, length, mut part, link)) in entries.into_iter().enumerate() {
        part.playlist_timing = Some((i64::from(start) - i64::from(previous_end), length));
        previous_end = start.saturating_add(length);
        part.bars = cfg
            .grid
            .number(previous_end.saturating_sub(1), bar)
            .saturating_sub(cfg.grid.number(start, bar))
            .saturating_add(1)
            .clamp(1, 8192);
        if let Some(mut link) = link {
            link.section = i;
            cfg.links.push(link);
        }
        cfg.sections.push(part);
    }
    cfg.focus.1 = cfg.focus.1.min(cfg.sections.len() - 1);
    Some(cfg)
}

/// What the pattern holds, to tell whether somebody changed it since the Arranger wrote it. The identities of its parts
/// are left out: they are given when the project is saved, and nobody edits them.
fn fingerprint(p: &Pattern) -> String {
    use os_model::Id;
    use sha2::{Digest, Sha256};
    let mut p = Pattern { id: Id::NONE, ..p.clone() };
    p.notes.iter_mut().for_each(|note| note.id = Id::NONE);
    p.controls.iter_mut().for_each(|point| point.id = Id::NONE);
    p.markers.iter_mut().for_each(|marker| marker.id = Id::NONE);
    let p = &p;
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(p).unwrap_or_default())
    )
}
pub(crate) fn missing_pack(project: &Project) -> Option<&'static str> {
    let mut required = vec![false; packs::PACKS.len()];
    for a in &project.arrangements {
        if let Some(cfg) = a
            .timeline
            .arranger
            .as_deref()
            .and_then(|s| serde_json::from_str::<Settings>(s).ok())
            .filter(Settings::valid)
        {
            for role in 0..PLAYERS {
                if cfg.mask & (1 << role) != 0 && cfg.external[role].is_none()
                    && let Some(i) = music::pack_for(role, cfg.sound[role]) {
                    required[i] = true;
                }
            }
        }
    }
    for channel in &project.channels {
        if let Some(plugin) =
            crate::project_plugins::wrapped_channel(channel).filter(|p| p.name == "ML Pure Player")
        {
            for (i, pack) in ml_pure_player::studio_packs::PACKS.iter().enumerate() {
                required[i] |= plugin
                    .state
                    .windows(pack.id.len())
                    .any(|w| w == pack.id.as_bytes());
            }
        }
    }
    ml_pure_player::studio_packs::PACKS
        .iter()
        .enumerate()
        .find(|(i, p)| required[*i] && !p.installed())
        .map(|(_, p)| p.name)
}
fn studio_selected(role: usize, sound: usize) -> bool {
    music::pack_for(role, sound).is_some()
}
fn program_channel(
    app: &App,
    role: usize,
    sound: usize,
    index: u16,
    route: u16,
) -> Result<Channel, String> {
    make_channel(app, role, sound, index, route, &Default::default(), None)
}
fn make_channel(
    app: &App,
    role: usize,
    sound: usize,
    index: u16,
    route: u16,
    pieces: &ml_pure_player::drummer::Pieces,
    patch: Option<&ml_pure_player::catalog::BankPreset>,
) -> Result<Channel, String> {
    let (_, title) = SOUNDS[role][sound];
    let d = app
        .plugins
        .available
        .iter()
        .find(|p| p.desc.name == "ML Pure Player")
        .ok_or("The stock ML Pure Player instrument is unavailable")?;
    let (asset, kit, bank, program) = ml_pure_player::catalog::source(role, sound);
    let (asset,bank,program,title) = patch.map_or((asset,bank,program,title), |p| (p.path.as_str(),p.bank,p.program,p.name.as_str()));
    let mut selection = serde_json::json!({"path":asset});
    if asset == ml_pure_player::drummer::ID {
        selection["kit"] = kit.into();
        selection["pieces"] = serde_json::to_value(pieces).map_err(|e| e.to_string())?;
    }
    let json=serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"params":{"program":{"i32":program},"bank":{"i32":bank}},"fields":{"pure_soundfont":selection.to_string()}}).to_string();
    let mut state = (json.len() as u64).to_le_bytes().to_vec();
    state.extend_from_slice(json.as_bytes());
    let r = crate::project_plugins::plugin_ref(&d.desc, state);
    Ok(Channel { id: os_model::Id::NONE, lemon_icon: None,
        index,
        kind: ChannelKind::Plugin,
        name: Some(format!("{} · {title}", ROLES[role])),
        plugin: Some(os_flp::wrapper::WRAPPER.into()),
        plugin_state: Some(os_flp::wrapper::encode(None, &r)),
        midi_out_cc_map: None,
        color: None,
        enabled: true,
        volume: 0.75,
        pan: 0.,
        pitch_cents: 0,
        mixer_track: route,
        sample_path: None,
        layer_children: vec![],
        envelopes: Default::default(),
        rack: Default::default(),
        misc: Default::default(),
        sound: Default::default(),
    })
}
impl Link {
    fn matches(&self, c: &Clip) -> bool {
        if let Some(old) = &self.clip {
            // Playlist gain and fades belong to the placement, not the take.
            let without_levels = |clip: &Clip| {
                let mut clip = clip.clone();
                clip.set_fade_in(None);
                clip.set_fade_out(None);
                clip.set_fade_in_tension(0.0);
                clip.set_fade_out_tension(0.0);
                clip.set_gain(1.0);
                clip
            };
            return old == c || without_levels(old) == without_levels(c);
        }
        c.source == ClipSource::Pattern(self.number)
            && c.track == self.track
            && self.placements.contains(&(c.position, c.length))
            && !c.muted
            && c.window.is_none()
            && c.pattern_rate() == 1.
            && c.name.is_none()
            && c.color.is_none()
    }
    fn placements_intact(&self, clips: &[Clip]) -> bool {
        clips.iter().filter(|c| self.matches(c)).count() == self.placements.len()
    }

    // A draft can outlive a Playlist cut. Only change the source in place
    // when every use is a non-overlapping slice at its original offset.
    fn aligned_slices(&self, p: &Project, arr: &os_model::Arrangement, span: (u32, u32)) -> bool {
        if self.placements != [span] || self.clip.as_ref().is_some_and(|c| c.window.is_some() || c.pattern_rate() != 1.) {
            return false;
        }
        let source = ClipSource::Pattern(self.number);
        if p.arrangements.iter().filter(|a| a.number != arr.number)
            .any(|a| a.clips.iter().chain(&a.timeline.arranger_clips).any(|c| c.source == source))
            || arr.timeline.arranger_clips.iter().any(|c| c.source == source) {
            return false;
        }
        let (start, length) = span;
        let mut cuts: Vec<_> = arr.clips.iter().filter(|c| c.source == source).collect();
        cuts.sort_by_key(|c| c.position);
        let mut previous_end = start;
        !cuts.is_empty() && cuts.into_iter().all(|c| {
            if c.track != self.track || c.position < previous_end || c.pattern_rate() != 1.
                || c.length == 0 || c.end() > start.saturating_add(length) {
                return false;
            }
            previous_end = c.end();
            let offset = c.position - start;
            match c.window {
                Some((a, b)) => a == f64::from(offset) && b == f64::from(offset + c.length),
                None => offset == 0,
            }
        })
    }
}
fn clip_has_level_edits(clip: &Clip) -> bool {
    clip.gain() != 1.0 || clip.fade_in().is_some() || clip.fade_out().is_some()
}
fn place_part(
    p: &mut Project,
    arr: &mut os_model::Arrangement,
    existing: Option<&Link>,
    next: &mut u16,
    mut pattern: Pattern,
    section: usize,
    role: usize,
    sound: usize,
    track: u16,
    spans: Vec<(u32, u32)>,
    edit_state: Option<(Option<u16>,bool)>,
) -> Result<Option<Link>, String> {
    let mut number = None;
    let mut placements = Vec::new();
    if let Some(link) = existing {
        let source = ClipSource::Pattern(link.number);
        if p.pattern(link.number)
            .is_none_or(|pat| fingerprint(pat) != link.digest)
            || !link.placements_intact(&arr.clips)
        {
            return Ok(Some(link.clone()));
        }
        arr.clips.retain(|c| {
            if !link.matches(c) {
                return true;
            }
            if link.clip.is_some() || clip_has_level_edits(c) {
                placements.push(c.clone());
            }
            false
        });
        let shared = arr.clips.iter().any(|c| c.source == source)
            || p.arrangements
                .iter()
                .filter(|a| a.number != arr.number)
                .any(|a| {
                    a.clips
                        .iter()
                        .chain(&a.timeline.arranger_clips)
                        .any(|c| c.source == source)
                });
        if !shared {
            number = Some(link.number)
        }
    }
    if spans.is_empty() {
        return Ok(None);
    }
    let num = match number {
        Some(n) => n,
        None => {
            *next = next.checked_add(1).ok_or("Pattern limit reached")?;
            *next
        }
    };
    pattern.number = num;
    let digest = fingerprint(&pattern);
    if let Some(slot) = p.patterns.iter_mut().find(|v| v.number == num) {
        *slot = pattern
    } else {
        p.patterns.push(pattern)
    }
    let mut receipt = None;
    for &(tick,len) in &spans {
        let mut clip = placements.iter().find(|c| c.position == tick)
            .or_else(|| (placements.len() == 1).then(|| &placements[0]))
            .or_else(|| existing.and_then(|l| l.clip.as_ref())).cloned()
            .unwrap_or_else(|| Clip::new(tick,len,track,ClipSource::Pattern(num)));
        if existing.is_some_and(|l| l.normalize) {
            clip.window = None;
            clip.pattern_speed = 1.;
        }
        clip.position = tick;
        clip.length = len;
        clip.source = ClipSource::Pattern(num);
        if let Some((group,muted))=edit_state {
            clip.set_group(group.unwrap_or_default());
            clip.muted=muted;
        }
        // A linked part can be moved to its own Playlist row.
        if clip.muted || clip.group()!=0 || clip_has_level_edits(&clip)
            || existing.is_some_and(|l| l.clip.is_some()) {
            receipt = Some(clip.clone());
        }
        arr.clips.push(clip);
    }
    let track = receipt.as_ref().map_or(track,|clip|clip.track);
    Ok(Some(Link {
        normalize: false,
        clip: receipt,
        number: num,
        section,
        role,
        digest,
        track,
        placements: spans,
        sound,
    }))
}
fn free_row(arr: &mut os_model::Arrangement, start: u16, title: &str) -> Result<u16, String> {
    let row = (start..pl::TRACKS)
        .chain(0..start.min(pl::TRACKS))
        .find(|&n| {
            !arr.clips.iter().any(|c| c.track == n)
                && arr.tracks.get(n as usize).is_none_or(|t| {
                    t.name.is_none()
                        && !t.locked
                        && !t.grouped
                        && !t.folder
                        && t.comp.is_none()
                        && t.enabled
                })
        })
        .ok_or("No free Playlist track")?;
    while arr.tracks.len() <= row as usize {
        arr.tracks
            .push(os_model::PlaylistTrack::new(arr.tracks.len() as u32 + 1));
    }
    arr.tracks[row as usize].name = Some(title.into());
    Ok(row)
}
fn source_fingerprints(
    cfg: &Settings,
    guide: &guide::Guide,
    chords: &[Chord],
    bar: u32,
) -> Vec<String> {
    use sha2::{Digest, Sha256};
    cfg.ranges(bar)
        .iter()
        .map(|&(from, to)| {
            let at = chords
                .iter()
                .rev()
                .find(|ch| ch.tick <= from)
                .map(|ch| &ch.symbol);
            let changes: Vec<_> = chords
                .iter()
                .filter(|c| c.tick > from && c.tick < to)
                .collect();
            let accents: Vec<_> = guide
                .accents
                .iter()
                .filter(|&&t| t >= from && t < to)
                .collect();
            let mut hash = Sha256::new();
            hash.update(serde_json::to_vec(&(at, changes, accents)).unwrap_or_default());
            if cfg.edition >= 3 {
                for &track in cfg.player_guides.iter().flatten() {
                    hash.update(track.to_le_bytes());
                    for tick in guide
                        .accents_for(Some(track))
                        .iter()
                        .filter(|&&t| t >= from && t < to)
                    {
                        hash.update(tick.to_le_bytes());
                    }
                }
            }
            format!("{:x}", hash.finalize())
        })
        .collect()
}
enum Scope {
    All,
    Insert(std::ops::Range<usize>),
    Audition,
}
struct Generation<'a> {
    capture_drums: bool,
    scope: Scope,
    cfg: &'a Settings,
    edit_role: usize,
    section: usize,
    independent: bool,
    updating: bool,
    guide: &'a guide::Guide,
    deleted: &'a [Link],
    touched: &'a [(usize, performance::CellEdit)],
    bar: u32,
    style_genre: usize,
    sequences: &'a [sequence::Source],
}

impl Generation<'_> {
    fn session_role(&self) -> Option<usize> { self.independent.then_some(self.edit_role) }
}

fn generation(app: &App, f: &Form) -> Result<Project, String> {
    generate_take(app, f, false)
}
fn generate_take(app:&App, f:&Form, capture_drums:bool) -> Result<Project,String> {
    generate_form(app, f, capture_drums, Scope::All)
}
fn generate_form(app: &App, f: &Form, capture_drums: bool, scope: Scope) -> Result<Project, String> {
    generate(app, app.state.project.clone(), &Generation {
        capture_drums,
        scope, cfg: &f.cfg, edit_role: f.edit_role, section: f.section, independent: f.independent,
        updating: f.updating, guide: &f.guide, deleted: &f.deleted, touched: &f.touched,
        bar: f.bar, style_genre: f.style_genre, sequences: &f.sequences,
    })
}

fn generate(app: &App, mut p: Project, f: &Generation<'_>) -> Result<Project, String> {
    let mut cfg = f.cfg.clone();
    cfg.focus = (f.edit_role, f.section);
    for role in 0..PLAYERS {
        if !cfg.no_parts
            && cfg.mask & (1 << role) != 0
            && cfg.external[role].is_none()
            && let Some(i) = music::pack_for(role, cfg.sound[role])
            && !packs::PACKS[i].installed()
        {
            return Err(format!(
                "Restore {} in Studio sounds, or choose Preview bundled sounds.",
                packs::PACKS[i].name
            ));
        }
    }
    if !cfg.no_parts && cfg.mask == 0 && cfg.mode != 1 && cfg.links.is_empty() {
        return Err("Choose at least one player.".into());
    }
    if p.arrangements.is_empty() {
        p.arrangements.push(os_flp::project::default_arrangement())
    }
    let seq = cfg
        .sequence
        .and_then(|id| f.sequences.iter().find(|v| v.id == id));
    if !cfg.no_parts && cfg.mode == 1 && cfg.sequence.is_some() && seq.is_none() {
        return Err("The selected ML Drums sequence is missing.".into());
    }
    let seed_pattern = if let Some(src) = seq {
        Some(src.pattern(p.ppq))
    } else {
        cfg.pattern.and_then(|n| p.pattern(n)).cloned()
    };
    let mut arr = p.arrangement().unwrap().clone();
    if !cfg.valid() {
        return Err("Invalid arrangement settings".into());
    }
    let audition = matches!(f.scope, Scope::Audition);
    if audition {
        // The Playlist can be sliced or edited while a draft is open. A style
        // audition must never fall back to those clips or play on top of them.
        // Keep the channel links for kit and mixer selection, not for writing.
        let saved = read_settings(session_data(&p), f.session_role());
        let numbers: std::collections::HashSet<_> = cfg.links.iter().chain(f.deleted)
            .chain(saved.iter().flat_map(|s| &s.links))
            .filter(|l| l.role == f.edit_role).map(|l| l.number).collect();
        let other = |c: &Clip| !matches!(c.source, ClipSource::Pattern(n) if numbers.contains(&n));
        arr.clips.retain(other);
        arr.timeline.arranger_clips.retain(other);
    }
    let other_hidden = if f.independent {
        let (current, other) = std::mem::take(&mut arr.timeline.arranger_clips)
            .into_iter().partition::<Vec<_>, _>(|clip| {
                cfg.links.iter().chain(f.deleted).any(|link| link.matches(clip))
            });
        arr.clips.extend(current);
        other
    } else {
        arr.include_arranger_clips();
        Vec::new()
    };
    for link in f.deleted {
        if link.placements_intact(&arr.clips)
            && p.pattern(link.number)
                .is_some_and(|pat| fingerprint(pat) == link.digest)
        {
            arr.clips.retain(|clip| !link.matches(clip));
        }
    }
    if cfg.no_parts {
        arr.timeline.chords.retain(|ch| !cfg.written.contains(ch));
        arr.markers.retain(|m| !cfg.markers.contains(m));
        cfg.written.clear();
        cfg.markers.clear();
        cfg.inputs.clear();
        cfg.links.clear();
        arr.timeline.arranger_clips = other_hidden;
        write_settings(&mut arr, cfg, f.session_role(), Some(f.style_genre))?;
        *p.arrangement_mut().unwrap() = arr;
        return Ok(p);
    }
    let old = cfg.links.clone();
    cfg.links.clear();
    if cfg.mode == 1 && !f.updating {
        if seq.is_none() && seed_pattern.as_ref().is_none_or(|p| p.notes.is_empty()) {
            return Err("Choose a pattern with notes or steps.".into());
        }
        arr = os_flp::project::default_arrangement();
        arr.number = p
            .arrangements
            .iter()
            .map(|a| a.number)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Arrangement limit reached")?;
        arr.name = Some(format!("{} arrangement", GENRES[cfg.genre]));
        arr.timeline = p.arrangement().unwrap().timeline.clone();
        arr.timeline.arranger = None;
        arr.timeline.arranger_drafts = None;
        arr.timeline.arranger_playback = None;
        arr.timeline.arranger_clips.clear();
        p.current_arrangement = Some(arr.number);
        p.arrangements.push(arr.clone());
        cfg.start = 0;
    }
    if cfg.mode == 1
        && let Some(src) = seq
        && !arr.timeline.sequence_channels.contains(&src.id)
    {
        arr.timeline.sequence_channels.push(src.id);
    }
    let bar = f.bar;
    let end = cfg
        .start
        .checked_add(cfg.duration(bar))
        .ok_or("Arrangement exceeds the timeline")?;
    let within_span = cfg.grid.lines(cfg.start, end, bar).len() <= 512;
    let within_parts = f.independent && cfg.bar_counts(bar).into_iter().sum::<u32>() <= 512;
    if end <= cfg.start || !(within_span || within_parts) {
        return Err("Use up to 512 bars of parts in an arrangement.".into());
    }
    let chords = guide::player_harmony(&cfg, &f.guide, &arr.timeline.chords, bar, end, f.independent);
    let mut next = p.patterns.iter().map(|p| p.number).max().unwrap_or(0);
    let next_track = arr
        .clips
        .iter()
        .map(|c| c.track.saturating_add(1))
        .max()
        .unwrap_or(0);
    let saved_settings = read_settings(session_data(&p), f.session_role());
    let assigned: std::collections::HashSet<_> = p.channels.iter().map(|c| c.mixer_track)
        .chain(cfg.player_route.iter().enumerate().filter(|(role,_)|cfg.mask & (1 << role) != 0).filter_map(|(_,r)|*r)).collect();
    let mut routes = crate::bounce_route::free_or_new(&app.state).filter(|n| !assigned.contains(n));
    let mut rows = [0; PLAYERS];
    let mut channels = [0; PLAYERS];
    for role in 0..PLAYERS {
        if cfg.mask & (1 << role) == 0 {
            continue;
        }
        let existing = old.iter().filter(|l| l.role == role).find_map(|l| {
            let pat = p.pattern(l.number)?;
            let ch = p.channel(pat.notes.first()?.channel)?;
            Some((ch.index, ch.mixer_track, l.track, l.sound))
        });
        if let Some(id) = cfg.external[role] {
            if p.channel(id).is_none() {
                return Err("The selected Channel Rack instrument is missing.".into());
            }
            rows[role] = match existing {
                Some((_, _, t, _)) => t,
                None => free_row(&mut arr, next_track, ROLES[role])?,
            };
            channels[role] = id;
            continue;
        }
        let route = if let Some((ch, route, t, sound)) = existing {
            rows[role] = t;
            if sound == cfg.sound[role] && saved_settings.as_ref().and_then(|s|s.bank_patch[role].as_ref()) == cfg.bank_patch[role].as_ref()
                && (role != 0
                    || saved_settings
                        .as_ref()
                        .is_none_or(|s| s.pieces == cfg.pieces))
                && saved_settings
                    .as_ref()
                    .is_none_or(|saved| saved.external[role].is_none())
            {
                channels[role] = ch;
                continue;
            }
            route
        } else {
            rows[role] = free_row(&mut arr, next_track, ROLES[role])?;
            match cfg.player_route[role].filter(|&n| usize::from(n) + 1 < p.mixer.len()) {
                Some(route) => route,
                None => routes.next().ok_or("The mixer has no room for another player.")?,
            }
        };
        crate::bounce_route::reach(&mut p, route);
        let index = p
            .channels
            .iter()
            .map(|c| c.index)
            .max()
            .map_or(Some(0), |n| n.checked_add(1))
            .ok_or("Channel limit reached")?;
        let mut channel = make_channel(
            app,
            role,
            cfg.sound[role],
            index,
            route,
            &cfg.pieces, cfg.bank_patch[role].as_ref(),
        )?;
        if let Some(ch) = existing.and_then(|(id, _, _, _)| p.channel(id)) {
            channel.volume = ch.volume;
        }
        p.channels.push(channel);
        channels[role] = index;
    }
    for role in 0..PLAYERS {
        if cfg.mask & (1 << role) == 0 { continue; }
        if let Some(ch) = p.channels.iter_mut().find(|c| c.index == channels[role]) {
            if let Some(volume) = cfg.player_volume[role] { ch.volume = f64::from(volume.min(100)) / 100.; }
            if let Some(route) = cfg.player_route[role].filter(|&n| crate::mixer::track(&app.state,n).is_some()) {
                let locked_source = app.state.project.channel(ch.index).is_some_and(|saved|
                    saved.mixer_track != route && crate::mixer::locked(&app.state,saved.mixer_track));
                if locked_source || ch.mixer_track != route && crate::mixer::locked(&app.state,route) {
                    return Err(crate::mixer::LOCK_MESSAGE.into());
                }
                ch.mixer_track = route;
            }
        }
    }
    let beat_row = if cfg.mode == 1 {
        match old.iter().find(|l| l.role == BEAT) {
            Some(l) => l.track,
            None => free_row(&mut arr, next_track, "Source beat")?,
        }
    } else {
        0
    };
    arr.markers.retain(|m| !cfg.markers.contains(m));
    cfg.markers.clear();
    let drum_guide=if f.independent && f.edit_role!=0 && cfg.sections.iter().any(|s|s.direction.band.is_some_and(|p|p.kick>0)){band::drum_hits(&p)}else{Vec::new()};
    let ranges = cfg.ranges(bar);
    for (i, &(start, stop)) in ranges.iter().enumerate() {
        if stop <= start {
            continue;
        }
        if audition && i != f.section { continue; }
        if let Scope::Insert(range) = &f.scope && !range.contains(&i) {
            cfg.links.extend(old.iter().filter(|link| link.section == i).cloned());
            continue;
        }
        let s = &cfg.sections[i];
        if !f.independent && cfg.mode != 0 && !arr.markers.iter().any(|m| m.position == start) {
            let marker = TimeMarker::new(start, &s.name);
            cfg.markers.push(marker.clone());
            arr.markers.push(marker);
        }
        if cfg.mode == 1 {
            let seed = seed_pattern.as_ref().ok_or("Choose a beat first.")?;
            let len = seed
                .length
                .unwrap_or_else(|| p.pattern_length(seed.number))
                .max(1);
            let mut beat = seed.clone();
            beat.name = Some(format!("{} · beat", s.name));
            if !cfg.exact && i != 0 {
                let low = beat.notes.iter().map(|n| n.channel).min().unwrap_or(0);
                if i == 1 || i + 1 == cfg.sections.len() {
                    beat.notes
                        .retain(|n| n.channel == low || n.position % (bar / 2).max(1) == 0)
                } else if let Some(hit) = beat
                    .notes
                    .iter()
                    .filter(|n| n.channel != low)
                    .next_back()
                    .copied()
                {
                    beat.notes.push(os_model::Note {
                        position: len.saturating_sub(bar / 16),
                        velocity: 72,
                        ..hit
                    });
                }
                beat.notes.sort_by_key(|n| n.position);
            }
            let mut spans = vec![];
            let mut tick = start;
            while tick < stop {
                let n = len.min(stop - tick);
                if seq.is_some() && !cfg.exact && (i == 0 || i + 1 == cfg.sections.len()) {
                    spans.push((tick, (n / 2).max(1)));
                } else {
                    spans.push((tick, n));
                }
                tick += n;
            }
            let prior = old.iter().find(|l| l.section == i && l.role == BEAT);
            if let Some(link) = place_part(
                &mut p, &mut arr, prior, &mut next, beat, i, BEAT, 0, beat_row, spans, None,
            )? {
                cfg.links.push(link)
            }
        }
        let mut kicks: Vec<u32> = vec![];
        if cfg.mode == 1 {
            if let Some(src) = seq {
                let cycle = u32::from(p.ppq).max(1) * 4;
                for base in (0..stop - start).step_by(cycle as usize) {
                    kicks.extend(src.accents.iter().map(|(slot, offset)| {
                        base + (((*slot as f64 + offset) * f64::from(cycle) / 16.).max(0.) as u32)
                    }));
                }
            } else if let Some(ref beat) = seed_pattern {
                let low = beat
                    .notes
                    .iter()
                    .filter(|n| !n.muted())
                    .min_by_key(|n| {
                        (
                            !p.channel(n.channel)
                                .and_then(|ch| ch.name.as_ref())
                                .is_some_and(|v| v.to_lowercase().contains("kick")),
                            n.channel,
                        )
                    })
                    .map(|n| n.channel);
                let len = beat
                    .length
                    .unwrap_or_else(|| p.pattern_length(beat.number))
                    .max(1);
                for base in (0..stop - start).step_by(len as usize) {
                    kicks.extend(
                        beat.notes
                            .iter()
                            .filter(|n| !n.muted() && Some(n.channel) == low)
                            .map(|n| base + n.position),
                    );
                }
            }
        }
        for role in 0..PLAYERS {
            if role == 1 {
                kicks.sort_unstable();
                kicks.dedup();
            }
            if cfg.detached.contains(&(i, role)) {
                continue;
            }
            // Auditions always create a fresh pattern in the playback copy.
            let prior = old.iter().find(|l| !audition && l.section == i && l.role == role);
            if !f.touched.is_empty()
                && let Some(link) = prior
                && let Some(pattern) = p.patterns.iter_mut().find(|p| p.number == link.number)
                && (fingerprint(pattern) != link.digest || !link.placements_intact(&arr.clips))
            {
                // Piano Roll edits own the take. Apply only cells touched in this open session.
                let bars = cfg.grid.lines(start, stop, bar);
                for (_, edit) in f
                    .touched
                    .iter()
                    .filter(|(sec, e)| *sec == i && e.role == role)
                {
                    if let Some(&at) = bars.get(edit.bar as usize) {
                        let size = cfg.grid.advance(at, 1, bar) - at;
                        edit.apply(
                            &mut pattern.notes,
                            channels[role],
                            at - start,
                            size,
                            (at + size).min(stop) - start,
                        );
                    }
                }
            }
            let enabled = cfg.mask & s.mask & (1 << role) != 0;
            if !enabled && prior.is_none() {
                continue;
            }
            let mut notes = if enabled {
                let phrase = music::Phrase {
                    grid: &cfg.grid,
                    genre: cfg.genre,
                    bar,
                    start,
                    length: stop - start,
                    channel: channels[role],
                    role: role.min(2),
                    chords: &chords,
                    accents: if cfg.edition >= 3
                        && cfg.mode == 0
                        && cfg.player_guide(role).is_none()
                    {
                        &[]
                    } else {
                        f.guide.accents_for(cfg.player_guide(role))
                    },
                    melody: &f.guide.melody,
                    follow: cfg.follow.min(2),
                    seed: s.seeds[role],
                    energy: usize::from(
                        s.name == "Drop" || s.name == "Chorus" || s.name == "Build",
                    ),
                };
                if cfg.edition < 2 && role < 3 {
                    phrase.notes()
                } else {
                    performance::play(
                        &phrase,
                        s,
                        &kicks,
                        role,
                        (cfg.edition >= 3).then_some(s.direction.strength[role]),
                        cfg.mask & s.mask & 2 != 0,
                        cfg.bank_patch[0].is_some() || cfg.external[0].is_some() || studio_selected(0, cfg.sound[0]),
                        cfg.external[0].is_none() && (5..9).contains(&cfg.sound[0]),
                        cfg.edition >= 4,
                        cfg.sections.get(i + 1).map(|next| next.name.as_str()),
                        role == 4 && cfg.external[4].is_none() && music::pack_for(4, cfg.sound[4]).is_some_and(|i| packs::PACKS[i].id == "ml-arranger:studio-emily-chords-v1"),
                    )
                }
            } else {
                vec![]
            };
            if let Some(player)=s.direction.band {
                band::personality(&mut notes,role,player.style,&chords,start,stop,p.ppq);
                // A guitar's rests are not instructions to stop the standalone drummer.
                if role != 0 || s.direction.drums.is_none_or(|d| d.steady_bar.is_none()
                    && (s.midi_phrase.is_none() || s.direction.keep[0])) {
                    band::perform(&mut notes,player,f.guide,&drum_guide,start,stop,p.ppq,s.seeds[role]);
                }
                notes.sort_by_key(|n|n.position);
            }
            if cfg.external[role].is_none() && cfg.bank_patch[role].is_none()
                && let Some([low, high]) = music::pack_for(role, cfg.sound[role])
                    .and_then(|i| packs::PACKS[i].key_range)
            {
                for note in &mut notes {
                    // Keep the harmony while voicing generated parts inside the sampled register.
                    if note.key < low {
                        note.key += (low - note.key).div_ceil(12) * 12;
                    } else if note.key > high {
                        note.key -= (note.key - high).div_ceil(12) * 12;
                    }
                }
            }
            if enabled && cfg.edition == 2 && cfg.mode == 0 {
                for &(a, b) in f
                    .guide
                    .rests
                    .iter()
                    .filter(|(a, b)| *a < stop && *b > start)
                {
                    notes.retain_mut(|n| {
                        let t = start + n.position;
                        if t < a {
                            n.length = n.length.min(a - t);
                        }
                        t < a || t >= b
                    });
                }
            }
            let mut controls = if enabled && cfg.edition >= 2 && role == 2 {
                performance::pedal(
                    &notes,
                    channels[role],
                    &cfg.grid,
                    start,
                    stop,
                    bar,
                    &s.direction,
                )
            } else {
                vec![]
            };
            if role == 2 && !controls.is_empty() && cfg.mode == 0 && cfg.edition == 2 {
                for &(a, b) in &f.guide.rests {
                    if a < stop && b > start {
                        let cut = a.saturating_sub(start);
                        controls.retain(|c| c.position < cut || start + c.position >= b);
                        controls.push(os_model::ControlPoint::new(
                            cut,
                            channels[role],
                            os_model::ControlPoint::SUSTAIN,
                            0,
                        ));
                    }
                }
                controls.sort_by_key(|c| c.position);
            }
            let mut pattern = Pattern {
                controls,
                name: Some(format!("{} · {}", s.name, ROLES[role])),
                length: Some(stop - start),
                notes,
                ..Default::default()
            };
            if enabled && (s.direction.keep[role] || s.held[role].is_some()) {
                if let Some(held) = s.held[role]
                    .as_ref()
                    .or_else(|| prior.and_then(|l| p.pattern(l.number)))
                {
                    let held = if role == 0 {s.drum_source.as_ref().map_or(held,|(base,_)|base)} else {held};
                    let generated = std::mem::take(&mut pattern.notes);
                    let source_length = prior.filter(|l| !l.normalize).and_then(|l|l.clip.as_ref()).filter(|clip| clip.window.is_some() || clip.pattern_rate() != 1. || clip.length != held.length.unwrap_or(clip.length))
                        .map_or(stop-start, |_| held.length.unwrap_or(stop-start).max(1));
                    pattern.length = Some(source_length);
                    pattern.notes = held.notes.clone();
                    pattern.controls = held.controls.clone();
                    pattern.notes.retain_mut(|n| {
                        n.channel = channels[role];
                        if n.position >= source_length {
                            return false;
                        }
                        n.length = n.length.min(source_length - n.position);
                        true
                    });
                    if f.independent && role != 0 && s.direction.follow_harmony
                        && s.direction.protected.is_empty() && (cfg.scale.is_some() || !f.guide.chords.is_empty()
                            || !arr.timeline.chords.is_empty() || !cfg.locked.is_empty()) {
                        voicing::follow(&mut pattern, start, &chords, role == 1);
                    }
                    if role == 0 && let Some((_,fill)) = &s.drum_source
                        && !(f.capture_drums && drums::active(s)) {
                        player_edit::shape_drums(&mut pattern.notes,&generated,s,&cfg.grid,start,stop,bar,*fill && !drums::active(s),channels[role]);
                    }
                    if f.independent && (role!=0 || !drums::active(s) || f.capture_drums) {
                        for (index,abs) in cfg.grid.lines(start,stop,bar).into_iter().enumerate() {
                            let size = cfg.grid.advance(abs,1,bar)-abs;
                            for edit in s.direction.edits.iter().filter(|e|e.role == role && e.bar == index as u32) {
                                edit.apply(&mut pattern.notes,channels[role],abs-start,size,(abs+size).min(stop)-start);
                            }
                        }
                    }
                    pattern.controls.retain(|c| c.position < source_length);
                    for c in &mut pattern.controls {
                        *c = os_model::ControlPoint::new(
                            c.position,
                            channels[role],
                            c.param(),
                            c.value,
                        );
                    }
                }
            }
            if enabled && role > 0 && f.independent && let Some(scale) = cfg.scale
                && !s.direction.keep[role] && s.held[role].is_none() && s.direction.edits.is_empty() {
                let allowed = os_model::chords::classes(music::SCALES[scale].0,cfg.key as u8);
                for n in &mut pattern.notes {
                    let tick = start.saturating_add(n.position);
                    if allowed[usize::from(n.key % 12)] || arr.timeline.chords.first().is_some_and(|c| c.tick <= tick)
                        || cfg.locked.iter().any(|(t,_)| *t <= tick && tick < cfg.grid.advance(*t,1,bar)) { continue; }
                    if let Some(key) = (n.key.saturating_sub(2)..=n.key.saturating_add(2).min(127))
                        .filter(|&k| allowed[usize::from(k%12)]).min_by_key(|k| k.abs_diff(n.key)) {
                        n.key = key;
                    }
                }
            }
            if enabled && role == 0 && drums::active(s) && !f.capture_drums {
                drums::render(&mut pattern,&cfg,&ranges,i,bar,channels[role],&p);
            }
            if enabled && !s.direction.protected.is_empty() && s.held[role].is_none()
                && let Some(base)=prior.and_then(|l|p.pattern(l.number)) {
                let locked=|pos|s.direction.protected.iter().any(|&(a,b)|(a..b).contains(&pos));
                pattern.notes.retain(|n|!locked(n.position));
                pattern.notes.extend(base.notes.iter().filter(|n|locked(n.position) && n.position<stop-start).map(|n|os_model::Note{channel:channels[role],..*n}));
                pattern.notes.sort_by_key(|n|n.position);
            }
            let spans = if enabled {
                vec![(start, stop - start)]
            } else {
                vec![]
            };
            // Keep the user's cuts, levels, fades and gaps. No extra full-length
            // placement is needed when all slices still play the same source.
            let slices = prior.filter(|l| enabled && f.independent && s.midi_phrase.is_some()
                && !l.placements_intact(&arr.clips)
                && l.aligned_slices(&p, &arr, (start, stop - start))
                && p.pattern(l.number).is_some_and(|pat| fingerprint(pat) == l.digest));
            let placed = if let Some(link) = slices {
                pattern.number = link.number;
                let mut updated = link.clone();
                updated.digest = fingerprint(&pattern);
                updated.sound = cfg.sound[role];
                *p.patterns.iter_mut().find(|pat| pat.number == link.number).unwrap() = pattern;
                Some(updated)
            } else {
                place_part(
                    &mut p,
                    &mut arr,
                    prior,
                    &mut next,
                    pattern,
                    i,
                    role,
                    cfg.sound[role],
                    rows[role],
                    spans,
                    f.independent.then_some((s.clip_group, s.clip_muted && !audition)),
                )?
            };
            if let Some(link) = placed {
                if role == 0
                    && let Some(actual) = p.pattern(link.number)
                {
                    kicks.extend(
                        actual
                            .notes
                            .iter()
                            .filter(|n| n.key == 36 && !n.muted())
                            .map(|n| n.position),
                    );
                }
                cfg.links.push(link)
            }
        }
    }
    cfg.inputs = source_fingerprints(&cfg, &f.guide, &chords, bar);
    cfg.written = chords
        .iter()
        .filter(|ch| !arr.timeline.chords.contains(ch) || cfg.written.contains(ch))
        .cloned()
        .collect();
    // Each placement has exactly one home. The playback copy reunites them once.
    let internal: std::collections::HashSet<_> = cfg
        .links
        .iter()
        .filter(|l| l.role < PLAYERS && cfg.output[l.role] == Destination::Internal)
        .map(|l| ClipSource::Pattern(l.number))
        .collect();
    let (hidden, visible) = arr
        .clips
        .into_iter()
        .partition(|c| internal.contains(&c.source));
    arr.timeline.arranger_clips = hidden;
    arr.timeline.arranger_clips.extend(other_hidden);
    arr.clips = visible;
    if f.independent {
        cfg.written.clear();
    } else {
        arr.timeline.chords = chords;
    }
    write_settings(&mut arr, cfg, f.session_role(), Some(f.style_genre))?;
    arr.clips.sort_by_key(|c| c.position);
    arr.markers.sort_by_key(|m| m.position);
    *p.arrangement_mut().unwrap() = arr;
    Ok(p)
}
fn monitor_mix(candidate: &mut Project, f: &Form, saved: &Settings) {
    let monitor_role = (f.monitor < 2).then_some(f.edit_role);
    let monitor_guide = if f.monitor == 1 {
        f.cfg.player_guide(f.edit_role).or(f.cfg.source)
    } else {
        None
    };
    let solo = if f.guide_listen.is_some_and(|(_, only)| only) {
        None
    } else {
        f.solo.or(monitor_role)
    };
    let mut solo_patterns = Vec::new();
    let mut muted_patterns = Vec::new();
    for l in &saved.links {
        if l.role < PLAYERS && f.muted_players[l.role] {
            muted_patterns.push(l.number);
        }
        if solo == Some(l.role) {
            solo_patterns.push(l.number)
        }
    }
    for c in &mut candidate.arrangement_mut().unwrap().clips {
        if solo.is_some()
            && (f.solo.is_some() || Some(c.track) != monitor_guide)
            && !matches!(c.source,ClipSource::Pattern(n) if solo_patterns.contains(&n))
            || matches!(c.source,ClipSource::Pattern(n) if muted_patterns.contains(&n))
            || f.guide_listen.is_some_and(|(track, solo)| {
                if solo {
                    c.track != track
                } else {
                    c.track == track
                }
            })
        {
            c.muted = true
        }
    }
}
fn play_from(
    app: &mut App,
    f: &Form,
    project: &Project,
    resume: Option<u32>,
) -> Result<u32, String> {
    play_range(app,f,project,resume,None,f.loop_section)
}
fn play_range(app:&mut App,f:&Form,project:&Project,resume:Option<u32>,span:Option<(u32,u32)>,looping:bool) -> Result<u32,String> {
    if app.transport.playing() {
        return Err("Stop song playback to audition the arrangement.".into());
    }
    let mut candidate = crate::rack::play_project_with(&app.state, project.clone());
    let mut hosts = crate::plugins::Plugins::builtins();
    hosts.set_rate(app.transport.sample_rate());
    let program = hosts
        .available
        .iter()
        .position(|p| p.desc.name == "ML Pure Player")
        .ok_or("ML Pure Player unavailable")?;
    let saved = f.settings_in(&candidate).ok_or("Missing take")?;
    for l in &saved.links {
        let Some(id) = candidate
            .pattern(l.number)
            .and_then(|p| p.notes.first())
            .map(|n| n.channel)
        else {
            continue;
        };
        let Some(row) = candidate.channels.iter().position(|c| c.index == id) else {
            continue;
        };
        if hosts.hosted.contains_key(&row) || app.plugins.hosted.contains_key(&row) {
            continue;
        }
        if let Some(plugin) = crate::project_plugins::wrapped_channel(&candidate.channels[row])
            .filter(|d| d.name == "ML Pure Player")
        {
            hosts.create_with(row, program, Some(&plugin.state))?;
        }
    }
    monitor_mix(&mut candidate, f, &saved);
    let (from, end) = if let Some(span)=span {span} else if f.loop_section || f.performance_page {
        saved.ranges(f.bar)[f.section]
    } else {
        (
            saved.start,
            saved.start.saturating_add(saved.duration(f.bar)),
        )
    };
    let map = candidate.tempo_map(app.state.tempo);
    let start = resume.filter(|t| *t >= from && *t < end).unwrap_or(from);
    let duration = (map.seconds(end as f64) - map.seconds(start as f64)).max(0.1);
    app.transport.arranger_preview(
        candidate,
        start,
        std::time::Duration::from_secs_f64(duration),
        hosts.instruments(),
        looping.then_some((from, end)),
    );
    Ok(start)
}
fn prepare_kit_hit(p: &mut Project, id: u16, key: u16) {
    let length = u32::from(p.ppq).max(1);
    p.patterns = vec![Pattern {
        number: 1,
        length: Some(length * 8),
        notes: vec![os_model::Note {
            key,
            velocity: 110,
            length: length / 2,
            ..os_model::Note::step(id, 0)
        }],
        ..Default::default()
    }];
    let mut arr = os_flp::project::default_arrangement();
    arr.clips = vec![Clip::new(0, length * 8, 0, ClipSource::Pattern(1))];
    p.current_arrangement = Some(arr.number);
    p.arrangements = vec![arr];
}
fn tap_kit(app: &mut App, f: &mut Form, key: u16) -> Result<(), String> {
    if f.legacy_drum_kit().is_some() && matches!(key, 41 | 43 | 45 | 47 | 48 | 50) {
        return Err("This legacy kit has no toms. Choose its sampled version under Instrument.".into());
    }
    if let Some((row, _, started)) = f.tap_voice
        && started.elapsed() < std::time::Duration::from_millis(1700)
        && (app.transport.preview_status().0
            || started.elapsed() < std::time::Duration::from_millis(60))
    {
        app.transport.arranger_tap(row, key);
        return Ok(());
    }
    // An applied kit already has a voice in the project mixer. A strike is
    // a timed note, so the live mic and send need no engine handover at all.
    let project = &app.state.project;
    if f.preview_from.is_none()
        && f.edit_role == 0
        && let Some(ch) = f.mix_channel(project)
        && let Some(row) = project.channels.iter().position(|c| c.index == ch.index)
        && app.plugins.hosted.contains_key(&row)
        && f.cfg.player_route[0].is_none_or(|route| route == ch.mixer_track)
        && f.cfg.player_volume[0].is_none_or(|v| f64::from(v) / 100. == ch.volume)
        && (f.cfg.external[0].is_some() || f.settings_in(project).is_some_and(|saved|
            saved.external[0].is_none() && saved.sound[0] == f.cfg.sound[0]
                && saved.bank_patch[0] == f.cfg.bank_patch[0] && saved.pieces == f.cfg.pieces))
    {
        if !app.transport.playing() { app.sync_live(); }
        app.transport.live_kit_hit(row, key);
        return Ok(());
    }
    let mut p = match &f.draft {
        Some(p) => p.clone(),
        None if f.cfg.mask & 1 != 0 => generation(app, f)?,
        None => app.state.project.clone(),
    };
    let id = f.cfg.external[0].or_else(|| {
        let cfg = f.settings_in(&p)?;
        cfg.links
            .iter()
            .filter(|l| l.role == 0)
            .find_map(|l| p.pattern(l.number)?.notes.first().map(|n| n.channel))
    });
    let row = if let Some(row) = id.and_then(|id| p.channels.iter().position(|c| c.index == id)) {
        row
    } else {
        let id = p
            .channels
            .iter()
            .map(|ch| ch.index)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Channel limit reached")?;
        p.channels
            .push(make_channel(app, 0, f.cfg.sound[0], id, 0, &f.cfg.pieces, f.cfg.bank_patch[0].as_ref())?);
        p.channels.len() - 1
    };
    if (f.preview_from.is_some() && app.transport.preview_status().0)
        || app.transport.playing() && app.plugins.hosted.contains_key(&row)
    {
        app.transport.arranger_tap(row, key);
        return Ok(());
    }
    if app.transport.playing() {
        return Err("Stop song playback to audition an unapplied kit.".into());
    }
    if let Some(v) = f.cfg.player_volume[0] { p.channels[row].volume = f64::from(v.min(100))/100.; }
    if let Some(t) = f.cfg.player_route[0] { p.channels[row].mixer_track = t; }
    let ch = &p.channels[row];
    let id = ch.index;
    let mut hosts = crate::plugins::Plugins::builtins();
    hosts.set_rate(app.transport.sample_rate());
    if !app.plugins.hosted.contains_key(&row)
        && let Some(plugin) = crate::project_plugins::wrapped_channel(ch)
    {
        let i = hosts
            .available
            .iter()
            .position(|d| d.desc.name == plugin.name)
            .ok_or("Instrument unavailable")?;
        hosts.create_with(row, i, Some(&plugin.state))?;
    }
    prepare_kit_hit(&mut p, id, key);
    f.tap_voice = Some((row, id, std::time::Instant::now()));
    app.transport.arranger_preview(
        p,
        0,
        std::time::Duration::from_secs(3),
        hosts.instruments(),
        None,
    );
    Ok(())
}
fn apply(app: &mut App, mut p: Project, player: Option<usize>) {
    // Printing hands these ordinary clips over to the Playlist only after Apply.
    if let Some(a) = p.arrangement_mut()
        && let Some(mut cfg) = read_settings(a.timeline.arranger.as_deref(), player)
    {
        for role in 0..PLAYERS {
            if cfg.links.iter().any(|l| l.role == role) {
                cfg.player_volume[role] = None;
                cfg.player_route[role] = None;
            }
            if cfg.output[role] == Destination::Playlist {
                cfg.links.retain(|l| l.role != role);
                if player.is_none() {
                    cfg.mask &= !(1 << role);
                }
                cfg.output[role] = Destination::Both;
            }
        }
        if let Err(error) = write_settings(a, cfg, player, None) {
            app.state.message = Some(error.into());
            return;
        }
    }
    let s = &mut app.state;
    let mut snaps = vec![
        Snap::ScoreArrangement(
            s.project.arrangements.clone(),
            s.project.current_arrangement,
            s.song_mode,
        ),
        Snap::Patterns {
            patterns: s.project.patterns.clone(),
            current: s.pattern,
        },
        Snap::Tail(Box::new(Tail::now(s, s.project.channels.len()))),
    ];
    for (row,(current, next)) in s.project.channels.iter_mut().zip(&p.channels).enumerate() {
        if current.index == next.index && (current.volume != next.volume || current.mixer_track != next.mixer_track) {
            snaps.push(Snap::Channel { row, ch: Some(Box::new(current.clone())) });
            current.volume = next.volume;
            current.mixer_track = next.mixer_track;
        }
    }
    let last = p.channels.iter().skip(s.project.channels.len()).map(|c| c.mixer_track).max().unwrap_or(0);
    crate::bounce_route::make(s, last, "Apply ML Arranger", Snap::Several(snaps));
    for ch in p.channels.into_iter().skip(s.project.channels.len()) {
        crate::rack::push_channel(s, ch)
    }
    s.project.patterns = p.patterns;
    s.project.arrangements = p.arrangements;
    s.project.current_arrangement = p.current_arrangement;
    s.song_mode = true;
    s.piano.dirty = true;
    s.playlist.sel.clear();
    pl::load_view(s);
    app.sync_wrapped();
    app.sync_live();
    app.state.message = Some("ML Arranger applied to the Playlist".into());
}
fn update_chart(f: &mut Form, project: &Project) {
    let chart = project.arrangement().map_or(&[][..], |a| &a.timeline.chords);
    if f.independent && f.cfg.no_parts {
        f.chart = f.guide.chords.iter().filter(|c| chart.iter().all(|ch| ch.tick > c.tick)).cloned().collect();
        f.chart.extend_from_slice(chart);
        return;
    }
    let duration = f.cfg.duration(f.bar);
    let end = f.cfg.start.saturating_add(if f.independent { duration } else { duration.min(f.bar.saturating_mul(512)) });
    f.chart = guide::player_harmony(
        &f.cfg,
        &f.guide,
        chart,
        f.bar,
        end,
        f.independent,
    );
}
fn uncertain_message(f: &Form) -> String {
    let bars: std::collections::BTreeSet<_> = f
        .guide
        .uncertain_ticks
        .iter()
        .map(|&tick| f.cfg.grid.number(tick, f.bar))
        .collect();
    let first = bars
        .into_iter()
        .take(5)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    format!("Review harmony in the Chord Chart · bars {first}")
}
fn changed_sections(f: &Form, chart: &[Chord]) -> String {
    if f.cfg.no_parts {
        return String::new();
    }
    if f.analysis_error.is_some() {
        return f.analysis_error.clone().unwrap_or_default();
    }
    let end = f.cfg.start.saturating_add(f.cfg.duration(f.bar));
    let chords = guide::player_harmony(&f.cfg, &f.guide, chart, f.bar, end, f.independent);
    let inputs = source_fingerprints(&f.cfg, &f.guide, &chords, f.bar);
    let changed: Vec<_> = f
        .cfg
        .sections
        .iter()
        .enumerate()
        .filter(|(i, _)| f.cfg.inputs.get(*i).is_some_and(|v| v != &inputs[*i]))
        .map(|(_, s)| s.name.as_str())
        .collect();
    if !changed.is_empty() {
        format!("Guide changed · preview {}", changed.join(", "))
    } else if f.guide.uncertain {
        uncertain_message(f)
    } else {
        String::new()
    }
}
fn accept_guide(s: &State, f: &mut Form, result: Result<guide::Guide, String>) {
    f.worker = None;
    match result {
        Ok(g) => {
            if !f.updating
                && f.independent
                && f.edit_role == 0
                && f.cfg.sections.len() == 1
                && f.cfg.sections[0].name == "Drums"
                && f.cfg.sections[0].midi_phrase.is_none()
                && let Some(&(row, source, at, len)) = f.cfg.clip_guides.first()
                && let Some(clip) = pl::clips(s)
                    .iter()
                    .find(|c| c.track == row && c.source == source && c.position == at && c.length == len)
                && let Ok(parts) = band_plan::drummer(s, clip, &g, f.cfg.genre, 1)
            {
                let d = &mut f.cfg.sections[0].direction;
                d.drums.get_or_insert_default().steady_bar = parts[0].steady_bar;
                d.strength[0] = 68;
                d.rhythm_id = parts[0].groove.clone();
            }
            f.guide = g;
            if let Some(stamp) = f.timeline.stamp {
                f.timeline.cache = Some((stamp, f.guide.clone()));
                timeline::infer(f);
                f.needs_score = !f.cfg.no_parts;
                f.draft = None;
                f.draft_links.clear();
            }
            f.analysis_error = None;
        }
        Err(e) => {
            f.analysis_error = Some(e);
        }
    }
}

pub(crate) fn tick(app: &mut App) {
    quick::poll(app);
    let check = matches!(app.state.dialogs.last().map(|m| &m.body), Some(Body::Arranger(f))
        if timeline::active(f) && f.band.is_none() && f.timeline.checked.is_none_or(|t| t.elapsed().as_millis() >= 500));
    if check {
        let mut modal = app.state.dialogs.pop().unwrap();
        let mut pending = None;
        if let Body::Arranger(f) = &mut modal.body {
            let previous = f.timeline.stamp;
            timeline::refresh_if_changed(&app.state,f);
            if f.worker.is_none() {
                if f.timeline.stamp != previous { drafts::refresh_guide(&mut app.state, f); }
                pending = f.timeline.pending.take();
            }
        }
        app.state.dialogs.push(modal);
        if let Some(action) = pending { command(app,action); return; }
    }
    let Some(Body::Arranger(f)) = app.state.dialogs.last_mut().map(|m| &mut m.body) else {
        return;
    };
    if f.workbench.poll() {
        if f.edit_role == 0 && !f.workbench.matches.is_empty() {
            styles::show_matches(f);
        }
        app.invalidate();
        return;
    }
    let old_host_tick = f.host_tick;
    f.host_tick = (f.independent && app.transport.song() && app.transport.playing())
        .then(|| app.transport.tick().max(0.) as u32);
    let previous_tick = f.preview_tick;
    if let Some(start) = f.preview_from {
        let (active, elapsed) = app.transport.preview_status();
        if active {
            let map = app.state.session.project.tempo_map(app.state.tempo);
            let mut seconds = map.seconds(f64::from(start)) + elapsed;
            if f.loop_section {
                let (a, b) = if f.styles.auditioning {
                    f.styles.span.unwrap_or_else(|| f.cfg.ranges(f.bar)[f.section])
                } else { f.cfg.ranges(f.bar)[f.section] };
                let a = map.seconds(f64::from(a));
                let b = map.seconds(f64::from(b));
                if b > a {
                    seconds = a + (seconds - a).rem_euclid(b - a);
                }
            }
            f.preview_tick = Some(map.tick(seconds) as u32);
        } else if f.preview_tick.is_some() {
            f.styles.auditioning = false;
            f.preview_tick = None;
            f.preview_from = None;
        }
    }
    if f.packs_page && std::time::Instant::now() >= f.pack_refresh {
        f.pack_refresh = std::time::Instant::now() + std::time::Duration::from_millis(250);
        let status = sound_setup::statuses();
        if f.pack_status != status {
            f.pack_status = status;
            app.invalidate();
            return;
        }
    }
    if f.worker.is_none() && f.quick_add {
        command(app, Hit::QuickApply);
        return;
    }
    if f.workspace
        && f.band.is_none()
        && f.needs_score
        && f.worker.is_none()
        && !matches!(app.drag, Some(crate::app::Drag::ArrangerVolume { .. } | crate::app::Drag::ArrangerStrength { .. } | crate::app::Drag::ArrangerNotes))
    {
        f.needs_score = false;
        if !f.cfg.no_parts && f.analysis_error.is_none() && (f.cfg.mask != 0 || f.cfg.mode == 1) {
            let mut modal = app.state.dialogs.pop().unwrap();
            if let Body::Arranger(f) = &mut modal.body {
                match generation(app, f) {
                    Ok(p) => {
                        f.draft = Some(p);
                        f.index_draft();
                    }
                    Err(e) => f.message = e,
                }
            }
            app.state.dialogs.push(modal);
        }
        app.invalidate();
        return;
    }
    if f.queued_take
        .is_some_and(|at| std::time::Instant::now() >= at)
    {
        f.queued_take = None;
        command(app, Hit::Preview);
        return;
    }
    if let Some(rx) = &f.worker {
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("Guide analysis stopped".into()),
        };
        let mut modal=app.state.dialogs.pop().unwrap();
        let Body::Arranger(f)=&mut modal.body else { unreachable!() };
        accept_guide(&app.state,f, result);
        drafts::refresh_guide(&mut app.state, f);
        let chart = app
            .state
            .project
            .arrangement()
            .map_or(&[][..], |a| &a.timeline.chords);
        update_chart(f, &app.state.project);
        f.message = changed_sections(f, chart);
        let pending = f.timeline.pending.take().filter(|_| f.analysis_error.is_none());
        app.state.dialogs.push(modal);
        if let Some(action) = pending {
            command(app, action);
        }
        app.invalidate();
    } else if previous_tick != f.preview_tick || old_host_tick != f.host_tick {
        if f.independent && !f.fit_song && let Some(tick) = f.preview_tick.or(f.host_tick) {
            f.reveal_tick(tick);
        }
        app.invalidate();
    }
}
fn next_source(s: &State, selected: Option<u16>) -> Option<u16> {
    let mut rows: Vec<_> = pl::clips(s)
        .iter()
        .filter(|c| !c.muted)
        .map(|c| c.track)
        .collect();
    rows.sort();
    rows.dedup();
    rows.into_iter().find(|t| selected.is_none_or(|n| *t > n))
}
pub(crate) fn drag_song_edge(
    right: bool,
    edge: u32,
    fixed: u32,
    total: u32,
    width: u32,
    dx: f32,
) -> Hit {
    let delta = (dx * total as f32 / width.max(1) as f32).round() as i32;
    let edge = edge.saturating_add_signed(delta);
    if right {
        Hit::SongViewport(fixed, edge.clamp(fixed + 1, total) - fixed)
    } else {
        let left = edge.min(fixed - 1);
        Hit::SongViewport(left, fixed - left)
    }
}

fn section_after_move(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && index <= to {
        index - 1
    } else if to <= index && index < from {
        index + 1
    } else {
        index
    }
}

pub(crate) fn import_midi(app: &mut App, path: &std::path::Path) {
    let Some(mut modal) = app.state.dialogs.pop() else { return };
    if let Body::Arranger(form) = &mut modal.body
        && form.independent
        && crate::workspace_visibility::shown(MIDI_VISIBLE)
    {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let data = midi::file(path);
        if form.inline_styles() && form.player_tab == PlayerTab::Styles {
            match data {
                Ok(bytes) => styles::import(form, name, bytes),
                Err(error) => form.styles.report(error),
            }
        } else if form.workbench.open && form.edit_role >= 2 {
            let mut view = std::mem::take(&mut form.workbench);
            let result = data.and_then(|bytes| workbench::load_phrase(form, &mut view, app.state.project.ppq, name, &bytes));
            view.report(result);
            form.workbench = view;
            form.picker = None;
        } else if let Err(error) = data.and_then(|bytes| midi::load(app, form, name, &bytes, false)) {
            form.message = error;
        }
        update_chart(form, &app.state.project);
    }
    app.state.dialogs.push(modal);
    app.modal_changed();
}

pub(crate) fn import_bass_audio(app: &mut App, path: &std::path::Path) {
    let Some(mut modal) = app.state.dialogs.pop() else { return };
    if let Body::Arranger(f) = &mut modal.body
        && f.workbench.open && f.edit_role == 1
    {
        let mut view = std::mem::take(&mut f.workbench);
        let result = workbench::file(app, f, &mut view, path);
        view.report(result);
        f.workbench = view;
    }
    app.state.dialogs.push(modal);
    app.modal_changed();
}

pub(crate) fn styles_back(app: &mut App) {
    command(app, Hit::Styles(styles::Hit::Back));
}

pub(crate) fn tools_back(app: &mut App) {
    command(app, Hit::Workbench(workbench::Hit::Back));
}

pub(crate) fn tools_preview(app: &mut App) {
    command(app, Hit::Workbench(workbench::Hit::Preview));
}

pub fn command(app: &mut App, hit: Hit) {
    if !matches!(
        app.state.dialogs.last().map(|m| &m.body),
        Some(Body::Arranger(_))
    ) {
        return;
    }
    if hit == Hit::ImportBassAudio {
        if matches!(app.state.dialogs.last().map(|m| &m.body), Some(Body::Arranger(f)) if f.tools_open() && f.edit_role == 1) {
            use crate::filedlg::{FileDlg, Mode};
            let dialog = FileDlg::new(Mode::Open, "Open bass recording", "arranger-bass-audio", crate::dialog::Then::ArrangerBassAudio)
                .filter("Audio file", &["wav", "flac", "aiff", "aif", "ogg", "mp3", "m4a"]);
            app.file_dialog(dialog);
        }
        return;
    }
    if hit == Hit::ImportMidi && crate::workspace_visibility::shown(MIDI_VISIBLE) {
        use crate::filedlg::{FileDlg, Mode};
        let dialog = FileDlg::new(Mode::Open, "Import MIDI phrase", "arranger-midi", crate::dialog::Then::ArrangerMidi)
            .filter("MIDI file", &["mid", "midi"]);
        app.file_dialog(dialog);
        return;
    }
    let mut modal = app.state.dialogs.pop().unwrap();
    let Body::Arranger(f) = &mut modal.body else {
        unreachable!()
    };
    if !timeline::active(f) && f.worker.is_some() && f.independent {
        // A long guitar guide may still be loading when the first row is
        // clicked. Play only the latest choice once analysis has finished.
        let preview = Hit::Styles(styles::Hit::Preview);
        if hit == preview {
            f.timeline.pending = Some(hit);
            f.styles.report("Reading guide…".into());
            app.state.dialogs.push(modal);
            app.invalidate();
            return;
        }
        if f.timeline.pending == Some(preview) {
            f.timeline.pending = None;
        }
    }
    if timeline::active(f) {
        use styles::Hit as Style;
        let needs_harmony = matches!(hit,
            Hit::DropStyleAt(_) | Hit::DropStyle(_) | Hit::Preview | Hit::PreviewBar | Hit::Apply | Hit::PlaylistTransport |
            Hit::LoadMidi(_) | Hit::AddSection | Hit::MoveClip(..) | Hit::ResizeClip(..) |
            Hit::Duplicate | Hit::PasteSection | Hit::NudgeClip(_) | Hit::Selection(_) |
            Hit::Styles(Style::Use | Style::Preview | Style::Replace(_) | Style::Place(_)));
        if needs_harmony {
            timeline::refresh_if_changed(&app.state, f);
            if f.worker.is_some() {
                if f.timeline.pending.is_some() && matches!(hit, Hit::Apply | Hit::PlaylistTransport) {
                    f.message = "Finishing the pending part. Apply after it appears.".into();
                    app.state.dialogs.push(modal);
                    app.invalidate();
                    return;
                }
                f.timeline.pending = Some(hit);
                f.message = "Reading Playlist harmony…".into();
                app.state.dialogs.push(modal);
                app.invalidate();
                return;
            }
        } else if !matches!(hit, Hit::ZoomSong(_) | Hit::ScrollTo(_) | Hit::ScrollSong(_)) {
            f.timeline.pending = None;
        }
    }
    if let Hit::Select(picker @ (Picker::Harmony | Picker::Scale(_)), choice) = hit {
        let manual = match picker {
            Picker::Scale(key) if key < 12 && choice < music::SCALES.len() => Some((key,choice)),
            _ => None,
        };
        if f.independent && (manual.is_some() || picker == Picker::Harmony && (choice == 0 || timeline::available(f))) {
            let prior = f.section_state();
            let track = choice.checked_sub(2).and_then(|i| u16::try_from(i).ok()).filter(|_| manual.is_none());
            if let Some((key,scale)) = manual {
                f.cfg.key = key;
                f.cfg.scale = Some(scale);
                f.cfg.progression = 0;
            } else {
                f.cfg.scale = None;
            }
            f.cfg.chart_only = manual.is_some() || choice == 1;
            timeline::sync_key(f);
            if f.edit_role != 0 {
                f.cfg.source = track;
                f.cfg.clip_guides.clear();
                f.cfg.rhythm = track;
                f.cfg.player_guides[f.edit_role] = track;
                f.guide_listen = None;
                f.monitor = usize::from(track.is_some());
            }
            f.picker = None;
            f.draft = None;
            f.needs_score = !f.cfg.no_parts;
            f.remember_edit(prior);
            refresh_sources(&app.state, f);
            update_chart(f, &app.state.project);
            f.message = if f.worker.is_some() { "Reading Playlist harmony…".into() } else { "Harmony source updated".into() };
            drafts::save(app, f);
        }
        app.state.dialogs.push(modal);
        app.modal_changed();
        return;
    }
    if let Hit::Band(action)=hit {
        let next=band::command(app,f,action);
        if !matches!(next,band::Next::Dismiss){app.state.dialogs.push(modal);}
        match next {
            band::Next::Dispatch(h)=>command(app,h),
            band::Next::Route(r)=>band::pick(app,r),
            band::Next::Dismiss=>app.modal_changed(),
            _=>app.invalidate(),
        }
        return;
    }
    if f.band.is_some() && hit!=Hit::Close {
        app.state.dialogs.push(modal);
        return;
    }
    if let Hit::Notes(hit) = hit {
        note_editor::command(app,f,hit);
        drafts::save(app, f);
        app.state.dialogs.push(modal);
        app.invalidate();
        return;
    }
    if let Hit::PlayerVolume(percent) = hit {
        let role = f.edit_role;
        let volume = percent.min(100);
        let moved = volume != f.player_volume(&app.state.project);
        let first_change = match &mut app.drag {
            Some(crate::app::Drag::ArrangerVolume{changed,..}) => {
                let first = !*changed;
                *changed |= moved;
                first
            }
            _ => true,
        };
        if moved && first_change && f.independent { f.remember_edit(f.section_state()); }
        let gain = f64::from(volume) / 100.;
        let id = f.tap_voice.filter(|_|role == 0).map(|(_,id,_)|id).or(f.cfg.external[role]).or_else(|| {
            let project = f.draft.as_ref()?;
            let settings = f.settings_in(project)?;
            settings.links.iter().filter(|l| l.role == role)
                .find_map(|l| project.pattern(l.number)?.notes.first().map(|n| n.channel))
        }).or_else(|| f.mix_channel(&app.state.project).map(|ch| ch.index));
        if let Some(id)=id {
            if let Some(ch)=f.draft.as_mut().and_then(|p|p.channels.iter_mut().find(|c|c.index==id)) { ch.volume=gain; }
        }
        let preview_id = id.filter(|_|f.preview_from.is_some() || f.tap_voice.is_some());
        if preview_id.is_some() || app.transport.playing() {
            app.transport.arranger_volume(role, preview_id, gain);
        }
        f.cfg.player_volume[role]=Some(volume);
        f.draft_dirty=true;
        f.needs_score=true;
        if !matches!(app.drag,Some(crate::app::Drag::ArrangerVolume{..})) { drafts::save(app,f); }
        app.state.dialogs.push(modal);
        app.invalidate();
        return;
    }
    if let Hit::EditSectionNotes(index) = hit {
        let enabled = note_editor::enabled(f);
        app.state.dialogs.push(modal);
        command(app,Hit::PickSection(index));
        if enabled {command(app,Hit::PlayerTab(PlayerTab::Edit));}
        else {command(app,Hit::SectionMenu(index));}
        return;
    }
    if !matches!(hit,Hit::ListOffset(..) | Hit::TimelineArea | Hit::TimelineSpan(..) | Hit::ListArea(..) | Hit::PreviewBar | Hit::Preview | Hit::Stop | Hit::UndoSection | Hit::RedoSection) {
        f.notes.focused = false;
    }
    if matches!(hit, Hit::PickSection(_) | Hit::Locate(..) | Hit::Resize(..) | Hit::Notes(_) | Hit::SectionMenu(_)) {
        f.chord_editor.focused = false;
    }
    if hit == Hit::PlaylistTransport && f.independent {
        drafts::save(app, f);
        if app.transport.playing() && app.transport.song() {
            app.act(crate::app::Action::Stop);
        } else {
            workbench::stop(app, f);
            let start = if matches!(f.player_tab, PlayerTab::Chart | PlayerTab::Overview) {
                f.chord_editor.selected.unwrap_or(app.state.playlist.pos)
            } else { f.cfg.bar_cursor(f.section, f.bar_index, f.bar) };
            app.state.playlist.pos = start;
            app.play_song_from(start);
        }
        app.state.dialogs.push(modal);
        app.invalidate();
        return;
    }
    if matches!(hit,Hit::UndoSection | Hit::RedoSection) {
        let undo = hit == Hit::UndoSection;
        if let Some(state) = if undo {f.section_undo.pop()} else {f.section_redo.pop()} {
            workbench::stop(app,f);
            let current = f.section_state();
            if undo {f.section_redo.push(current);} else {f.section_undo.push(current);}
            f.selected = state.selected; f.paste_tick = state.cursor;
            let reanalyze = f.cfg.source != state.cfg.source || f.cfg.chart_only != state.cfg.chart_only
                || f.cfg.clip_guides != state.cfg.clip_guides || f.cfg.mode != state.cfg.mode;
            f.cfg = state.cfg;
            f.deleted = state.deleted;
            f.touched = state.touched;
            f.section = state.section;
            f.bar_index = state.bar;
            f.draft = None;
            f.draft_links.clear();
            f.previous = None;
            let note_focus = f.notes.focused;
            f.notes.clear();
            f.notes.focused = note_focus;
            f.workbench = Default::default();
            f.picker = None;
            f.needs_score = true;
            f.draft_dirty = true;
            if reanalyze { refresh_sources(&app.state,f); }
            timeline::sync_key(f);
            f.message = if undo {"Edit undone"} else {"Edit restored"}.into();
            f.reveal_bar();
            update_chart(f, &app.state.project);
        }
        drafts::save(app, f);
        app.state.dialogs.push(modal);
        app.modal_changed();
        return;
    }
    if f.independent && let Hit::Selection(action) = hit {
        if f.origin == app.state.project.arrangement().map_or(0, |a|a.number) {
            match clip_edit::selection(app,f,action) {
                Ok(true) => { workbench::stop(app,f); update_chart(f,&app.state.project); drafts::save(app,f); }
                Ok(false) => {}
                Err(e) => f.message = e,
            }
        }
        f.picker = None;
        app.state.dialogs.push(modal);
        app.modal_changed();
        return;
    }
    if matches!(hit, Hit::CopySection | Hit::CutSection) && !f.cfg.no_parts {
        let role = f.edit_role;
        let mut part = f.cfg.sections[f.section].clone();
        part.bars = f.section_bars(f.section);
        let clean = if role == 0 && drums::active(&part) {
            generate_take(app,f,true).ok().and_then(|p| drums::captured(&p,f))
        } else {None};
        if let Some(pattern) = clean.map(std::borrow::Cow::Owned).or_else(||workspace::part(f, &app.state, role, f.section)) {
            part.held[role] = Some(pattern.into_owned());
            part.direction.keep[role] = true;
            if role == 0 && drums::active(&f.cfg.sections[f.section]) { drums::retain_source(&mut part); }
        }
        let chords = f.cfg.locate_locked_chords(f.bar).into_iter().filter_map(|(section,bar,name)| (section == f.section).then_some((bar,name))).collect();
        f.copied_section = Some((role,part,chords));
        f.message = format!("Copied {}", f.section_label());
        f.picker = None;
        app.state.dialogs.push(modal);
        if hit == Hit::CutSection { command(app,Hit::RemoveSection); } else { app.invalidate(); }
        return;
    }
    if hit == Hit::PasteSection && !f.copied_section.as_ref().is_some_and(|(role,_,_)| *role == f.edit_role) {
        f.message = "Copy a section from this player first".into();
        app.state.dialogs.push(modal);
        app.invalidate();
        return;
    }
    if let Hit::PlayerTab(tab) = hit {
        if f.styles.auditioning && tab != PlayerTab::Styles { workbench::stop(app, f); }
        if tab == PlayerTab::Chart && !chord_chart::can_edit(f)
            || tab == PlayerTab::Drums && (f.edit_role != 0 || !crate::workspace_visibility::shown(DRUMS_VISIBLE)) {
            app.state.dialogs.push(modal);
            return;
        }
        f.player_tab = tab;
        f.notes.clear();
        f.notes.focused = tab == PlayerTab::Edit;
        f.chord_editor.focused = tab == PlayerTab::Chart;
        f.workspace = true;
        f.packs_page = false;
        f.performance_page = false;
        f.sections_page = false;
        f.workbench.open = false;
        f.styles.search_focus = false;
        f.picker = None;
        app.state.dialogs.push(modal);
        app.invalidate();
        return;
    }
    if let Hit::Chart(hit) = hit {
        chord_chart::command(app, f, hit);
        app.state.dialogs.push(modal);
        app.modal_changed();
        return;
    }
    if let Hit::OverviewPart(role, at) = hit {
        if f.independent {
            let view = f.view_bar;
            switch_player(app, f, role);
            f.view_bar = view;
            f.player_tab = PlayerTab::Instrument;
            f.chord_editor.focused = false;
            if let Some(at) = at && let Some(index) = f.cfg.ranges(f.bar).iter().position(|&(a, b)| (a..b).contains(&at)) {
                f.section = index;
                f.bar_index = 0;
            }
            update_chart(f, &app.state.project);
        }
        app.state.dialogs.push(modal);
        app.modal_changed();
        return;
    }
    if let Hit::SongViewport(start, bars) = hit {
        f.chord_editor.zoom = None;
        let total = f.song_bounds(&app.state).2;
        f.zoom_bars = bars.clamp(1, total);
        f.view_bar = start.min(total - f.zoom_bars);
        f.fit_song = !f.independent && f.zoom_bars == total;
        app.state.dialogs.push(modal);
        app.invalidate();
        return;
    }
    if let Hit::ListOffset(grid, offset) = hit {
        match grid {
            ScrollList::Notes => f.lane_scroll[f.edit_role] = Some(offset),
            ScrollList::Styles => f.styles.page = offset,
            ScrollList::Filters => f.styles.filter_scroll = offset,
            ScrollList::Packs => f.pack_page = offset,
            ScrollList::Menu => f.picker_page = offset,
        }
        app.state.dialogs.push(modal);
        app.invalidate();
        return;
    }
    if let Hit::PatternBar(delta) = hit {
        let bars = f.cfg.bar_counts(f.bar);
        if delta < 0 && f.bar_index == 0 && f.section > 0 {
            f.section -= 1; f.bar_index = bars[f.section].saturating_sub(1);
        } else if delta > 0 && f.bar_index + 1 >= bars[f.section] && f.section + 1 < bars.len() {
            f.section += 1; f.bar_index = 0;
        } else {
            f.bar_index = f.bar_index.saturating_add_signed(i32::from(delta)).min(bars[f.section].saturating_sub(1));
        }
        f.workbench = Default::default();
        f.styles.reset_context();
        f.reveal_bar();
        app.state.dialogs.push(modal);
        app.invalidate();
        return;
    }
    if matches!(hit, Hit::TimelineArea | Hit::TimelineSpan(..) | Hit::ListArea(..)) {
        app.state.dialogs.push(modal);
        return;
    }
    if matches!(hit, Hit::SearchCaret(_)) && f.inline_styles() && f.picker.is_none() {
        if f.styles.auditioning { workbench::stop(app, f); }
        f.styles.search_focus = true;
    } else if !matches!(hit, Hit::Styles(_)) { f.styles.search_focus = false; }
    if matches!(hit, Hit::DropStyle(_) | Hit::DropStyleAt(_)) {
        f.notes.clear();
        if f.origin == app.state.project.arrangement().map_or(0, |a| a.number) {
            match hit {
                Hit::DropStyle(section) if !f.cfg.no_parts && section < f.cfg.sections.len() => {
                    styles::handle(app, f, styles::Hit::Replace(section));
                }
                Hit::DropStyleAt(tick) => styles::handle(app, f, styles::Hit::Place(tick)),
                _ => {}
            }
            f.reveal_bar();
            update_chart(f, &app.state.project);
        }
        drafts::save(app, f);
        app.state.dialogs.push(modal); app.modal_changed(); return;
    }
    if let Hit::Styles(hit) = hit {
        f.notes.clear();
        if f.origin == app.state.project.arrangement().map_or(0, |a| a.number) {
            styles::handle(app, f, hit);
            update_chart(f, &app.state.project);
        } else {
            f.styles.report("Arrangement changed. Reopen ML Arranger.".into());
        }
        drafts::save(app, f);
        app.state.dialogs.push(modal);
        app.modal_changed();
        return;
    }
    if let Hit::Workbench(hit) = hit {
        f.notes.clear();
        let mut view = std::mem::take(&mut f.workbench);
        let result = workbench::handle(app, f, &mut view, hit);
        view.report(result);
        f.workbench = view;
        update_chart(f, &app.state.project);
        drafts::save(app, f);
        app.state.dialogs.push(modal);
        app.modal_changed();
        return;
    }
    if f.independent && matches!(hit, Hit::MoveClip(..) | Hit::NudgeClip(_) | Hit::SliceClip(_) | Hit::ResizeClip(..) | Hit::SetBars(_) |
        Hit::SectionBars(_) | Hit::TogglePlaylistPlayback | Hit::ResetArranger(..))
        && f.origin != app.state.project.arrangement().map_or(0, |a| a.number)
    {
        f.message = "Arrangement changed. Reopen ML Arranger.".into();
        app.state.dialogs.push(modal);
        app.invalidate();
        return;
    }
    if f.independent {
        let edit = match hit {
            Hit::MoveClip(start, copy) => Some(clip_edit::Edit::Move(start, copy)),
            Hit::SliceClip(tick) => Some(clip_edit::Edit::Slice(tick)),
            Hit::ResizeClip(left, tick) => Some(if left {clip_edit::Edit::ResizeStart(tick)} else {clip_edit::Edit::Resize(tick)}),
            Hit::NudgeClip(dir) if f.clip_selection() != 0 => {
                let start = f.clip_start(f.section);
                let unit = app.pl_grid().map_or(u32::from(app.state.project.ppq).max(1), |rect| pl::PGeom::new(&app.state,rect).snap_unit(pl::grid_snap(&app.state),start));
                Some(clip_edit::Edit::Move(start.saturating_add_signed(i32::from(dir) * unit as i32), false))
            }
            Hit::SetBars(_) | Hit::SectionBars(_) if !f.cfg.no_parts => {
                let bars = match hit {
                    Hit::SetBars(bars) => bars,
                    Hit::SectionBars(dir) => f.section_bars(f.section).saturating_add_signed(i32::from(dir)),
                    _ => unreachable!(),
                }.clamp(1, 128);
                let end = f.cfg.grid.advance(f.clip_start(f.section), bars, f.bar);
                Some(clip_edit::Edit::Resize(end))
            }
            _ => None,
        };
        if let Some(edit) = edit {
            if let Err(error) = clip_edit::edit(app, f, edit) { f.message = error; }
            else {
                workbench::stop(app, f);
                update_chart(f, &app.state.project);
            }
            drafts::save(app, f);
            app.state.dialogs.push(modal);
            app.modal_changed();
            return;
        }
        match hit {
            Hit::ClipTool(slice) => { f.extra_tool=None; f.slicing = slice; f.select_tool = false; f.picker=None; }
            Hit::TimelineTool(tool) => { f.extra_tool=Some(tool); f.slicing=false; f.select_tool=false; f.picker=None; }
            Hit::SelectTool => { f.extra_tool=None; f.slicing = false; f.select_tool = true; f.picker=None; }
            Hit::TogglePlaylistPlayback => {
                let s = &mut app.state;
                let enabled = !drafts::playing(&s.project);
                let snapshot = Snap::ScoreArrangement(s.project.arrangements.clone(), s.project.current_arrangement, s.song_mode);
                history::record(s, "Arranger Playlist playback", snapshot);
                pl::arr_mut(s).timeline.arranger_playback = Some(enabled);
                s.piano.dirty = true;
            }
            Hit::ResetArranger(false) => f.confirm_reset = !f.confirm_reset,
            Hit::ResetArranger(true) if f.confirm_reset => {
                app.transport.stop_preview();
                let s = &mut app.state;
                let snapshot = Snap::ScoreArrangement(s.project.arrangements.clone(), s.project.current_arrangement, s.song_mode);
                history::record(s, "Reset ML Arranger", snapshot);
                let arr = pl::arr_mut(s);
                arr.timeline.arranger = None;
                arr.timeline.arranger_drafts = None;
                arr.timeline.arranger_clips.clear();
                arr.timeline.arranger_chords.clear();
                s.playlist.arranger_focus = None;
                s.piano.dirty = true;
                open_players(app, None, 7);
                return;
            }
            _ => {}
        }
        if matches!(hit, Hit::TimelineTool(_) | Hit::SelectTool | Hit::ClipTool(_) | Hit::TogglePlaylistPlayback | Hit::ResetArranger(false)) {
            app.state.dialogs.push(modal);
            app.invalidate();
            return;
        }
    }
    f.confirm_reset = false;
    let prior = (f.independent && matches!(hit,
        Hit::AddSection | Hit::RemoveSection | Hit::SplitSection | Hit::PasteSection | Hit::Duplicate | Hit::MoveTo(_) |
        Hit::SectionType(_) | Hit::FinishRename(true) | Hit::SectionBars(_) | Hit::SetBars(_) |
        Hit::DrumPreset(_) | Hit::ApplyPhrase(_) | Hit::GridCell(..) | Hit::MoveNote(..) | Hit::Select(Picker::Drum(_) | Picker::Mixer | Picker::Fills | Picker::Ghosts | Picker::Activity(_) | Picker::Density | Picker::Technique,_)
    )).then(|| f.section_state());
    let mut close = false;
    let mut reopen_players = false;
    let mut work = || -> Result<(), String> {
        if let Hit::SearchCaret(index) = hit {
            f.rhythm_search.place(index, app.shift);
            return Ok(());
        }
        f.menu_position = None;
        if let Hit::Menu(menu) = hit {
            f.phrase = None;
            f.picker_page = 0;
            f.picker = menu.filter(|m| f.picker != Some(*m));
            if f.picker == Some(Picker::Instrument) { f.shared_banks = ml_pure_player::catalog::shared_banks(); }
            if f.rhythm_search_open() {
                f.rhythm_search.select_all();
            }
            return Ok(());
        }
        f.picker = None;
        if !matches!(hit, Hit::HitDrum(_) | Hit::PieceMenu(_)) {
            f.tap_voice = None;
        }
        if !matches!(hit, Hit::Rename | Hit::FinishRename(_)) {
            f.rename = None;
        }
        if hit == Hit::MigratePlayers {
            if !f.independent {
                migrate_players(app, f.edit_role)?;
                app.transport.stop_preview();
                reopen_players = true;
                close = true;
            }
            return Ok(());
        }
        if let Hit::LoadMidi(index) = hit {
            if f.independent && crate::workspace_visibility::shown(MIDI_VISIBLE) {
                let (name, data) = midi::bundled(f.edit_role, index)?;
                if f.workbench.open && f.edit_role >= 2 {
                    let mut view = std::mem::take(&mut f.workbench);
                    let result = workbench::load_phrase(f, &mut view, app.state.project.ppq, name, &data);
                    view.report(result);
                    f.workbench = view;
                    f.picker = None;
                } else {
                    midi::load(app, f, name, &data, true)?;
                }
            }
            return Ok(());
        }
        if f.independent && matches!(hit, Hit::GridCell(..) | Hit::MoveNote(..) | Hit::SplitSection | Hit::DrumPreset(_) | Hit::Select(Picker::Drum(_) | Picker::Fills | Picker::Ghosts | Picker::Activity(_),_)) {
            player_edit::normalize(&mut f.cfg, &app.state.project, f.section, f.edit_role);
        }
        if matches!(hit,Hit::DrumPreset(_) | Hit::Select(Picker::Drum(_),_) | Hit::HearTransition(_))
            && (!f.independent || f.cfg.no_parts || f.edit_role!=0 || !crate::workspace_visibility::shown(DRUMS_VISIBLE)
                || f.cfg.detached.contains(&(f.section,0))) {
            return Err("Select a linked drum section first.".into());
        }
        let mut moved = vec![];
        if let Hit::MoveNote(bar, step, key, ..) = hit {
            if !f.independent && f.cfg.sections[f.section].direction.keep[f.edit_role] {
                return Err("Unlock the take to move its notes.".into());
            }
            let abs = f.cfg.bar_cursor(f.section, bar, f.bar);
            let start = f.cfg.ranges(f.bar)[f.section].0;
            let from = abs - start;
            let size = (f.cfg.grid.advance(abs, 1, f.bar) - abs).max(1);
            let base = from + (u32::from(step) * size).div_ceil(16);
            if let Some(p) = workspace::part(f, &app.state, f.edit_role, f.section) {
                moved.extend(
                    p.notes
                        .iter()
                        .filter(|n| {
                            !n.muted()
                                && n.key == key
                                && n.position >= from
                                && u64::from(n.position - from) * 16 / u64::from(size)
                                    == u64::from(step)
                        })
                        .map(|n| {
                            let mut n = *n;
                            n.position = n.position.saturating_sub(base);
                            n
                        }),
                );
            }
            if moved.is_empty() {
                return Ok(());
            }
        }
        let split = if hit == Hit::SplitSection {
            if f.cfg.sections.len() >= 64 { return Err("The Arranger supports 64 sections".into()); }
            let (a,b) = f.cfg.ranges(f.bar)[f.section];
            let at = f.cfg.bar_cursor(f.section,f.bar_index,f.bar);
            if at <= a || at >= b {return Err("Select a bar after the start of this section to split it".into());}
            let draft = generate_take(app,f,f.edit_role==0)?;
            let saved = f.settings_in(&draft).ok_or("Missing section")?;
            let mut section = f.cfg.sections[f.section].clone();
            section.bars = f.section_bars(f.section);
            section.held[f.edit_role] = saved.links.iter().find(|l| l.section == f.section && l.role == f.edit_role)
                .and_then(|l|draft.pattern(l.number)).cloned();
            Some((section,at-a,b-a))
        } else {None};
        if f.independent && f.edit_role == 0 && f.cfg.sections[f.section].direction.keep[0]
            && matches!(hit, Hit::DrumPreset(_) | Hit::Select(Picker::Drum(_) | Picker::Activity(_) | Picker::Ghosts | Picker::Fills, _)) {
            let enable_fill = matches!(hit,Hit::Select(Picker::Fills,_));
            let sec = &mut f.cfg.sections[f.section];
            if let Some((_,fill)) = &mut sec.drum_source { *fill |= enable_fill; }
            else if let Some(pattern) = sec.held[0].clone().or_else(|| f.cfg.links.iter().find(|l| l.role == 0 && l.section == f.section).and_then(|l|app.state.project.pattern(l.number)).cloned()) {
                sec.drum_source = Some((pattern,enable_fill));
            }
        }
        let mut wave = None;
        let mut rename = None;
        let preview_bar = hit == Hit::PreviewBar;
        let hit = match hit {
            Hit::SharedBank(index) => {
                let path = f.shared_banks.get(index).ok_or("SoundFont is unavailable")?;
                f.bank_presets = ml_pure_player::catalog::bank_presets(path).map_err(|e|e.to_string())?;
                f.picker = Some(Picker::Bank);
                f.picker_page = 0;
                return Ok(());
            }
            Hit::BrowseBank => {
                if let Some(presets)=ml_pure_player::catalog::choose_bank()? {
                    if let Some(p) = presets.first() { ml_pure_player::catalog::remember_bank(std::path::Path::new(&p.path)).map_err(|e|e.to_string())?; }
                    f.bank_presets=presets; f.picker=Some(Picker::Bank); f.picker_page=0;
                }
                return Ok(());
            }
            Hit::HearTransition(entry) => {
                if f.worker.is_some(){return Err("Reading guide audio…".into());}
                if f.origin != app.state.project.arrangement().map_or(0, |a| a.number) {
                    return Err("Arrangement changed. Reopen ML Arranger.".into());
                }
                let draft=generation(app,f)?;
                let span=drums::listen_range(&f.cfg,f.section,f.bar,entry);
                f.preview_from=Some(play_range(app,f,&draft,None,Some(span),false)?);
                f.preview_tick=None;
                f.draft=Some(draft);
                f.index_draft();
                f.needs_score=false;
                f.message=if entry {"Previewing the lead-in"}else{"Previewing the ending"}.into();
                return Ok(());
            }
            Hit::PreviewBar => Hit::Preview,
            Hit::Move if f.section > 0 => Hit::MoveTo(f.section - 1),
            Hit::Move => return Ok(()),
            Hit::MoveTo(to) if to == f.section || to >= f.cfg.sections.len() => return Ok(()),
            Hit::FitSong => {
                f.chord_editor.zoom = None;
                f.fit_song = f.independent || !f.fit_song;
                if f.fit_song { f.view_bar = 0; } else { f.reveal_bar(); }
                return Ok(());
            }
            Hit::ZoomSong(delta) => {
                f.chord_editor.zoom = None;
                let (_, fit, total) = f.song_bounds(&app.state);
                let old = if f.fit_song { fit } else { f.zoom_bars };
                f.zoom_bars = if delta > 0 {
                    old.div_ceil(2)
                } else {
                    old.saturating_mul(2)
                }
                .clamp(1, total);
                f.fit_song = !f.independent && f.zoom_bars >= total;
                if delta > 0 { f.reveal_bar(); }
                f.view_bar = f.view_start(&app.state);
                return Ok(());
            }
            Hit::ScrollSong(_) | Hit::ScrollTo(_) => {
                let (_, fit, total) = f.song_bounds(&app.state);
                if let Some((a,b))=f.chord_editor.zoom {
                    let width=b-a;
                    let end=f.cfg.grid.advance(0,total,f.bar);
                    let start=match hit {
                        Hit::ScrollSong(d)=>a.saturating_add_signed(i32::from(d)*(width/4).clamp(1,i32::MAX as u32/128) as i32),
                        Hit::ScrollTo(n)=>f.cfg.grid.advance(0,n,f.bar),
                        _=>unreachable!(),
                    }.min(end.saturating_sub(width));
                    f.chord_editor.zoom=Some((start,start+width));
                    f.view_bar=f.cfg.grid.number(start,f.bar).saturating_sub(1);
                    f.zoom_bars=(f.cfg.grid.number(start+width-1,f.bar)-f.view_bar).max(1);
                    return Ok(());
                }
                if f.fit_song {
                    f.zoom_bars = if f.independent { fit } else { f.zoom_bars.min((total / 2).max(1)) };
                }
                f.fit_song = false;
                let start = match hit {
                    Hit::ScrollTo(n) => n,
                    Hit::ScrollSong(d) => f.view_bar.saturating_add_signed(i32::from(d)),
                    _ => unreachable!(),
                };
                f.view_bar = start.min(total.saturating_sub(f.zoom_bars));
                return Ok(());
            }
            Hit::SectionMenu(i) if i < f.cfg.sections.len() => {
                if i != f.section { f.workbench = Default::default(); f.styles.reset_context(); }
                f.last_section_click = None;
                if f.section != i { f.bar_index = 0; }
                if f.clip_selection() & (1 << i) == 0 { f.selected = None; }
                f.section = i;
                f.menu_position = Some(app.mouse);
                f.picker = Some(Picker::SongEdit);
                f.picker_page = 0;
                return Ok(());
            }
            Hit::AskPhrase(p, i) => {
                let fill = matches!(
                    p,
                    Picker::FillGroove
                        | Picker::LibraryClips(true, _)
                        | Picker::LibrarySearch(true)
                        | Picker::Presets(true, _)
                );
                f.phrase = Some((p, i));
                f.picker = Some(Picker::Scope(fill));
                f.picker_page = 0;
                return Ok(());
            }
            Hit::PieceMenu(key) => {
                f.focus_pitch[0] = Some(key);
                f.picker = Some(Picker::Piece);
                f.picker_page = 0;
                return Ok(());
            }
            Hit::Select(Picker::Piece, 6) => {
                if let Some(row) = app
                    .state
                    .project
                    .channels
                    .iter()
                    .position(|c| Some(c.index) == f.cfg.external[0])
                {
                    app.open_channel_window(row);
                }
                return Ok(());
            }
            Hit::Select(Picker::Piece, 4) => {
                wave = ml_pure_player::drummer::pick_wave()?;
                if wave.is_none() {
                    return Ok(());
                }
                hit
            }
            Hit::ClearFilters => {
                f.filters = [0; 3];
                f.picker = Some(Picker::Groove);
                f.picker_page = 0;
                return Ok(());
            }
            Hit::Select(p @ (Picker::Feel | Picker::Meter | Picker::Part), i) => {
                f.filters[match p {
                    Picker::Feel => 0,
                    Picker::Meter => 1,
                    _ => 2,
                }] = i;
                f.picker = Some(Picker::Groove);
                f.picker_page = 0;
                return Ok(());
            }
            Hit::Rename => {
                f.workspace = true;
                f.rename = Some(crate::dialog::Field::selected(&f.cfg.sections[f.section].name));
                return Ok(());
            }
            Hit::FinishRename(save) => {
                let Some(field) = f.rename.take() else {
                    return Ok(());
                };
                let name = field.text.trim();
                if !save || name.is_empty() {
                    return Ok(());
                }
                rename = Some(name.to_owned());
                hit
            }
            Hit::LoopSection => {
                f.loop_section = !f.loop_section;
                if f.preview_from.is_some() && f.styles.auditioning {
                    styles::handle(app, f, styles::Hit::Preview);
                } else if f.preview_from.is_some() {
                    let p = generation(app, f)?;
                    let start = f.cfg.ranges(f.bar)[f.section].0;
                    f.preview_from = Some(play_from(app, f, &p, Some(start))?);
                    f.preview_tick = None;
                }
                return Ok(());
            }

            Hit::Select(Picker::Style, i) if i < GENRES.len() => Hit::Genre(i),
            Hit::Select(Picker::Brush, i) => {
                f.brush[f.edit_role] = i.min(3);
                return Ok(());
            }
            Hit::Locate(section, bar) if section < f.cfg.sections.len() => {
                f.notes.reveal_selected_bar();

                if section != f.section || bar != f.bar_index {
                    f.workbench = Default::default();
                    f.styles.reset_context();
                }
                f.selected = None; f.paste_tick = None;
                f.section = section;
                let (a, b) = f.cfg.ranges(f.bar)[section];
                f.bar_index = bar.min(f.cfg.grid.lines(a, b, f.bar).len().saturating_sub(1) as u32);
                return Ok(());
            }
            h => h,
        };
        f.queued_take = None;
        if matches!(hit, Hit::Close | Hit::Stop) {
            f.styles.auditioning = false;
            f.preview_from = None;
            f.preview_tick = None;
            app.transport.stop_preview();
            drafts::save(app, f);
            close = hit == Hit::Close;
            return Ok(());
        }
        if f.origin != app.state.project.arrangement().map_or(0, |a| a.number) {
            return Err("Arrangement changed. Reopen ML Arranger.".into());
        }
        f.message.clear();
        if let Some(rx) = &f.worker {
            match rx.try_recv() {
                Ok(r) => accept_guide(&app.state,f, r),
                Err(mpsc::TryRecvError::Disconnected) => {
                    f.worker = None;
                    return Err("Guide analysis stopped".into());
                }
                Err(mpsc::TryRecvError::Empty)
                    if matches!(hit, Hit::Preview | Hit::Apply | Hit::Lock) =>
                {
                    return Err("Reading guide audio…".into());
                }
                _ => {}
            }
        }
        if matches!(
            hit,
            Hit::Preview | Hit::Apply | Hit::Solo(_) | Hit::MutePlayer(_) | Hit::GuideListen(..)
        ) && f.worker.is_none()
        {
            f.needs_score = false;
        }
        if let Hit::HitDrum(key) = hit {
            f.focus_pitch[0] = Some(key);
            return tap_kit(app, f, key);
        }
        if let Hit::Select(Picker::Monitor, i) = hit {
            f.monitor = i.min(2);
            f.solo = None;
            f.guide_listen = None;
            f.muted_players[f.edit_role] = false;
            if f.preview_from.is_some() && f.styles.auditioning {
                styles::handle(app, f, styles::Hit::Preview);
            } else if f.preview_from.is_some() {
                let draft = generation(app, f)?;
                let start = f.preview_tick.or(f.preview_from);
                f.preview_from = Some(play_from(app, f, &draft, start)?);
                f.preview_tick = None;
                f.draft = Some(draft);
                f.index_draft();
            }
            return Ok(());
        }
        if hit == Hit::QuickApply {
            f.quick_add = false;
            if let Some(e) = &f.analysis_error {
                return Err(e.clone());
            }
            let project = generation(app, f)?;
            let settings = f.settings_in(&project).ok_or("Missing player session")?;
            apply(app, project, f.session_role());
            f.cfg = settings;
            f.origin = app.state.project.arrangement().unwrap().number;
            f.updating = true;
            f.needs_score = false;
            f.draft = None;
            f.touched.clear();
            f.message = format!("{} added to Playlist", ROLES[f.edit_role]);
            return Ok(());
        }
        if matches!(
            hit,
            Hit::Preview | Hit::Apply | Hit::Solo(_) | Hit::MutePlayer(_) | Hit::GuideListen(..)
        ) {
            if let Some(e) = &f.analysis_error {
                return Err(e.clone());
            }
        }
        if hit == Hit::Previous {
            let Some((previous, project)) = f.previous.take() else {
                return Err("Preview a variation first.".into());
            };
            if let Some(current) = f.draft.replace(project) {
                f.previous = Some((std::mem::replace(&mut f.cfg, previous), current))
            } else {
                f.cfg = previous;
            }
            f.section = f.section.min(f.cfg.sections.len() - 1);
            f.index_draft();
            f.preview_from = Some(play_from(app, f, f.draft.as_ref().unwrap(), None)?);
            f.preview_tick = None;
            return Ok(());
        }
        if let Hit::MutePlayer(r) = hit {
            f.muted_players[r] = !f.muted_players[r];
        }
        if let Hit::GuideListen(track, solo) = hit {
            f.guide_listen = if f.guide_listen == Some((track, solo)) {
                None
            } else {
                Some((track, solo))
            };
            if solo {
                f.solo = None;
            }
        }
        if let Hit::Solo(r) = hit {
            if f.guide_listen.is_some_and(|(_, solo)| solo) {
                f.guide_listen = None;
            }
            f.solo = if f.solo == Some(r) { None } else { Some(r) };
        }
        if matches!(
            hit,
            Hit::Preview | Hit::Apply | Hit::Solo(_) | Hit::MutePlayer(_) | Hit::GuideListen(..)
        ) {
            if hit == Hit::Apply {
                if f.origin != app.state.project.arrangement().map_or(0, |a| a.number)
                    || f.origin_session.as_deref() != session_data(&app.state.project)
                    || f.cfg.ppq != app.state.project.ppq {
                    return Err("The Playlist arrangement changed. Reopen ML Arranger before applying.".into());
                }
                // The floating window can stay open while the Playlist changes. Generate from
                // the live project so applying a draft preserves other tracks, clips and notes.
                f.draft = Some(generation(app, f)?);
                f.index_draft();
            } else if f.draft.is_none() {
                f.draft = Some(generation(app, f)?);
                f.index_draft();
            }
            if hit == Hit::Apply {
                app.transport.stop_preview();
                let mut project = f.draft.take().unwrap();
                if let Some(mut saved) = f.settings_in(&project) {
                    saved.focus = (f.edit_role, f.section);
                    write_settings(project.arrangement_mut().unwrap(), saved, f.session_role(), Some(f.style_genre))?;
                }
                if f.independent { drafts::remove(&mut project, f.edit_role)?; }
                apply(app, project, f.session_role());
                if !f.independent {
                    close = true;
                } else {
                    f.cfg = f.settings_in(&app.state.project).ok_or("Missing player session")?;
                    f.origin_session = session_data(&app.state.project).map(str::to_owned);
                    f.updating = true;
                    f.styles.auditioning = false;
                    f.preview_from = None;
                    f.preview_tick = None;
                    f.previous = None;
                    f.draft_links.clear();
                    f.deleted.clear();
                    f.touched.clear();
                    f.notes.clear();
                    f.section_undo.clear();
                    f.section_redo.clear();
                    f.draft_dirty = false;
                    f.message = format!("{} saved {}", ROLES[f.edit_role], if f.cfg.output[f.edit_role] == Destination::Internal {"inside the Arranger"} else {"to the Playlist"});
                }
            } else {
                let selected = preview_bar.then(|| f.cfg.bar_cursor(f.section, f.bar_index, f.bar));
                f.preview_from = Some(play_from(app, f, f.draft.as_ref().unwrap(), selected)?);
                f.preview_tick = None;
                f.message = if f.guide.uncertain {
                    uncertain_message(f)
                } else {
                    "Preview · Apply keeps this take".to_owned()
                }
                .into()
            }
            return Ok(());
        }
        match hit {
            Hit::Home => {
                f.workbench.open = false;
                f.reveal_bar();
                f.workspace = true;
                f.performance_page = false;
                f.sections_page = false;
                f.packs_page = false;
                return Ok(());
            }
            Hit::FocusPitch(key) => {
                f.focus_pitch[f.edit_role] = Some(key);
                return Ok(());
            }
            Hit::PackLater | Hit::PackCore | Hit::PackInstall | Hit::PackAll => {
                if hit == Hit::PackAll {
                    f.checked = sound_setup::pending(false);
                } else {
                    if hit == Hit::PackCore { packs::queue(&sound_setup::pending(true)); }
                    if hit == Hit::PackInstall { packs::queue(&f.checked); f.checked.clear(); }
                    sound_setup::remember()?;
                    if hit != Hit::PackInstall {
                        f.workspace = true;
                        f.packs_page = false;
                    }
                    f.welcome = false;
                }
                return Ok(());
            }
            Hit::OriginalMidi => {
                let path = sound_setup::midi_archive()?;
                return crate::theme_library::show_in_folder(&path);
            }
            Hit::PackCheck(i) => {
                if let Some(pos) = f.checked.iter().position(|&idx| idx == i) { f.checked.remove(pos); }
                else if !packs::PACKS[i].installed() { f.checked.push(i); }
                return Ok(());
            }
            Hit::SoundsPage => {
                f.workbench.open = false;
                if f.welcome { sound_setup::remember()?; f.welcome = false; }
                f.workspace = false;
                f.packs_page = true;
                f.performance_page = false;
                return Ok(());
            }
            Hit::PackDownload(i) => {
                ml_pure_player::studio_packs::toggle(i);
                return Ok(());
            }
            Hit::BundledPreview => {
                let sounds = f.cfg.sound;
                for role in 0..PLAYERS {
                    if studio_selected(role, sounds[role]) {
                        f.cfg.sound[role] = 0;
                    }
                }
                let tmp = generation(app, f);
                f.cfg.sound = sounds;
                f.preview_from = Some(play_from(app, f, &tmp?, None)?);
                f.preview_tick = None;
                f.message = "Bundled preview · saved Studio instruments retained".into();
                return Ok(());
            }
            Hit::Performances => {
                f.workbench.open = false;
                f.sections_page = false;
                f.workspace = false;
                f.packs_page = false;
                f.performance_page = true;
                return Ok(());
            }
            Hit::Role(role) => {
                if f.independent {
                    drafts::save(app, f);
                    switch_player(app, f, role);
                    return Ok(());
                }
                f.edit_role = role.min(4);
                if f.monitor < 2 && f.preview_from.is_some() {
                    let p = generation(app, f)?;
                    let start = f.preview_tick.or(f.preview_from);
                    f.preview_from = Some(play_from(app, f, &p, start)?);
                    f.preview_tick = None;
                }
                return Ok(());
            }
            Hit::BarMove(delta) => {
                let (a, b) = f.cfg.ranges(f.bar)[f.section];
                let bars = f.cfg.grid.lines(a, b, f.bar).len().max(1) as u32;
                f.bar_index =
                    (f.bar_index as i64 + i64::from(delta)).rem_euclid(i64::from(bars)) as u32;
                return Ok(());
            }
            Hit::CueMode => {
                f.cue_mode = 3 - f.cue_mode;
                return Ok(());
            }
            Hit::Page(section) => {
                f.workbench.open = false;
                f.workspace = false;
                f.packs_page = false;
                f.performance_page = false;
                f.sections_page = section;
                return Ok(());
            }
            Hit::PickSection(i) => {
                if f.clip_selection() & (1u64.checked_shl(i as u32).unwrap_or(0)) == 0 { f.selected = None; }
                f.paste_tick = None;
                f.notes.reveal_selected_bar();
                if i != f.section { f.workbench = Default::default(); f.styles.reset_context(); }
                if i < f.cfg.sections.len() {
                    f.section = i;
                    f.bar_index = 0;
                    if f.loop_section && f.preview_from.is_some() {
                        let p = generation(app, f)?;
                        let start = f.cfg.ranges(f.bar)[i].0;
                        f.preview_from = Some(play_from(app, f, &p, Some(start))?);
                        f.preview_tick = None;
                    }
                }
                return Ok(());
            }
            Hit::Section => {
                f.section = (f.section + 1) % f.cfg.sections.len();
                f.bar_index = 0;
                return Ok(());
            }
            Hit::Bar => {
                let (from, end) = f.cfg.ranges(f.bar)[f.section];
                f.bar_index =
                    (f.bar_index + 1) % (f.cfg.grid.lines(from, end, f.bar).len() as u32).max(1);
                return Ok(());
            }
            _ => {}
        }
        f.quick_add = false;
        f.notes.clear();
        f.needs_score = true;
        let (active, elapsed) = app.transport.preview_status();
        let playing = active && f.preview_from.is_some() && !matches!(hit, Hit::Strength(_));
        let resume_at = f.preview_tick.or(f.preview_from);
        let wait = if matches!(hit, Hit::Choose(_)) && active {
            f.preview_from.and_then(|from| {
                let map = app.state.project.tempo_map(app.state.tempo);
                let now = map.seconds(f64::from(from)) + elapsed;
                let last = f.cfg.start + f.cfg.duration(f.bar);
                let next = f
                    .cfg
                    .grid
                    .lines(from, last, f.bar)
                    .into_iter()
                    .chain(std::iter::once(last))
                    .find(|t| map.seconds(f64::from(*t)) > now + 0.01)?;
                Some(
                    std::time::Instant::now()
                        + std::time::Duration::from_secs_f64(map.seconds(f64::from(next)) - now),
                )
            })
        } else {
            None
        };
        if wait.is_none() {
            app.transport.stop_preview();
            f.preview_from = None;
        }
        if let Some(project) = f.draft.take() {
            f.previous = Some((f.cfg.clone(), project));
        }
        if hit == Hit::Keep {
            let role = f.edit_role;
            let sec = f.section;
            let on = !f.cfg.sections[sec].direction.keep[role];
            let held = if on {
                let project = generation(app, f)?;
                let cfg = f.settings_in(&project).ok_or("No arrangement")?;
                cfg.links
                    .iter()
                    .find(|l| l.role == role && l.section == sec)
                    .and_then(|l| project.pattern(l.number))
                    .cloned()
            } else {
                None
            };
            if on && held.is_none() {
                return Err("Enable the player before keeping its take.".into());
            }
            f.cfg.sections[sec].held[role] = held;
            f.cfg.sections[sec].direction.keep[role] = on;
            f.cfg.sections[sec].direction.follow_harmony = false;
            if !on {
                f.cfg.sections[sec].midi_phrase = None;
                f.cfg.sections[sec].drum_source = None;
            }
            return Ok(());
        }
        if let Hit::Variation(role) = hit {
            let sec = f.section;
            if f.cfg.sections[sec].direction.keep[role] {
                return Err("Unlock this take before varying it.".into());
            }
            let baseline = generation(app, f)?;
            let settings = f.settings_in(&baseline).ok_or("No arrangement")?;
            for other in 0..PLAYERS {
                f.cfg.sections[sec].held[other] = if other == role {
                    None
                } else {
                    settings
                        .links
                        .iter()
                        .find(|l| l.section == sec && l.role == other)
                        .and_then(|l| baseline.pattern(l.number))
                        .cloned()
                };
            }
        } else if let Hit::ApplyPhrase(scope) = hit {
            for (index, section) in f.cfg.sections.iter_mut().enumerate() {
                if scope == 0 && index != f.section {
                    continue;
                }
                for role in 0..PLAYERS {
                    let target = if scope == 2 {
                        section.mask & f.cfg.mask & (1 << role) != 0
                    } else {
                        role == f.edit_role
                    };
                    if target
                        && !section.direction.keep[role]
                        && !f.cfg.detached.contains(&(index, role))
                    {
                        section.held[role] = None;
                    }
                }
            }
        } else {
            for section in &mut f.cfg.sections {
                for role in 0..PLAYERS {
                    if !section.direction.keep[role] {
                        section.held[role] = None;
                    }
                }
            }
        }
        if matches!(hit, Hit::Select(Picker::Mixer, _)) && f.player_route(&app.state.project)
            .is_some_and(|route| crate::mixer::locked(&app.state,route)) {
            return Err(crate::mixer::LOCK_MESSAGE.into());
        }
        let c = &mut f.cfg;
        let sec = f.section;
        let changes_sections = match hit {
            Hit::AddSection | Hit::Duplicate | Hit::PasteSection | Hit::SplitSection => c.sections.len() < 64 || c.no_parts,
            Hit::SetBars(_) | Hit::SectionBars(_) | Hit::RemoveSection | Hit::MoveTo(_) => true,
            _ => false,
        };
        let locked = if changes_sections && !c.locked.is_empty() {
            c.locate_locked_chords(f.bar)
        } else {
            Vec::new()
        };
        if c.fits_guide() && changes_sections {
            let lengths = c.bar_counts(f.bar);
            for (section, count) in c.sections.iter_mut().zip(lengths) {
                section.bars = count;
            }
            c.manual_bars = true;
        }
        if matches!(
            hit,
            Hit::SectionBars(_)
                | Hit::SetBars(_)
                | Hit::MoveTo(_)
                | Hit::RemoveSection
                | Hit::AddSection
                | Hit::Duplicate
                | Hit::PasteSection
                | Hit::SplitSection
                | Hit::FinishRename(true)
                | Hit::SectionName
        ) {
            c.custom_form = true;
        }
        if f.edit_role == 0 && matches!(hit, Hit::SectionType(_) | Hit::FinishRename(true) | Hit::SectionName) {
            for j in sec.saturating_sub(1)..=(sec+1).min(c.sections.len()-1) {
                if !c.sections[j].direction.keep[0] {
                    c.sections[j].direction.drums.get_or_insert_default();
                }
            }
        }
        if f.edit_role==0 && f.player_tab==PlayerTab::Drums
            && matches!(hit,Hit::Select(Picker::Fills | Picker::Activity(_) | Picker::Ghosts,_)) {
            c.sections[sec].direction.drums.get_or_insert_default();
        }
        if f.edit_role==0 && matches!(hit, Hit::Choose(_) | Hit::Groove | Hit::Genre(_) | Hit::Select(Picker::Groove | Picker::LibraryClips(false,_) | Picker::LibrarySearch(false),_))
            && let Some(style)=&mut c.sections[sec].direction.drums {
            style.steady_bar=None;
        }
        match hit {
            Hit::DrumPreset(steady) => drums::preset(&mut c.sections[sec], steady),
            Hit::Select(Picker::Drum(control), i) => {
                control.set(c.sections[sec].direction.drums.get_or_insert_default(),i);
            }
            Hit::FinishRename(true) => {
                if let Some(name) = rename {
                    c.sections[sec].name = name;
                }
            }
            Hit::SetBars(bars) => c.set_section_bars(sec, bars.clamp(1, 128), f.bar),
            Hit::Select(Picker::Activity(limb), i) if limb < 3 => {
                c.sections[sec].direction.activity[limb] = i.min(2) as i8 - 1
            }
            Hit::ApplyPhrase(scope) => {
                let Some((choice, i)) = f.phrase.take() else {
                    return Ok(());
                };
                c.edition = c.edition.max(2);
                let role = f.edit_role;
                let fill = matches!(
                    choice,
                    Picker::Presets(true, _)
                        | Picker::LibraryClips(true, _)
                        | Picker::LibrarySearch(true)
                        | Picker::FillGroove
                );
                let mut changed = 0;
                for (n, section) in c.sections.iter_mut().enumerate() {
                    if scope == 0 && sec != n {
                        continue;
                    }
                    for r in 0..PLAYERS {
                        if (scope != 2 && role != r)
                            || (scope == 2 && section.mask & c.mask & (1 << r) == 0)
                            || c.detached.contains(&(n, r))
                            || section.direction.keep[r] && !(r == 0 && fill && drums::active(section))
                        {
                            continue;
                        }
                        let d = &mut section.direction;
                        if r==0 && let Some(style)=&mut d.drums {
                            if !fill { style.steady_bar=None; }
                            else if choice!=Picker::FillGroove {
                                if d.fills==1 { d.fills=0; }
                                if style.end==drums::Transition::Straight { style.end=drums::Transition::Auto; }
                            }
                        }
                        match choice {
                            Picker::Presets(true, g) => {
                                d.fill_id = None;
                                d.fill_groove = Some(i as u8);
                                d.fill_genre = Some(g as u8);
                            }
                            Picker::Presets(false, g) => {
                                if r == 0 {
                                    d.rhythm_id = None;
                                }
                                d.groove_genres[r] = Some(g as u8);
                                d.player_grooves[r] = Some(
                                    (match (role, r, i) {
                                        (0, 1.., 12..=13) => i - 8,
                                        (1.., 0, 4..=5) => i + 8,
                                        (_, 0, _) => i,
                                        _ => i % 6,
                                    }) as u8,
                                );
                            }
                            Picker::LibraryClips(is_fill, _) | Picker::LibrarySearch(is_fill) => {
                                let clip = &performance::rhythm_library()[i];
                                if is_fill {
                                    d.fill_groove = None;
                                    d.fill_id = Some(clip.id.clone());
                                } else if r == 0 {
                                    d.rhythm_id = Some(clip.id.clone());
                                } else {
                                    // Drum MIDI stays on the drummer. Pitched players use a compatible
                                    // accompaniment phrase and continue following the song’s chords.
                                    let genre = match clip.family.as_str() {
                                        "folk" | "folk-6-8" | "country" => 0,
                                        "pop" | "gospel" => 1,
                                        "rock" | "punk" | "metal" | "blues" | "blues-shuffle" => 2,
                                        "funk" | "soul" | "afrobeat" | "disco" | "highlife" => 3,
                                        "hip-hop" | "hiphop" | "trap" => 4,
                                        "house" | "dance" => 5,
                                        "techno" => 6,
                                        "drum-and-bass" => 7,
                                        _ => c.genre,
                                    };
                                    let part = match clip.song_part() {
                                        "Verse" => 0,
                                        "Intro / breakdown" => 1,
                                        _ => 2,
                                    };
                                    d.groove_genres[r] = Some(genre as u8);
                                    d.player_grooves[r] = Some(part);
                                }
                            }
                            Picker::FillGroove => {
                                d.fill_id = None;
                                d.fill_groove = None;
                                d.fill_genre = None;
                            }
                            _ => continue,
                        }
                        changed += 1;
                    }
                }
                f.message = if changed == 0 {
                    "Kept or unlinked parts were preserved.".into()
                } else if scope == 0 {
                    format!(
                        "{} · {} · {}",
                        c.sections[sec].name,
                        ROLES[role],
                        if fill {
                            performance::FILLS[c.sections[sec].direction.fills.min(4) as usize]
                        } else {
                            "Groove changed"
                        }
                    )
                } else {
                    format!("Updated {changed} player parts across the song")
                };
            }
            Hit::Select(Picker::LibraryClips(fill, _) | Picker::LibrarySearch(fill), i) => {
                if let Some(r) = performance::rhythm_library().get(i).filter(|r| r.is_fill == fill) {
                    let d = &mut c.sections[sec].direction;
                    if fill { d.fill_id = Some(r.id.clone()); d.fill_groove = None; }
                    else { d.rhythm_id = Some(r.id.clone()); }
                }
            }
            Hit::Select(Picker::FillGroove, i) => {
                c.sections[sec].direction.fill_id = None;
                c.sections[sec].direction.fill_groove = (i < 12).then_some(i as u8)
            }
            Hit::Select(Picker::Piece, i) => {
                let key = f.focus_pitch[0].unwrap_or(38) as u8;
                if i == 8 && !(5..9).contains(&c.sound[0]) {
                    f.piece_undo = Some((c.sound[0], c.pieces.clone(), c.bank_patch[0].clone(), c.external[0]));
                    c.bank_patch[0] = None;
                    c.external[0] = None;
                    c.sound[0] = 5 + if c.sound[0] < 4 { c.sound[0] } else { 0 };
                    f.picker = Some(Picker::Piece);
                } else if i == 7 {
                    let Some((sound, pieces, patch, external)) = f.piece_undo.take() else {
                        return Err("Choose a replacement first.".into());
                    };
                    c.sound[0] = sound;
                    c.pieces = pieces;
                    c.bank_patch[0] = patch;
                    c.external[0] = external;
                } else {
                    if !(5..9).contains(&c.sound[0]) {
                        return Err(
                            "Select a playable kit under Instrument to change individual pieces."
                                .into(),
                        );
                    }
                    f.piece_undo = Some((c.sound[0], c.pieces.clone(), c.bank_patch[0].clone(), c.external[0]));
                    match i {
                        0..=3 => {
                            c.pieces
                                .insert(key, ml_pure_player::drummer::Piece::Factory(i as u8));
                        }
                        4 => {
                            if let Some(sample) = wave {
                                c.pieces.insert(key, sample);
                            }
                        }
                        5 => {
                            c.pieces.remove(&key);
                        }
                        _ => {}
                    }
                }
            }
            Hit::Select(Picker::Output, i) => {
                c.output[f.edit_role] = [
                    Destination::Both,
                    Destination::Internal,
                    Destination::Playlist,
                ][i.min(2)]
            }
            Hit::Select(Picker::Bank, i) => {
                c.bank_patch[f.edit_role]=Some(f.bank_presets.get(i).ok_or("Choose a SoundFont preset")?.clone());
                c.external[f.edit_role]=None;
                c.sound[f.edit_role]=0;
            }
            Hit::Select(Picker::Instrument, i) => {
                if i < SOUNDS[f.edit_role].len() {
                    if ml_pure_player::catalog::source(f.edit_role,i).0.is_empty() && !ml_pure_player::gm_installed() {
                        return Err("Install the General MIDI library from ML Pure Player to use this sound.".into());
                    }
                    if let Some(pack) = music::pack_for(f.edit_role, i)
                        && !packs::PACKS[pack].installed()
                    {
                        f.workspace = false;
                        f.packs_page = true;
                        let index = packs::archive_index(pack);
                        f.checked = vec![index];
                        f.pack_page = sound_setup::archives().iter().position(|&v| v == index).unwrap_or(0);
                        f.message = format!("Install {} to use this instrument.", packs::PACKS[pack].name);
                        return Ok(());
                    }
                    c.external[f.edit_role] = None;
                    c.sound[f.edit_role] = i;
                    c.bank_patch[f.edit_role]=None;
                } else {
                    let id = u16::try_from(i - SOUNDS[f.edit_role].len())
                        .map_err(|_| "Invalid instrument")?;
                    if app.state.project.channel(id).is_none() {
                        return Err("Channel Rack instrument is missing".into());
                    }
                    c.external[f.edit_role] = Some(id);
                    c.bank_patch[f.edit_role]=None;
                }
            }
            Hit::Select(Picker::Groove, i) => {
                if f.edit_role == 0 { c.sections[sec].direction.rhythm_id = None; }
                c.sections[sec].direction.player_grooves[f.edit_role] =
                    Some(i.min(if f.edit_role == 0 { 11 } else { 3 }) as u8)
            }
            Hit::Select(Picker::Fills, i) => {
                let d=&mut c.sections[sec].direction;
                d.fills=i.min(4) as u8;
                if let Some(style)=&mut d.drums {
                    if i==1 && style.end==drums::Transition::Fill || i!=1 && style.end==drums::Transition::Straight {
                        style.end=drums::Transition::Auto;
                    }
                }
            }
            Hit::Select(Picker::Ghosts, i) => c.sections[sec].direction.ghosts = i.min(3) as u8,
            Hit::Select(Picker::Technique, i) => {
                c.sections[sec].direction.techniques[f.edit_role] = i.min(3) as u8
            }
            Hit::Select(Picker::Density, i) => {
                c.sections[sec].direction.density[f.edit_role] = i.min(2) as i8 - 1
            }
            Hit::SongForm | Hit::Select(Picker::Form, _) if !f.updating && c.mode == 2 => {
                c.song_form = if let Hit::Select(_, i) = hit {
                    i.min(5) as u8
                } else {
                    (c.song_form + 1) % 6
                };
                c.sections();
                f.section = 0;
                f.bar_index = 0;
            }
            Hit::Select(Picker::Mixer, dest) => {
                let track = u16::try_from(dest).map_err(|_| "Invalid Mixer track")?;
                if crate::mixer::track(&app.state,track).is_none() || crate::mixer::locked(&app.state,track) {
                    return Err("Choose an available Mixer track".into());
                }
                c.player_route[f.edit_role] = Some(track);
                f.tap_voice = None;
            }
            Hit::Strength(value) => {
                if c.edition < 3 {
                    c.player_guides = std::array::from_fn(|role| c.player_guide(role));
                    c.edition = 3;
                }
                c.sections[sec].direction.strength[f.edit_role] = value.min(100);
            }
            Hit::PlayerGuide => {
                c.player_guides[f.edit_role] = next_source(&app.state, c.player_guide(f.edit_role));
                refresh_sources(&app.state, f);
            }
            Hit::Groove => {
                if f.edit_role == 0 { c.sections[sec].direction.rhythm_id = None; }
                let d = &mut c.sections[sec].direction;
                d.player_grooves[f.edit_role] =
                    Some((d.groove(f.edit_role) + 1) % if f.edit_role == 0 { 12 } else { 4 });
            }
            Hit::Fills => {
                let d = &mut c.sections[sec].direction;
                d.fills = (d.fills.min(4) + 1) % 5;
            }
            Hit::Ghosts => {
                let d = &mut c.sections[sec].direction;
                d.ghosts = (d.ghosts + 1) % 4;
            }
            Hit::MoveNote(b, s, k, b2, s2, k2) => {
                for (bar, step, key, on, notes) in
                    [(b, s, k, false, vec![]), (b2, s2, k2, true, moved)]
                {
                    let edit = performance::CellEdit {
                        role: f.edit_role,
                        bar,
                        step,
                        key,
                        on,
                        velocity: None,
                        moved: notes,
                    };
                    let same = |e: &performance::CellEdit| {
                        e.role == f.edit_role && e.bar == bar && e.step == step && e.key == key
                    };
                    let edits = &mut c.sections[sec].direction.edits;
                    edits.retain(|e| !same(e));
                    edits.push(edit.clone());
                    f.touched.retain(|(i, e)| *i != sec || !same(e));
                    f.touched.push((sec, edit));
                }
            }
            Hit::GridCell(bar, step, key, on) => {
                if !f.independent && c.sections[sec].direction.keep[f.edit_role] {
                    return Err("Unlock the take to edit its notes.".into());
                }
                c.edition = c.edition.max(2);
                let d = &mut c.sections[sec].direction;
                d.edits.retain(|e| {
                    !(e.role == f.edit_role && e.bar == bar && e.step == step && e.key == key)
                });
                let edit = performance::CellEdit {
                    role: f.edit_role,
                    bar,
                    step,
                    key,
                    on: on || f.brush[f.edit_role] != 0,
                    moved: vec![],
                    velocity: [None, Some(48), Some(86), Some(116)][f.brush[f.edit_role]],
                };
                d.edits.push(edit.clone());
                f.touched.retain(|(i, e)| {
                    !(*i == sec
                        && e.role == edit.role
                        && e.bar == bar
                        && e.step == step
                        && e.key == key)
                });
                f.touched.push((sec, edit));
            }
            Hit::Choose(n) => {
                c.sections[sec].direction.groove_genres[f.edit_role] = None;
                if f.edit_role == 0 {
                    c.sections[sec].direction.rhythm_id = None;
                }
                c.edition = c.edition.max(2);
                if c.edition >= 3 {
                    c.sections[sec].direction.player_grooves[f.edit_role] =
                        Some(n.min(if f.edit_role == 0 { 11 } else { 3 }) as u8);
                } else {
                    c.sections[sec].direction.performance = n.min(3) as u8;
                }
            }
            Hit::Technique => {
                c.edition = c.edition.max(2);
                let v = &mut c.sections[sec].direction.techniques[f.edit_role];
                *v = (*v + 1) % 4;
            }
            Hit::Density | Hit::Dynamics => {
                c.edition = c.edition.max(2);
                let dir = &mut c.sections[sec].direction;
                let v = if hit == Hit::Density {
                    &mut dir.density[f.edit_role]
                } else {
                    &mut dir.dynamics[f.edit_role]
                };
                *v = if *v >= 1 { -1 } else { *v + 1 };
            }
            Hit::CueStep(step) => {
                c.edition = c.edition.max(2);
                let cues = &mut c.sections[sec].direction.cues;
                let same = cues.contains(&(f.bar_index, step, f.cue_mode));
                cues.retain(|(b, t, _)| (*b, *t) != (f.bar_index, step));
                if !same {
                    cues.push((f.bar_index, step, f.cue_mode));
                }
            }
            Hit::Mode(n) => {
                if f.independent && n == 1 {
                    return Err("Choose a guide or import a MIDI phrase for this player.".into());
                }
                if f.updating && n != c.mode {
                    return Err("Start another arrangement from a Playlist track.".into());
                }
                if n != c.mode {
                    c.mode = n;
                    if n == 0
                        && let Some((a, b)) = selection(&app.state, c.source)
                    {
                        c.start = a;
                        c.length = b - a;
                    }
                    if n == 1 {
                        c.start = 0;
                        c.mask &= !1;
                        if c.pattern
                            .and_then(|id| app.state.project.pattern(id))
                            .is_none_or(|p| p.notes.is_empty())
                        {
                            if let Some(src) = f.sequences.first() {
                                c.pattern = None;
                                c.sequence = Some(src.id);
                            } else {
                                c.pattern = app
                                    .state
                                    .project
                                    .patterns
                                    .iter()
                                    .find(|p| !p.notes.is_empty())
                                    .map(|p| p.number);
                            }
                        }
                    }
                    c.sections();
                    f.section = 0;
                    f.bar_index = 0;
                    refresh_sources(&app.state, f);
                }
            }
            Hit::Genre(g) => {
                c.genre = g;
                if c.edition >= 5 {
                    for section in &mut c.sections {
                        section.direction.groove_genres = Default::default();
                        section.direction.fill_genre = None;
                        section.direction.rhythm_id = Some(performance::starter(g, &section.name));
                        section.direction.fill_id = None;
                    }
                }
                if !f.updating && c.mode == 2 {
                    c.song_form = if g >= 5 { 2 } else { 0 };
                }
                c.progression = [0, 0, 0, 3, 2, 1, 2, 2][g];
                c.sound = if g >= 5 {
                    [8, 4, 5, 0, 0]
                } else if g == 4 {
                    [8, 3, 2, 0, 0]
                } else if g == 3 {
                    [6, 0, 2, 0, 0]
                } else {
                    [5, 0, 0, 0, 0]
                };
                if !f.updating && !c.custom_form && c.mode != 0 {
                    c.sections();
                    f.section = 0;
                }
            }
            Hit::Player(r) => {
                if f.independent {
                    return Ok(());
                }
                c.mask ^= 1 << r;
                if c.mask & (1 << r) != 0 && c.sections.iter().all(|s| s.mask & (1 << r) == 0) {
                    for section in &mut c.sections {
                        section.mask |= 1 << r;
                    }
                }
            }
            Hit::Sound(r) => {
                c.external[r] = None;
                c.sound[r] = (c.sound[r] + 1) % SOUNDS[r].len();
                if music::pack_for(r, c.sound[r]).is_some_and(|i| !packs::PACKS[i].installed() || !sound_setup::visible(i))
                {
                    c.sound[r] = 0;
                }
            }

            Hit::Follow => c.follow = (c.follow.min(2) + 1) % 3,
            Hit::SectionType(i) if i < SECTION_TYPES.len() => {
                c.sections[sec].name = SECTION_TYPES[i].into();
                c.custom_form = true;
            }
            Hit::SectionName => {
                let names = [
                    "Intro",
                    "Verse",
                    "Pre-chorus",
                    "Chorus",
                    "Bridge",
                    "Outro",
                    "Build",
                    "Drop",
                    "Breakdown",
                ];
                let i = names
                    .iter()
                    .position(|s| *s == c.sections[sec].name)
                    .unwrap_or(0);
                c.sections[sec].name = names[(i + 1) % names.len()].into();
            }
            Hit::SectionBars(delta) => {
                let bars = c.sections[sec].bars.saturating_add_signed(i32::from(delta)).clamp(1, 128);
                c.set_section_bars(sec, bars, f.bar);
            }
            Hit::SectionRole(r) => c.sections[sec].mask ^= 1 << r,
            Hit::AddSection if c.no_parts => {
                if f.independent && let Some(at) = f.paste_tick.take() {
                    c.start = at;
                    f.selected = None;
                }
                f.bar_index = 0;
                c.no_parts = false;
                c.sections[0].mask = 31;
                c.sections[0].name = if f.independent { "Verse" } else { "New section" }.into();
                c.sections[0].bars = 4;
                c.sections[0].direction.drums = Some(Default::default());
                c.sections[0].direction.rhythm_id =
                    (c.edition >= 5).then(|| performance::starter(c.genre, "Verse"));
            }
            Hit::PasteSection if c.no_parts => {
                c.sections[0] = f.copied_section.as_ref().unwrap().1.clone();
                c.no_parts = false;
                c.manual_bars = true;
                f.section = 0;
                f.bar_index = 0;
            }
            Hit::Duplicate | Hit::PasteSection | Hit::SplitSection | Hit::AddSection if c.sections.len() < 64 => {
                for (i, _) in &mut f.touched {
                    if *i > sec {
                        *i += 1;
                    }
                }
                for (i, _) in &mut c.detached {
                    if *i > sec {
                        *i += 1
                    }
                }
                let mut copy = c.sections[sec].clone();
                if hit==Hit::AddSection {copy.clip_group=None;copy.clip_muted=false;}
                if let Some((section,at,length)) = split {
                    let role = f.edit_role;
                    let mut left = section.clone();
                    copy = section;
                    left.bars = f.bar_index.max(1);
                    copy.bars = copy.bars.saturating_sub(left.bars).max(1);
                    left.playlist_timing = Some((left.playlist_timing.map_or(0,|t| t.0),at));
                    copy.playlist_timing = Some((0,length-at));
                    for (piece,start,end) in [(&mut left,0,at),(&mut copy,at,length)] {
                        piece.drum_source = None;
                        piece.direction.edits.clear();
                        piece.direction.keep[role] = piece.held[role].is_some();
                        if let Some(pattern) = &mut piece.held[role] { player_edit::slice(pattern,start,end); }
                        if role == 0 && drums::active(&c.sections[sec]) { drums::retain_source(piece); }
                    }
                    c.sections[sec] = left;
                    f.bar_index = 0;
                } else if hit == Hit::PasteSection {
                    copy = f.copied_section.as_ref().unwrap().1.clone();
                } else if hit == Hit::AddSection {
                    f.bar_index = 0;
                    copy.playlist_timing = None;
                    copy.repeat_cycle = None;
                    copy.drum_source = None;
                    copy.name = "New section".into();
                    copy.held = Default::default();
                    copy.midi_phrase = None;
                    copy.direction = performance::Direction {drums: Some(Default::default()), ..Default::default()};
                    copy.bars = 4;
                    copy.seeds = [0; PLAYERS];
                    if f.independent && f.style_genre < GENRES.len() {
                        copy.direction.groove_genres[f.edit_role] = Some(f.style_genre as u8);
                        if f.edit_role == 0 {
                            copy.direction.rhythm_id = Some(performance::starter(f.style_genre, "Verse"));
                        }
                    }
                } else if (copy.midi_phrase.is_some() || copy.direction.keep[f.edit_role]) && copy.held[f.edit_role].is_none() {
                    copy.held[f.edit_role] = c.links.iter()
                        .find(|link| link.section == sec && link.role == f.edit_role)
                        .and_then(|link| app.state.project.pattern(link.number))
                        .cloned();
                }
                if let Some((gap,_)) = &mut copy.playlist_timing { *gap = 0; }
                c.sections.insert(sec + 1, copy);
                for l in &mut c.links {
                    if l.section > sec {
                        l.section += 1
                    }
                }
                f.section += 1
            }
            Hit::RemoveSection if c.sections.len() == 1 => {
                f.deleted.append(&mut c.links);
                c.detached.clear();
                f.touched.clear();
                c.locked.clear();
                c.clear_parts();
                f.section = 0;
                f.bar_index = 0;
                f.view_bar = 0;
                f.workspace = true;
                f.loop_section = false;
            }
            Hit::RemoveSection if c.sections.len() > 1 => {
                if f.independent && c.sections.get(sec + 1).is_some_and(|s| s.playlist_timing.is_some()) {
                    let ranges = c.ranges(f.bar);
                    let previous_end = sec.checked_sub(1).map_or(c.start, |previous| ranges[previous].1);
                    let (start, end) = ranges[sec + 1];
                    c.sections[sec + 1].playlist_timing = Some((i64::from(start) - i64::from(previous_end), end - start));
                }
                c.sections.remove(sec);
                c.links.retain_mut(|l| {
                    if l.section == sec {
                        f.deleted.push(l.clone());
                        false
                    } else {
                        if l.section > sec {
                            l.section -= 1;
                        }
                        true
                    }
                });
                c.detached.retain_mut(|(i, _)| {
                    if *i == sec {
                        return false;
                    }
                    if *i > sec {
                        *i -= 1;
                    }
                    true
                });
                f.touched.retain_mut(|(i, _)| {
                    if *i == sec {
                        return false;
                    }
                    if *i > sec {
                        *i -= 1;
                    }
                    true
                });
                f.section = sec.min(c.sections.len() - 1);
                f.bar_index = 0;
            }
            Hit::MoveTo(to) => {
                let moved = c.sections.remove(sec);
                c.sections.insert(to, moved);
                for l in &mut c.links {
                    l.section = section_after_move(l.section, sec, to);
                }
                for (i, _) in &mut c.detached {
                    *i = section_after_move(*i, sec, to);
                }
                for (i, _) in &mut f.touched {
                    *i = section_after_move(*i, sec, to);
                }
                f.section = to;
                f.bar_index = 0;
            }
            Hit::Variation(r) => {
                c.sections[sec].seeds[r] = c.sections[sec].seeds[r].wrapping_add(1)
            }
            Hit::Source | Hit::Rhythm => {
                if hit == Hit::Source {
                    c.chart_only = false;
                    c.scale = None;
                    c.clip_guides.clear();
                    c.source = next_source(&app.state, c.source);
                    if let Some((a, b)) = selection(&app.state, c.source) {
                        c.start = a;
                        c.length = b - a;
                    }
                } else {
                    let old = c.rhythm;
                    c.rhythm = next_source(&app.state, c.rhythm);
                    for guide in &mut c.player_guides {
                        if *guide == old {
                            *guide = c.rhythm;
                        }
                    }
                }
                refresh_sources(&app.state, f);
            }
            Hit::Pattern => {
                let choices: Vec<_> = app
                    .state
                    .project
                    .patterns
                    .iter()
                    .filter(|p| {
                        !p.notes.is_empty() && !c.links.iter().any(|l| l.number == p.number)
                    })
                    .map(|p| (Some(p.number), None))
                    .chain(f.sequences.iter().map(|src| (None, Some(src.id))))
                    .collect();
                if choices.is_empty() {
                    return Err(
                        "Program a Channel Rack pattern or an ML Drums sequence first.".into(),
                    );
                }
                let next = choices
                    .iter()
                    .position(|v| *v == (c.pattern, c.sequence))
                    .map_or(0, |i| (i + 1) % choices.len());
                (c.pattern, c.sequence) = choices[next];
                refresh_sources(&app.state, f);
            }
            Hit::Exact => c.exact = !c.exact,
            Hit::Key | Hit::Progression => {
                if hit == Hit::Key { c.key = (c.key + 1) % 12; }
                else { c.progression = (c.progression + 1) % 4; }
                if f.cfg.scale.is_some() { timeline::sync_key(f); }
                if timeline::active(f) {
                    f.cfg.chart_only = true;
                    f.cfg.source = None;
                    f.cfg.clip_guides.clear();
                    refresh_sources(&app.state,f);
                }
            }
            Hit::Lock | Hit::ChordRoot | Hit::ChordQuality => {
                let bar = f.bar;
                let (_, end) = c.ranges(bar)[sec];
                let tick = c.bar_cursor(sec, f.bar_index, bar);
                let chart = app
                    .state
                    .project
                    .arrangement()
                    .map_or(&[][..], |a| &a.timeline.chords);
                let harmony = guide::harmony(c, &f.guide, chart, bar, end);
                let name = harmony
                    .iter()
                    .rev()
                    .find(|ch| ch.tick <= tick)
                    .map_or("C", |ch| ch.symbol.as_str());
                if hit == Hit::Lock && c.locked.iter().any(|(t, _)| *t == tick) {
                    c.locked.retain(|(t, _)| *t != tick);
                } else {
                    if hit != Hit::Lock
                        && chart
                            .iter()
                            .any(|ch| ch.tick == tick && !c.written.contains(ch))
                    {
                        return Err(
                            "Edit this user-entered chord in the Playlist Chord Chart.".into()
                        );
                    }
                    let symbol =
                        music::edit_chord(name, hit == Hit::ChordRoot, hit == Hit::ChordQuality);
                    c.locked.retain(|(t, _)| *t != tick);
                    c.locked.push((tick, symbol));
                }
            }
            Hit::Unlink(r) => {
                if !f.updating {
                    return Err("Apply a take before unlinking a part.".into());
                }
                c.detached.push((sec, r));
                c.links.retain(|l| l.section != sec || l.role != r);
                f.message = format!(
                    "{} in {} will keep its Piano Roll edits when you apply.",
                    ROLES[r], c.sections[sec].name
                );
            }
            _ => {}
        }
        if hit != Hit::SplitSection && changes_sections && !f.cfg.no_parts && !f.cfg.locked.is_empty() {
            f.cfg.restore_locked_chords(locked, f.bar, hit, sec);
        }
        if matches!(hit,Hit::AddSection | Hit::MoveTo(_) | Hit::Duplicate | Hit::SplitSection | Hit::PasteSection | Hit::RemoveSection | Hit::SetBars(_) | Hit::SectionBars(_)) { f.workbench = Default::default(); f.styles.reset_context(); }
        if changes_sections { f.selected = None; f.paste_tick = None; }
        if hit == Hit::PasteSection && changes_sections && let Some((_,_,chords)) = &f.copied_section {
            let (a,b) = f.cfg.ranges(f.bar)[f.section];
            let bars = f.cfg.grid.lines(a,b,f.bar);
            f.cfg.locked.extend(chords.iter().filter_map(|(bar,name)| bars.get(*bar).map(|tick| (*tick,name.clone()))));
            f.cfg.locked.sort_by_key(|(tick,_)| *tick);
        }
        if matches!(hit, Hit::Select(Picker::Piece, _)) && !playing {
            tap_kit(app, f, f.focus_pitch[0].unwrap_or(38))?;
        }
        if !f.cfg.no_parts
            && (playing
                || matches!(
                    hit,
                    Hit::ApplyPhrase(_)
                        | Hit::Choose(_)
                        | Hit::Select(
                            Picker::Groove
                                | Picker::FillGroove
                                | Picker::LibraryClips(..)
                                | Picker::LibrarySearch(_),
                            _
                        )
                ))
            && f.worker.is_none()
            && f.analysis_error.is_none()
        {
            let draft = generation(app, f)?;
            if let Some(at) = wait {
                f.queued_take = Some(at);
                f.message = "Queued for the next bar".into();
            } else {
                let fallback = if f.loop_section || f.performance_page {
                    f.cfg.ranges(f.bar)[f.section].0
                } else {
                    f.cfg.start
                };
                let start = if playing {
                    resume_at.unwrap_or(fallback)
                } else {
                    f.cfg.ranges(f.bar)[f.section].0
                };
                f.preview_from = Some(play_from(app, f, &draft, Some(start))?);
                f.preview_tick = None;
            }
            f.draft = Some(draft);
            f.index_draft();
        }
        if f.draft.is_some() {
            f.needs_score = false;
        }
        f.draft_dirty = true;
        Ok(())
    };
    match work() {
        Err(e) => f.message = e,
        Ok(()) => if let Some(prior) = prior { f.remember_edit(prior); },
    }
    if !close {
        if matches!(
            hit,
            Hit::PickSection(_)
                | Hit::Section
                | Hit::Locate(..)
                | Hit::MoveTo(_)
                | Hit::Move
                | Hit::Duplicate
                | Hit::PasteSection
                | Hit::SplitSection
                | Hit::AddSection
                | Hit::RemoveSection
                | Hit::SetBars(_)
                | Hit::SectionBars(_)
                | Hit::Genre(_)
                | Hit::SongForm
        ) {
            let (a, b) = f.cfg.ranges(f.bar)[f.section];
            f.bar_index = f
                .bar_index
                .min(f.cfg.grid.lines(a, b, f.bar).len().saturating_sub(1) as u32);
            f.reveal_bar();
        }
        if !matches!(
            hit,
            Hit::ZoomSong(_)
                | Hit::ScrollTo(_)
                | Hit::ScrollSong(_)
                | Hit::FitSong
                | Hit::AskPhrase(..)
                | Hit::Menu(_)
                | Hit::SearchCaret(_)
        ) {
            update_chart(f, &app.state.project);
        }
        if f.updating {
            app.state.playlist.arranger_focus = Some((f.origin, f.edit_role, f.section));
        }
        drafts::save(app, f);
        app.state.dialogs.push(modal);
    }
    app.modal_changed();
    if reopen_players {
        open_players(app, None, 7);
    }
}

#[cfg(test)]
mod tests;
