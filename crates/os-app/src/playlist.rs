// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Playlist state and editing: tools, clips, tracks, time markers, automation points, undo.
// spec: ui/playlist.md; flp/events/playlist.md (clips, windows, markers); flp/events/automation.md

#[path = "playlist_wave.rs"]
mod wave_cache;
mod audio_tools;
mod transpose;
pub(crate) mod regions;
pub(crate) mod merge;
pub(crate) mod consolidate;
pub(crate) mod send_to_chop;
pub(crate) mod range_gain;
pub(crate) mod clip_pitch;
pub(crate) mod gain_menu;
pub(crate) mod transients;
pub(crate) mod compound;
pub(crate) use compound::close_brush as close_compound_brush;
pub(crate) const TRANSPOSE_VISIBILITY: &str = "visible_playlist-transpose";
pub(crate) const CLIP_LOCK_VISIBILITY: &str = "visible_playlist-clip-position-lock";
pub(crate) const VALUE_CLIPBOARD_VISIBILITY: &str = "visible_mixer-value-clipboard";
pub(crate) const TRACK_LOCK_VISIBILITY: &str = "visible_playlist-track-lock-buttons";
pub(crate) const CLIP_LOCK_MESSAGE: &str = "Unlock the clip position or Playlist track before moving, trimming, slicing or deleting the clip.";

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use os_model::{
    target, AutoMode, AutoPoint, Arrangement, Automation, Channel, ChannelKind, Clip, ClipSource, PlaylistTrack, Rgb, TimeMarker,
};
use os_ui::Rect;

use crate::app::{App, Drag, State};
use crate::control::command::Command;
use crate::snap::EditorSnap;
pub use crate::edit::playlist::{fit_clips, play_window, Fits, ARRANGER_EDIT};

/// The shown arrangement's clips and tracks have their ids, for commands (a clip just made gets its own on the next
/// tick); only then, as a settle numbers everything new (Lemon Studio).
pub(crate) fn clip_ids(s: &mut State) {
    if clips(s).iter().any(|c| c.id.is_none()) {
        crate::control_ui::settle_ids(s);
    }
}

/// A playlist edit `f` as one undo step named `name`. Lemon Studio turns the edit into commands; AQUILA's arranger
/// history is the snapshot taken before it (`snapshot_as`).
pub fn arr_edit<R>(s: &mut State, name: &'static str, f: impl FnOnce(&mut State) -> R) -> R {
    snapshot_as(s, name);
    f(s)
}

/// `Command::SetPlaylistTrack` on track `t` (0-based) setting nothing yet.
pub fn track_cmd(t: u16) -> crate::control::command::Command {
    crate::control::command::Command::set_playlist_track(t + 1)
}

/// Track row pitch at the default size (spec: ui/main-window.md §6); a clip fills its row less the 3 px gap.
pub const ROW_H: f32 = 48.0;
/// Picker item pitch: FL's measured 30 px rows (§1), the smallest; a right-drag on the picker's scroll bar makes the
/// items up to [`PICK_ROW_MAX`] tall, previews of their contents (spec: ui/scroll-bars.md §3).
pub const PICK_ROW: f32 = 31.0;
pub const PICK_ROW_MAX: f32 = 200.0;
/// Track heights Alt+wheel can reach, and the step per wheel notch (§6; FL's `16 + 2 × h`, h = 0..=132, 3 per notch).
pub const ROW_MIN: f32 = 16.0;
pub const ROW_MAX: f32 = 280.0;
pub const ROW_STEP: f32 = 6.0;
/// Title strip of a clip incl. its top border (spec: ui/playlist.md §2).
pub const TITLE_H: f32 = 15.0;
/// Marker lane under the ruler, when the arrangement has time markers (§1).
pub const MARKER_H: f32 = 17.0;
/// Edge grab zone for resizing (OS choice, §3).
const EDGE: f32 = 8.0;
/// Number of tracks (flp playlist.md).
pub const TRACKS: u16 = 500;

/// Playlist tools (§3) and their letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlTool {
    Comp,
    Draw,
    #[default]
    Paint,
    Delete,
    Mute,
    Slip,
    Slice,
    Select,
    Zoom,
    Playback,
}

impl PlTool {
    pub const ALL: [PlTool; 8] =
        [PlTool::Draw, PlTool::Paint, PlTool::Comp, PlTool::Slice, PlTool::Select, PlTool::Delete, PlTool::Mute, PlTool::Zoom];

    pub fn from_letter(c: &str) -> Option<PlTool> {
        Some(match c.to_ascii_lowercase().as_str() {
            "p" => PlTool::Draw,
            "s" => PlTool::Slip,
            "y" => PlTool::Playback,
            "b" => PlTool::Paint,
            "g" => PlTool::Comp,
            "d" => PlTool::Delete,
            "t" => PlTool::Mute,
            "c" => PlTool::Slice,
            "e" => PlTool::Select,
            "z" => PlTool::Zoom,
            _ => return None,
        })
    }

    /// Tool letters with the Logic Pro keyboard profile: C, P, B and T are Logic's Cycle, Piano Roll, Browser and Tool
    /// menu there, so Pencil, Brush, Slice and Mute move to A, F, V and M. The FL Studio profile and Console keep
    /// `from_letter` (P, B, C, T).
    pub fn from_letter_for(c: &str, logic_keys: bool) -> Option<PlTool> {
        if !logic_keys { return Self::from_letter(c); }
        Some(match c.to_ascii_lowercase().as_str() {
            "a" => PlTool::Draw,
            "f" => PlTool::Paint,
            "g" => PlTool::Comp,
            "v" => PlTool::Slice,
            "d" => PlTool::Delete,
            "e" => PlTool::Select,
            "m" => PlTool::Mute,
            "z" => PlTool::Zoom,
            "s" => PlTool::Slip,
            "y" => PlTool::Playback,
            _ => return None,
        })
    }

    pub fn hint(self) -> &'static str {
        match self {
            PlTool::Comp => "Comp (G)",
            PlTool::Draw => "Draw (P) - click places the current clip, drag moves, edges resize, right-click deletes",
            PlTool::Paint => "Brush (B) - place or paint clips; drag clips to move, edges to resize; Ctrl/Strg selects",
            PlTool::Delete => "Delete (D) - click or drag deletes clips",
            PlTool::Mute => "Mute (T) - click or drag mutes / unmutes clips",
            PlTool::Slip => "Slip (S) - drag moves a clip's content inside it",
            PlTool::Slice => "Slice (C) - drag a line to cut clips",
            PlTool::Select => "Select (E) - drag a box to select (Ctrl adds)",
            PlTool::Zoom => "Zoom (Z) - drag a box to zoom, right-click toggles",
            PlTool::Playback => "Playback / Clip Preview (Y) - hold a clip to audition it",
        }
    }
}

/// Snap settings (§4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Snap {
    Custom(u16,u16),
    None,
    #[default]
    Line,
    Cell,
    SixthStep,
    QuarterStep,
    ThirdStep,
    HalfStep,
    Step,
    SixthBeat,
    QuarterBeat,
    ThirdBeat,
    HalfBeat,
    Beat,
    Bar,
}

impl Snap {
    pub const MENU: [Snap; 14] = [
        Snap::Line,
        Snap::Cell,
        Snap::None,
        Snap::SixthStep,
        Snap::QuarterStep,
        Snap::ThirdStep,
        Snap::HalfStep,
        Snap::Step,
        Snap::SixthBeat,
        Snap::QuarterBeat,
        Snap::ThirdBeat,
        Snap::HalfBeat,
        Snap::Beat,
        Snap::Bar,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Snap::Custom(..) => "Custom",
            Snap::None => "(none)",
            Snap::Line => "Line",
            Snap::Cell => "Cell",
            Snap::SixthStep => "1/6 step",
            Snap::QuarterStep => "1/4 step",
            Snap::ThirdStep => "1/3 step",
            Snap::HalfStep => "1/2 step",
            Snap::Step => "Step",
            Snap::SixthBeat => "1/6 beat",
            Snap::QuarterBeat => "1/4 beat",
            Snap::ThirdBeat => "1/3 beat",
            Snap::HalfBeat => "1/2 beat",
            Snap::Beat => "Beat",
            Snap::Bar => "Bar",
        }
    }

    /// Snap unit in ticks at the zoom `bar_w` (Line / Cell = the drawn grid line).
    pub fn ticks(self, ppq: u32, bar_w: f32) -> u32 {
        let step = ppq / 4;
        match self {
            Snap::Custom(..) => self.step(ppq).round() as u32,
            Snap::None => 1,
            Snap::Line | Snap::Cell => grid_ticks(ppq, bar_w),
            Snap::SixthStep => step / 6,
            Snap::QuarterStep => step / 4,
            Snap::ThirdStep => step / 3,
            Snap::HalfStep => step / 2,
            Snap::Step => step,
            Snap::SixthBeat => ppq / 6,
            Snap::QuarterBeat => ppq / 4,
            Snap::ThirdBeat => ppq / 3,
            Snap::HalfBeat => ppq / 2,
            Snap::Beat => ppq,
            Snap::Bar => ppq * 4,
        }
        .max(1)
    }
}

/// `sn`'s unit in ticks in the playlist: as [`Snap::ticks`], but a bar is the project's (its time signature).
pub fn snap_ticks(s: &State, sn: Snap, bar_w: f32) -> u32 {
    match sn {
        Snap::Bar => s.project.bar_ticks(),
        sn => sn.ticks(ppq(s), bar_w),
    }
}

/// The playlist's current snap unit in ticks at the zoom `bar_w` ([`snap_ticks`]).
pub fn snap_unit(s: &State, bar_w: f32) -> u32 {
    snap_ticks(s, grid_snap(s), bar_w)
}

/// Ticks between the drawn grid lines: steps when a beat is wide, beats normally, bars when zoomed far out.
pub fn grid_ticks(ppq: u32, bar_w: f32) -> u32 {
    let beat_px = bar_w / 4.0;
    if beat_px >= 64.0 {
        ppq / 4
    } else if beat_px >= 6.0 {
        ppq
    } else {
        ppq * 4
    }
}

/// Picker panel lists (§1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PickKind {
    #[default]
    Pattern,
    Audio,
    Automation,
}

/// What a tool drag draws over the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Overlay {
    Comp { clip: usize, a: u32, b: u32 },
    Marquee(Rect),
    ZoomBox(Rect),
    TrackInsertion(f32),
    Region(u32,u32,u32),
    /// Slice line at a tick over a span of tracks.
    Slice { tick: u32, t0: u16, t1: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    None,
    Check(bool),
    Radio(bool),
}

/// Commands of the playlist's popup menus (§10).
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Grid(crate::detailed_grid::Control),
    Region(regions::Command),
    PluginModulation(usize,crate::plugin_modulation::Command),
    InstrumentIcon(crate::channel_icons::Target,Option<u16>),
    PickerCategory(bool, Option<&'static str>),
    Picker(crate::plugin_picker::Hit),
    EditorToolbar(crate::editor_toolbar::Kind, crate::editor_toolbar::Command),
    HardwareSynth(crate::hardware_synth::Command),
    MidiOutEdit(usize, crate::piano::Lane),
    MidiOutMap(usize, crate::midi_out_instrument::MapCommand),
    EditArranger(usize),
    Transpose(i32),
    Scoring(crate::scoring::Command),
    Visual(crate::visual_scenes::Command),
    HeaderDrop(crate::playlist_tracks::drops::Command),
    #[cfg(plugin_windows)]
    SamplerTrack(crate::route_picker::SamplerTrackCommand),
    TrackLink(crate::playlist_links::Command),
    Arranger(u16,u8),
    ArrangerFromClip(usize, u8),
    ArrangerBand(usize, Option<usize>),
    ImportReport,
    ExportImportReport,
    ImportOptions,
    MergeProject,
    FindMissingSamples,
    ApproveSubstitutes,
    /// Missing files by the path the song stores: whatever names one (`crate::missing::named_samples`) takes the new one.
    LocateMissingSample(String),
    BrowseMissingSample(String),
    UseMissingSample(String,std::path::PathBuf),
    MainMenu(usize, usize),
    /// What a button outside the menus does (`crate::command_search`).
    Press(Box<crate::app::Action>),
    StripSilence(usize),
    TransientSlice(usize),
    /// The drums that somebody said into the microphone.
    Beatbox(usize),
    DistributeSlices(usize),
    MixPrep(usize),
    Warp(usize),
    WarpSensitivity(u8),
    VocalAlign(usize),
    TuneToReference(usize),
    AutoVocal(usize),
    Normalize(usize, crate::clip_normalize::Mode),
    RangeGain(Option<usize>),
    ClipGain(usize, gain_menu::Command),
    /// The box that sets an audio clip's own pitch in semitones.
    ClipPitchEdit(usize),
    Compound(compound::Command),
    WaveDetail(u8),
    WaveColors(transients::WaveColors),
    CompTrack(u16),
    CompUse(usize, bool),
    /// Unpack a comp's take lanes into ordinary tracks.
    CompUnpack(u16),
    /// Comp section crossfade length in milliseconds (0 = off).
    CompCrossfade(usize),
    PopupBack(Box<Popup>),
    Harmony(crate::harmony::HCmd),
    TypingLayout(crate::typing_layout::Change),
    Nothing,
    /// The tempo display menu's own part (spec: ui/tempo-menu.md).
    Tempo(crate::tempo_menu::TCmd),
    /// A knob menu's Remote control part (spec: ui/remote-control.md §1).
    Remote(crate::remote::RCmd),
    /// Settings > MIDI ▸ External clock sync: the device chosen (`None` = Off).
    MidiExt(Option<String>),
    Controller(String, usize),
    /// Plugin window menu > Detached: rack row, new state (spec: ui/plugin-window.md "Docking and the window menu").
    #[cfg_attr(not(windows), allow(dead_code))]
    WaveSize(usize,u16),
    PluginDetach(usize, bool),
    /// Options ▸ Detached of the Mixer or the Channel rack: the window, its new state (spec: ui/mixer.md §6.2).
    Detach(crate::app::Win, bool),
    /// Change icon... ▸: a rack row or `fx_key`, and the index into `ICONS` (`None`: no icon).
    SetIcon(usize, Option<usize>),
    /// Plugin window menu > Channel: Save channel state as..., Browse channel states, and a channel state added.
    ChannelState(crate::channel_states::CsCmd),
    /// Plugin window menu > CPU: the window's channel row or `fx_key`, and which switch (`true` = Smart disable, else
    /// Allow threaded processing) to flip (spec: ui/plugin-window.md "CPU").
    PluginCpu(usize, bool),
    NotYet(&'static str),
    Tool(PlTool),
    /// The playlist's magnet setting (§4).
    Snap(EditorSnap),
    AbsoluteTrimSnap,
    ClipSnapAnimation,
    /// The main toolbar's global snap (spec: ui/global-snap.md §2).
    GlobalSnap(Snap),
    Undo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    ShiftTime(i32),
    ShiftTracks(i32),
    Mute(bool),
    MakeUnique,
    InsertSpace,
    DeleteSpace,
    /// Shift+G / Alt+G (§3a): group the selected clips / take their groups apart.
    GroupClips,
    UngroupClips,
    /// Shift+Tab: the next common snap setting (§4).
    CycleSnap,
    Consolidate,
    MasterBounce,
    SendToChop(usize),
    RenderTrack(u16, crate::track_render::Mode),
    UnfreezeTrack(u16),
    SelectAll,
    Deselect,
    InvertSelection,
    SelectMuted,
    SelectSource,
    SelectTime,
    /// A line that turns a loop into a song.
    Energy,
    HowItWas,
    WhatNow,
    HowMade,
    ZoomIn,
    ZoomOut,
    ZoomAll,
    ZoomSelection,
    /// Time markers (§7a). The ▸ menu's Time markers items: Add one... (the name box at the song position), Add auto,
    /// Add jump to next bar, Add one every ▸ (its list, then the base-name box for every n bars), Add time signature
    /// change... (the dialog), Place loop (a Loop marker on or off), Delete (in the time selection), Change to marker
    /// loop.
    AddMarker,
    AddAutoMarker,
    AddJumpMarker,
    MarkerEveryMenu,
    MarkerProfile(u8),
    ClipEffects(usize),
    ClipStyle(usize, crate::clip_styles::Style),
    /// Fill the silences of a clip's track with it (`audio_tools`).
    FillGaps(usize),
    CheckAudio,
    ClipPositionLock(usize),
    ClipSignal(usize,crate::signal_tools::Mode),
    Mpe(crate::mpe::Command),
    PitchDraw(crate::piano_pitch::Command),
    ResetPatternStretch(usize),
    MarkerEvery(u32),
    /// Add two... (§7a): the base-name box, then "<base> -  start" and "<base> -  end" at the time selection's ends.
    AddTwoMarkers,
    /// Add key marker ▸ (§7a): its two-column list as a menu of its own, a root note (the list stays open) and a scale
    /// (`os_model::SCALES` index, −1 Default, −2 Black notes), which adds the key marker at the song position.
    KeyMarkerMenu,
    KeyRoot(u8),
    AddKeyMarker(i32),
    AddSignature,
    PlaceLoop,
    DeleteMarkers,
    ToMarkerLoop,
    /// The marker row's menus, at the clicked tick: Add marker..., Add time signature..., Place loop.
    MarkerAddAt(u32),
    MarkerSigAt(u32),
    PlaceLoopAt(u32),
    DeleteMarker(usize),
    RenameMarker(usize),
    MarkerColor(usize,Option<u32>),
    /// Move content left (false) or right (true) of a marker's section.
    MoveContent(usize, bool),
    /// A marker's action: its kind (`TimeMarker::PLAIN` …); Time signature asks for the signature first.
    MarkerAction(usize, u8),
    ClipMute(usize),
    ClipDelete(usize),
    /// Edit ▸ Pitch selected audio clips one semitone down / up (7 / 8), Reverse selected audio clips (9) (spec:
    /// ui/playlist-clip-properties.md §1).
    PitchSelected(i32),
    ReverseSelected,
    /// Alt+7 / Alt+8: the selected audio clips one cent down / up (spec: ui/audio-clip-pitch-reverse.md).
    PitchSelectedCents(i32),
    /// The clip menu's pitch and Reverse entries: the clip, and the semitones (0 = Reverse).
    ClipPitch(usize, i32),
    ClipReverse(usize),
    /// The clip menu's Reset pitch.
    ClipResetPitch(usize),
    /// A fade, tension or gain handle's menu entry (spec: ui/playlist-fades-gain.md).
    Handle(usize, crate::clip_handles::HCmd),
    /// Edit ▸ Automatic crossfades (spec: ui/playlist-fades-gain.md §3).
    AutoCrossfades,
    /// The audio clip menu's Chop into ▸ entries, on the clip (spec: ui/playlist-chop.md §1).
    Chop(usize, crate::clip_chop::Unit),
    /// Edit ▸ Merge pattern clips (false) / Merge similar pattern clips (true); the track menu's Merge pattern clips
    /// (spec: ui/playlist-merge-tracks.md §1, §2).
    MergeClips(bool),
    MergeTrack(u16),
    /// Edit ▸ Merge automation clips (Ctrl+Alt+G; spec: ui/playlist-merge-tracks.md §2).
    MergeAutomation,
    /// Tools ▸ Clone selected playlist track(s); the track menu's Clone... (spec: ui/playlist-merge-tracks.md §3).
    CloneTracks,
    CloneTrack(u16),
    /// The ▸ menu's Collapse all grouped tracks (true) / Expand all grouped tracks (spec: ui/playlist-merge-tracks.md
    /// §4).
    CollapseAll(bool),
    ClipUnique(usize),
    CleanupAudio(usize),
    TeslaTool(usize, tesla::cleanup_link::Tool),
    ClipSession(usize),
    /// An audio clip as heard (trims, fades, gain, the channel's settings) rendered to a new sample, which it then plays.
    ClipUniqueSample(usize),
    /// Audio clip ▸ Automate ▸ Volume (false) / Panning (true): an automation clip over it (`crate::auto_targets`).
    ClipAutomate(usize, bool),
    PatternMidiFile(usize),
    ClipEditSource(usize),
    /// The channel that plays an audio clip, in its window.
    ClipChannel(usize),
    ClipSelectSimilar(usize),
    LoopClip(usize),
    ClipRename(usize),
    ClipRandomColor(usize),
    ClipColor(usize),
    ClipPreview(usize),
    ClipRoute(usize),
    /// To mixer tracks of their own; `true`: in a row from the selected one on.
    SendToMixer(crate::send_to_mixer::Of, bool),
    FitLoop(usize, crate::loop_fit::Fit),
    SeparateStems(usize),
    ExtractMidi(usize),
    StemMidiMode(u16, crate::midi_extraction::Audition),
    AraMenu(usize),
    AraChoose(usize,usize),
    AraRemove(usize),
    AraScan,
    /// A picker item's menu (§10a) on an audio or automation clip source: the command and the source's channel index.
    Pick(PickCmd, u16),
    DeletePickerSelection(ClipSource),
    PointDelete(u16, usize),
    /// The point menu's Copy value / Paste value (the clipboard every control shares).
    PointCopy(u16, usize),
    PointPaste(u16, usize),
    CopyValue(crate::typein::Target),
    PasteValue(crate::typein::Target),
    PointOriginal(u16, usize),
    Control(crate::playlist_controls::Control),
    TogglePicker,
    ChooseSource(ClipSource),
    PointMode(u16, usize, AutoMode),
    PointValue(u16, usize),
    TrackRename(u16),
    TrackAutoName(u16),
    TrackMute(u16),
    TrackLock(u16),
    TrackAutomation(u16, Option<u16>),
    TrackAutomationSeparate(u16),
    TrackAutomationToggle(u16),
    TrackAutomationCreate(u16, u32, String, f64),
    ClipMoveOwnTrack(usize),
    ClipAttachToTrack(usize),
    TrackSolo(u16),
    /// Group the track with the one above it, or take it out of its group (§6a).
    CreateFolder(u16),
    DissolveFolder(u16),
    TrackGroup(u16),
    /// Track mode ▸ (§6c): unassigned, an audio track, an instrument track.
    TrackMode(u16, crate::track_links::Mode),
    /// Arrangements (§12): show arrangement `n`, add an empty one, clone / rename / delete the current one, copy
    /// arrangement `n`'s clips into the current one.
    ArrSelect(u16),
    ArrAdd,
    ArrClone,
    ArrRename,
    ArrDelete,
    ArrMerge(u16),
    /// Tools (§10): render every track to its own file; move clip starts onto the snap grid.
    ExportTracks,
    ExportStems,
    ExportMinusTrack(u16),
    QuantizeStarts,
    /// Shift+M: resizing audio clips stretches them (§9b).
    StretchMode,
    /// Collapse / expand the group the track leads or belongs to (§6a).
    GroupCollapse(u16),
    TrackUp(u16),
    TrackDown(u16),
    TrackInsert(u16),
    TrackDelete(u16),
    TrackDeleteAll,
    TrackColor(u16, Option<Rgb>),
    TrackCustomColor(u16),
    AllRowHeight(u16,u16),
    TrackHeight(u16,Option<u16>),
    TrackMuteClips(u16, bool),
    /// "Create automation clip" on a control: target, name, current value 0..1.
    CreateAutomation(u32, String, f64),
    PeakLink(crate::peak_link::Command),
    /// "Edit automation" on a control: target, name, current value 0..1, a plugin parameter's range (`crate::events`).
    EditEvents(u32, String, f64, Option<(f64, f64)>),
    /// Edit automation in a window: a second event editor window (`App::edit_events_window`).
    EditEventsWindow(u32, String, f64, Option<(f64, f64)>),
    /// An entry of the event editor's menu.
    Events(crate::events::EvCmd),
    /// "Set as song start value" on a control: target, current value 0..1; "Remove start value": target
    /// (`crate::init`).
    InitControl(u32, f64),
    DeleteInit(u32),
    ResetEmptyTracks,
    /// TOOLS ▸ Lock all tracks to their clips (true) / Unlock all tracks from their clips (false) (`lock_tracks`).
    LockClips(bool),
    /// The ▸ menu's Prepare for performance mode and Performance mode (Ctrl+P) (spec: ui/performance-mode.md §1).
    PerfPrepare,
    /// A pick in Marker settings' Spacing list (true) or Marker count list.
    PerfMarkerPick(bool, u8),
    PerfToggle,
    /// Performance mode's view and scene checks (§3, §3a).
    PerfClipProgress,
    PerfTrackProgress,
    PerfPlusScene,
    PerfVelocitySubclips,
    /// A track's Performance settings ▸ entry (§4): track, which list (0 Press, 1 Motion, 2 Trigger sync, 3 Position
    /// sync, 4 Queue, 5 Tolerant), the choice.
    PerfSet(u16, u8, u8),
    /// Quantize song jumps ▸ (`PlaylistState::jump_quantize`).
    JumpQuantize(u8),
    /// Browser options menu (spec: ui/browser.md §4).
    Browser(crate::browser::BCmd),
    /// Plugin menus (spec: ui/plugin-menu.md).
    Plugin(crate::plugin_menu::PlugCmd),
    /// The project picker (spec: ui/project-picker.md).
    Project(crate::project_picker::ProjCmd),
    /// Channel rack menus (spec: ui/channel-rack.md §17-21).
    Rack(crate::rack::RCmd),
    /// Mixer menus (spec: ui/mixer.md §6-7).
    Mixer(crate::mixer::MCmd),
    /// A slot command from the plugin window menu of mixer track `.0`'s slot (a mixer or plugin menu command): the
    /// track is the selected one for the command only.
    SlotWin(u16, Box<Cmd>),
    /// Plugin parameter menus (spec: plugins/plugin-parameters.md §5-6).
    Param(crate::params::PCmd),
    /// "Enter value..." of a knob or parameter menu (spec: ui/type-in-value.md).
    TypeIn(crate::typein::Target),
    TypeTempo,
    /// "Reset" of a knob, fader or slider menu: back to its default (spec: ui/mixer.md §6.3).
    Reset(crate::knobs::Control),
    /// Plugin presets (spec: plugins/presets.md).
    #[cfg_attr(not(windows), allow(dead_code))]
    Preset(crate::presets::PCmd),
    /// A Misc tab list entry: rack row, value, new value (spec: ui/plugin-window.md "Misc tab").
    #[cfg_attr(not(windows), allow(dead_code))]
    Misc(usize, crate::misc_page::M, f32),
    MidiRouting(crate::midi_routing::Command),
    PluginMidi(usize, bool, Option<u8>),
    /// An entry of a menu a hosted plugin asked the host to pop up (VST 3 context menu): its `hosted` key, the menu,
    /// the entry (spec: plugins/vst3-hosting.md §9).
    PluginMenu(usize, u64, usize),
    /// Piano roll Tools menu (spec: ui/piano-roll.md §11).
    Piano(crate::piano_tools::NCmd),
    /// FILE ▸ Import ▸ MIDI file... and the piano roll's Import MIDI file... (true), Export MIDI... and Export as MIDI
    /// file... (spec: ui/midi-files.md §1).
    MidiImport(bool),
    MidiExport(bool),
    Score(crate::notation::Command),
    /// The Arpeggiate dialog's menus (spec: ui/piano-arpeggiate.md §1).
    Arp(crate::arpeggiate::ACmd),
    /// FILE ▸ Recent projects ▸ More: open recent project `n` (spec: ui/recent-projects.md §2).
    OpenRecent(usize),
    OpenTapper,
    /// HELP ▸ Tutorials ▸: open a page in the web browser (`crate::help_links`).
    Web(&'static str),
    /// The Flam dialog's Options ▸ presets (spec: ui/piano-flam.md §5).
    FlamPreset(crate::flam::Preset),
    /// The Limit dialog's Key, scale and Snap ▸ menus (spec: ui/piano-limit.md §1).
    Limit(crate::piano_dlg::LCmd),
    /// The Claw machine dialog's Period and Trash every ▸ menus (spec: ui/piano-claw.md §1).
    Claw(crate::piano_dlg::CCmd),
    /// The LFO dialog's Shape ▸ menu (spec: ui/piano-lfo.md §1).
    LfoShape(crate::lfo::Shape),
    /// The Quantize dialog's template ▸ and duration menus (spec: ui/piano-quantize.md §1, §2).
    Quant(crate::quantize::QCmd),
    /// The Chop dialog's pattern ▸ menu (spec: ui/piano-chop.md §1): a pattern file, None for the built-in Default.
    ChopPattern(Option<std::path::PathBuf>),
    /// Settings > Audio menus: device, sample rate, buffer length (spec: ui/settings.md "Audio").
    Audio(crate::audio_cfg::Set),
    /// The toolbar CPU panel's menu (spec: ui/main-window.md §13).
    Cpu(crate::cpu::CpuCmd),
    /// The metronome button's menu: the click sound (spec: ui/metronome.md §2).
    MetronomeSound(os_engine::metronome::Sound),
    /// The metronome button's menu: the volume in dB (spec: ui/metronome.md §2).
    MetronomeVolume(i8),
    AuditionRoute(crate::preview_track::Source, u16),
    /// The Record button's menu checks (spec: ui/recording.md §2).
    Record(crate::record::Opt),
    /// Recording precount's length in bars (spec: ui/recording.md §3).
    RecPrecountBars(u32),
    /// One-click audio recording's input, and whether the take goes into the audio editor rather than the playlist
    /// (spec: ui/one-click-recording.md §2).
    OneClick(crate::capture::Input, bool),
    /// One-click audio recording into the audio editor: asks for the input (spec: ui/one-click-recording.md §2).
    OneClickEditor,
    /// The record popups: what to record, the metronome menu's precount, the score logger (spec: ui/recording.md).
    Rec(crate::record::RecCmd),
    /// Settings > Project ▸ Numerator / Denominator: the project's bar, beats per bar and steps per beat (events 17,
    /// 18; spec: ui/settings-choices.md "Project").
    Bar(u16, u16),
    /// Settings > Project ▸ Set as: time signature (true) or time division (event 35).
    TimeMode(bool),
    /// Settings > Project ▸ Timebase (PPQ).
    Timebase(u16),
    /// Settings > Project ▸ Advanced ▸ Panning law: event 23's value (0 Circular, 2 Triangular).
    PanningLaw(u8),
    /// The auto-scrolling button's menu (spec: ui/auto-scrolling.md §2).
    ContinuousScrolling,
    /// A PATTERNS command from a pattern's right-click menu in the picker (spec: ui/pattern-menu.md §3).
    Pattern(crate::patterns::Cmd),
    /// The time display's mode, and its middle unit (Beat when true) (spec: ui/time-display.md §1).
    ClockMode(crate::clock::Mode),
    ClockBeat(bool),
    /// A Toolbars menu switch (spec: ui/toolbar-menu.md §8).
    Toolbar(crate::views::toolbar::Switch),
    /// VIEW ▸ Arrange windows ▸ (`crate::arrange`).
    Arrange(crate::arrange::Layout),
    /// VIEW ▸ Background ▸ Set image wallpaper... (`crate::wallpaper`).
    Wallpaper,
    /// VIEW > Background > Set background color... > a colour (`None`: the theme shows its picture again).
    BackColor(Option<os_model::Rgb>),
    /// A toolbar preset picked (spec: ui/toolbar-menu.md §8).
    ToolbarPreset(crate::toolbar::PresetId),
    /// The toolbar editor's Save preset as... and Delete preset.
    ToolbarSave,
    WorkspaceLayout(crate::workspace_layout::Command),
    ToolbarDelete,
    /// A value picked in a list of the time signature dialog: denominator (true) or numerator (spec:
    /// ui/pattern-time-signature.md §1).
    TimeSig(bool, u8),
    /// A settings page combo declared in `crate::prefs`: that entry of its choices.
    Pref(&'static crate::prefs::Combo, usize),
    /// Settings > Info ▸ the genre menu: a genre, None for "(none)" (spec: ui/settings-choices.md "Info").
    Genre(Option<&'static str>),
    /// Settings > Theme ▸ a Themes tile's right-click menu (`crate::theme_library`).
    Theme(ThemeCmd),
    /// Settings > General ▸ Default template: "Empty" or "<category>/<template>" (`crate::templates`).
    Template(String),
    /// FILE ▸ New from template ▸: "Empty" or "<category>/<template>" (`crate::project_files`).
    NewTemplate(String),
    /// Settings > General ▸ Hints and warnings ▸ the Manage messages menu (`crate::messages`).
    Messages(crate::messages::Pick),
    /// Settings > Project ▸ Data folder's menus and the forms' lists (`crate::data_folder`).
    DataFolder(crate::data_folder::DCmd),
    MenuLayout(crate::menu_layout::Action),
    InputBinding(crate::input_bindings::Edit),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PItem {
    pub instrument_icon: Option<u16>,
    pub label: Cow<'static, str>,
    pub key: &'static str,
    pub cmd: Cmd,
    pub mark: Mark,
    pub enabled: bool,
    /// Drawn dim though it works (Manage messages: an entry that is off).
    pub dim: bool,
    /// Section header (not clickable).
    pub head: bool,
    pub sep: bool,
    /// Column break: the following items start a new column (not drawn).
    pub col: bool,
    /// A built-in presentation group whose commands keep their prior menu-customization IDs.
    pub(crate) layout_group: bool,
    /// Persistent identity for entries whose display label can change during a rescan.
    pub(crate) layout_id: Option<String>,
    pub children: Vec<PItem>,
}

impl PItem {
    pub fn display_label(&self,language:crate::prefs::language::Language) -> &str {
        match &self.label { Cow::Borrowed(s)=>language.text(s), Cow::Owned(s)=>s }
    }

    pub fn new(label: impl Into<Cow<'static, str>>, cmd: Cmd) -> Self {
        PItem { instrument_icon: None, label: label.into(), key: "", cmd, mark: Mark::None, enabled: true, dim: false, head: false, sep: false, col: false, layout_group: false, layout_id: None, children: Vec::new() }
    }
    pub fn key(mut self, k: &'static str) -> Self {
        self.key = k;
        self
    }
    pub fn mark(mut self, m: Mark) -> Self {
        self.mark = m;
        self
    }
    pub fn off(mut self) -> Self {
        self.enabled = false;
        self
    }
    pub fn dim(mut self, on: bool) -> Self {
        self.dim = on;
        self
    }
    pub fn head(label: impl Into<Cow<'static, str>>) -> Self {
        PItem { head: true, ..PItem::new(label, Cmd::Nothing) }
    }
    pub fn sep() -> Self {
        PItem { sep: true, ..PItem::new("", Cmd::Nothing) }
    }
    pub fn col() -> Self {
        PItem { col: true, ..PItem::new("", Cmd::Nothing) }
    }
    pub fn sub(label: impl Into<Cow<'static, str>>, children: Vec<PItem>) -> Self {
        PItem { children, ..PItem::new(label, Cmd::Nothing) }
    }
    pub(crate) fn menu_group(label: &'static str, children: Vec<PItem>) -> Self {
        PItem { layout_group: true, ..PItem::sub(label, children) }
    }
    pub fn not_yet(label: &'static str) -> Self {
        PItem::new(label, Cmd::NotYet(label)).off()
    }
}

/// A popup menu (the playlist ▸ menu, the snap menu, clip / point / track / knob menus).
#[derive(Debug, Clone, PartialEq)]
pub struct Popup {
    pub x: f32,
    pub y: f32,
    pub items: Vec<PItem>,
    /// Open submenu: index of its parent item.
    pub sub: Option<usize>,
    /// The first column shown of the list and of its open submenu, when they are wider than the window (spec:
    /// ui/menus.md "Menus wider than the window"; `views::playlist::popup_list`).
    pub scroll: [usize; 2],
    /// Each deeper open folder: selected row in its parent and its own column scroll.
    pub cascade: Vec<(usize, usize)>,
}

impl Popup {
    pub(crate) fn submenu_item(&self, depth: usize, index: usize) -> Option<&PItem> {
        let mut entries = &self.items.get(self.sub?)?.children;
        for &(parent, _) in self.cascade.get(..depth.checked_sub(1)?)? {
            entries = &entries.get(parent)?.children;
        }
        entries.get(index)
    }
}

/// A Themes tile's menu (Settings > Theme; `App::theme_cmd`): the tile's index in `SettingsUi::themes`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThemeCmd {
    Appearance(crate::advanced_theme::Target),
    Duplicate(usize),
    Rename(usize),
    Delete(usize),
    Show(usize),
}

/// What an inline text box edits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EditTarget {
    Grid(crate::detailed_grid::Control),
    RangeGain(Option<usize>, u32, u32),
    ClipGain(usize),
    ClipPitch(usize),
    MidiOutMap(usize, crate::midi_out_instrument::MapField),
    CompoundName(Option<u32>),
    Region(Option<usize>,u32,u32),
    TrackName(u16),
    MarkerName(usize),
    PianoMarkerName(u16, usize),
    NewPianoMarker(u16, u32),
    NewMarker(u32),
    /// Add one every n bars: the base name of "<base> #1", "<base> #2" … (§7a).
    MarkerBase(u32),
    /// Add two...: the base name of the markers at the time selection's start and end (§7a).
    MarkerTwo(u32, u32),
    PointValue(u16, usize),
    PatternName(u16),
    /// Mixer track name (spec: ui/mixer.md §2) and a mixer slot's plugin name (§7).
    MixerName(u16),
    MixerSeparatorName(u16),
    MixerInputDelay(u16),
    PlaybackDelay(usize),
    SlotName(u16, u8),
    /// A line of the karaoke's words.
    StageWords(u16),
    /// The name of member `.2` (its id) of the container at place (`.0`, `.1`): a track and slot, or a rack row and
    /// `container::CHANNEL` (Lemon Studio's design, `crate::container::rename`).
    MemberName(u16, u8, u32),
    /// The mixer track menu's Insert multiple...: how many tracks to insert in front of this one.
    MixerInsert(u16),
    /// The mixer track menu's Create group...: the track's name, then the group's separators (`mixer::create_group`).
    MixerGroup(u16),
    /// The track routing menu's Create submix...: the name of its sources and, with " master", of the track
    /// (`mixer::name_submix`).
    MixerSubmix(u16),
    /// A clip handle's value box (spec: ui/playlist-clip-handles.md): clip `i`, handle `h` (`clip_handles::commit`).
    Handle(usize, Handle),
    /// TOOLS > Chord progression tool...: the progression written into the piano roll (`chord_tool::write`).
    Chords,
    /// The current arrangement's name (§12).
    ArrangementName,
    /// The value box of "Enter value..." and whether it reads normalized values (spec: ui/type-in-value.md).
    TypeIn(crate::typein::Target, bool),
    Tempo,
    TimelineTempo(u32),
    TimelineTempoPosition(u32),
    TimelineChord(u32),
    TimelineVideoStart(usize),
    VisualText(crate::visual_scenes::Key, bool),
    VisualValue(crate::visual_scenes::Key, crate::visual_scenes::Parameter),
    TimelineMarkerSeconds(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextEdit {
    pub editor: crate::dialog::Field,
    pub target: EditTarget,
    pub text: String,
    /// Where the box is drawn (screen).
    pub at: (f32, f32),
    /// The whole text is selected: typing replaces it (the value box opens so, spec: ui/type-in-value.md §1).
    pub sel: bool,
}

/// A waveform summary for drawing audio clips: min/max per `per` frames (left channel + right mixed).
pub fn wave_detail()->u8 {crate::prefs::text("playlist_wave_detail").and_then(|v|v.parse::<u8>().ok()).unwrap_or(0).min(2)}
pub fn max_zoom()->f32 {match wave_detail(){1=>12000.,2=>192000.,_=>600.}}
pub fn zoom_limit(s:&State)->f32{if s.playlist.vocal.row.is_some() || s.playlist.warp.is_some(){max_zoom().max(48000.)}else{max_zoom()}}

#[derive(Debug, Clone)]
pub struct Wave {
    pub fine: RefCell<Option<std::sync::Arc<os_engine::sample::Sample>>>,
    pub rate: u32,
    pub frames: usize,
    pub per: usize,
    pub source_peak: f32,
    pub peaks: Vec<(f32, f32)>,
    /// The same peaks, eight by eight, and again: a long stretch is read in a few steps.
    pub(crate) levels: Vec<Vec<(f32, f32)>>,
}

impl Wave {
    pub(crate) fn from_sample(sample: &os_engine::Sample) -> Self {
        let per = 64;
        let mut source_peak = 0.0_f32;
        let peaks = sample.left.chunks(per).zip(sample.right.chunks(per))
            .map(|(left, right)| {
                left.iter().zip(right).fold((f32::MAX, f32::MIN), |(lo, hi), (&l, &r)| {
                    // Sampler Normalize measures both channels before the Playlist mixes them for display.
                    source_peak = source_peak.max(l.abs()).max(r.abs());
                    let mono = (l + r) * 0.5;
                    (lo.min(mono), hi.max(mono))
                })
            })
            .collect();
        Self::with_peaks(sample.rate, sample.frames(), per, source_peak, peaks)
    }

    pub(crate) fn with_peaks(rate: u32, frames: usize, per: usize, source_peak: f32, peaks: Vec<(f32,f32)>) -> Self {
        let mut levels: Vec<Vec<(f32,f32)>> = Vec::new();
        loop {
            let prev = levels.last().unwrap_or(&peaks);
            if prev.len() < 16 { break; }
            let next = prev.chunks(8).map(|p| Self::reduce(p, (f32::MAX, f32::MIN))).collect();
            levels.push(next);
        }
        Self { fine: RefCell::new(None), rate, frames, per, source_peak, peaks, levels }
    }

    #[inline]
    fn reduce(peaks: &[(f32,f32)], start: (f32,f32)) -> (f32,f32) {
        peaks.iter().fold(start, |(lo, hi), &(l,h)| (lo.min(l), hi.max(h)))
    }

    /// Exact min/max over the half-open interval of base bins. Fold the
    /// unaligned edges here and jump eight bins at a time for the interior.
    #[inline]
    pub(crate) fn peak_range(&self, mut a: usize, mut b: usize) -> (f32,f32) {
        let mut level = &self.peaks;
        let mut extremes = (f32::MAX, f32::MIN);
        for next in &self.levels {
            if b - a < 16 { break; }
            let (left, right) = (a.div_ceil(8), b / 8);
            extremes = Self::reduce(&level[a..left * 8], extremes);
            extremes = Self::reduce(&level[right * 8..b], extremes);
            a = left;
            b = right;
            level = next;
        }
        Self::reduce(&level[a..b], extremes)
    }

    pub fn secs(&self) -> f64 {
        self.frames as f64 / f64::from(self.rate.max(1))
    }
}

/// What a playlist undo step keeps (`crate::history`): the shown arrangement's clips, markers and tracks, the
/// automation data and the channels' stretch settings and mixer tracks (an audio clip placed on an audio track moves
/// its channel to the track's mixer track, `track_links::route_clips`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RowLinks {
    audio:Option<(Vec<os_model::Channel>,Vec<os_model::vocal::Edit>,Vec<os_model::audio_edit::Document>)>,
    pub(crate) selected: u16,
    last: HashMap<u16,u16>,
    samplers: HashMap<usize,u16>,
    views: HashMap<u16,u16>,
    owners: HashMap<u16,u16>,
    solo: Option<(u16,Vec<bool>)>,
    picker_order: Vec<ClipSource>,
    attached_order: Vec<u16>,
    attached_hidden: Vec<u16>,
    visible_tracks: Option<u16>,
}
pub(crate) type Snapshot = (Vec<Clip>, Vec<TimeMarker>, Vec<PlaylistTrack>, Vec<Automation>, Vec<([u32; 4], u8, u16)>, HashMap<u16, f64>, Vec<(u16,u16,u16,u16)>, RowLinks);

pub(crate) const FOLLOW_PLACEMENT_VISIBILITY: &str = "visible_playlist-follow-end-placement";

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PlacementEdge {
    pub arrangement: usize,
    pub position: f32,
    pub zoom: f32,
    pub view: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenameFocus {
    #[default]
    Clips,
    Track,
    Pattern,
}

/// Who says what Play plays, the pattern or the song.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) enum Plays {
    /// It stays as it is, until a clip is put in the song by hand.
    #[default]
    AsItWas,
    /// The work: the song, as it was last set.
    Work(bool),
    /// The display, where someone chose it.
    Chosen,
}

pub struct PlaylistState {
    compound_brush: Option<compound::Brush>,
    compound_editor: Option<compound::Editor>,
    pub(crate) arranger_pending: Option<crate::arranger::quick::Pending>,
    pub(crate) arranger_focus:Option<(u16,usize,usize)>,
    pub scoring: crate::scoring::Controls,
    pub visuals: crate::visual_scenes::Controls,
    pub attached: Option<crate::attached_mixer::Attached>,
    pub(crate) inspector_layouts: crate::attached_mixer::InspectorLayouts,
    /// The view at the placement and the first clip appended by the gesture.
    pub(crate) placement_edge: Option<(PlacementEdge, usize)>,
    /// A clip was put in the arrangement by hand since `App::follow_work` last looked.
    pub(crate) placed: bool,
    pub(crate) plays: Plays,
    /// The last press on a clip's setting in the inspector, for its double click.
    pub(crate) last_setting: Option<(crate::clip_props::Setting, std::time::Instant)>,
    /// Rightmost reserved scroll position in bars, keyed by arrangement index.
    pub(crate) placement_room: Option<(usize, f32)>,
    pub warp: Option<crate::warp::Form>,
    pub warp_loading: Option<crate::warp::Loading>,
    pub vocal:crate::vocal::View,
    pub tool_changed: Option<std::time::Instant>,
    pub controls: crate::playlist_controls::Controls,
    pub original_values: HashMap<u16, f64>,
    pub after_wave: Option<crate::signal_tools::Preview>,
    pub tool: PlTool,
    /// The magnet's setting (§4); Main follows the global snap (spec: ui/global-snap.md).
    pub snap: EditorSnap,
    /// The current clip source (what Draw / Paint place); `None` = the current pattern.
    pub source: Option<ClipSource>,
    pub picker_visible: bool,
    pub picker_ui: crate::clip_picker::Picker,
    pub picker: PickKind,
    /// Picker list scroll, pixels.
    pub pick_scroll: f32,
    /// Picker item pitch of each list (patterns, audio clips, automation clips), pixels: a right-drag on the picker's
    /// scroll bar resizes the shown list's (`set_pick_row`).
    pub pick_rows: [f32; 3],
    /// Selected clips (indices into the first arrangement's clips).
    pub sel: Vec<usize>,
    /// Selected track (Ctrl+Up / Down, header click).
    pub header_selection:Vec<u16>,
    pub rename_focus: RenameFocus,
    pub(crate) header_anchor:Option<u16>,
    pub drop_folder:Option<u16>,
    pub track: u16,
    pub selected_points: Option<(u16, Vec<AutoPoint>)>,
    pub automation_last: HashMap<u16, u16>,
    pub sampler_rows: HashMap<usize, u16>,
    pub automation_views: HashMap<u16, u16>,
    pub(crate) folder_motion: crate::smooth::Folds<(Option<u16>, u16)>,
    pub automation_owners: HashMap<u16, u16>,
    /// Song position (ticks): song playback starts here.
    pub pos: u32,
    /// The ▸ menu's Quantize song jumps (§7a): a move of the song position while the song plays waits for the next
    /// beat (1), bar (2), 2, 4 or 8 bars (3 to 5); 0 = Off. Kept for the session only (Lemon Studio's choice).
    pub jump_quantize: u8,
    /// Add key marker ▸ (§7a): the Root note radio (0 = C) and the scale last added (a place in `os_model::SCALES`,
    /// −1 Default, −2 Black notes), which the list checks. Kept for the session only (Lemon Studio's choice).
    pub key_root: u8,
    pub key_scale: i32,
    pub clipboard: Vec<Clip>,
    /// Stable source ids of the clipboard clips, so paste follows patterns and channels through renumbering.
    pub clipboard_sources: Vec<os_model::Id>,
    pub overlay: Option<Overlay>,
    pub popup: Option<Popup>,
    pub edit: Option<TextEdit>,
    pub normalize_request: Option<(usize, crate::clip_normalize::Mode, f64)>,
    /// The value box's mode last accepted: normalized (spec: ui/type-in-value.md §3).
    pub typein_norm: bool,
    /// Soloed track: its own state and the others' before the solo.
    pub solo: Option<(u16, Vec<bool>)>,
    /// Zoom tool: the view before "zoom out" (bar width, scroll x, scroll y).
    pub zoom_back: Option<(f32, f32, f32)>,
    /// Automation or audio clip under the mouse (its points / handles are drawn).
    pub hover_clip: Option<usize>,
    /// The audio clip handle under the mouse (drawn highlighted).
    pub hover_handle: Option<Handle>,
    /// The pointer is on the menu button of `hover_clip`.
    pub hover_menu: bool,
    /// Where the arrangement name sits in the title bar (its rename box opens there).
    pub arr_anchor: (f32, f32),
    /// Stretch mode (Shift+M, §9b): resizing an audio clip stretches it; while a resize runs, how many beats each
    /// audio clip's channel's whole sample lasted when it started (by the Tempo track: how many times its own length).
    pub stretch: bool,
    pub stretch_base: Vec<(u16, f64)>,
    /// The clip brush (spec: ui/playlist.md §3, issue #381): the last clip clicked or resized. New clips of its source
    /// are placed / painted as copies of it (length, window, fades, gain), not of its mute ([`place`]); picking its
    /// source in the picker keeps only its length and window ([`pick_source`]).
    pub brush: Option<Clip>,
    /// The brush showed its whole source: new clips take the source's length as it is then (a pattern that grew).
    pub brush_whole: bool,
    /// Track row pitch (vertical zoom: Alt+wheel; saved in the project's playlist view).
    pub row_h: f32,
    /// Last header click (track, time) for double-click rename.
    pub last_header: Option<(u16, std::time::Instant)>,
    /// Last left click on an audio clip (clip, time): a second one soon after opens its sampler.
    pub last_clip: Option<(usize, std::time::Instant)>,
    /// Last left click in the ruler: a second one soon after clears the time selection.
    pub last_ruler: Option<crate::timeline_range::RulerClick>,
    /// The range drawn in this editing session, scoped to its arrangement.
    consolidation_range: Option<(u16, (u32, u32))>,
    /// Waveform cache by sample path (`None` = could not be loaded).
    pub waves: RefCell<HashMap<String, Option<Rc<Wave>>>>,
    /// Tones of the same samples for colourful waveforms, analysed when first needed (`tones`).
    pub tones: RefCell<HashMap<String, Option<Rc<os_dsp::tone::Tones>>>>,
    /// A project is loading and its files decode off the UI thread: waveforms wait (spec: ui/project-loading.md).
    pub wave_wait: bool,
    /// Performance mode's launched clips (spec: ui/performance-mode.md).
    pub perform: crate::perform::Perform,
    /// Performance mode's progress displays on the zone's clips and in the track headers, and whether Ctrl+click
    /// triggers a +Scene instead of a Scene (spec: ui/performance-mode.md §3, §3a).
    pub perf_clip_progress: bool,
    pub perf_track_progress: bool,
    pub perf_plus_scene: bool,
    /// A Performance mode MIDI note's velocity picks the slot's sub-clip (§3a).
    pub perf_velocity_subclips: bool,
    wave_jobs: RefCell<wave_cache::Jobs>,
}

/// Change icon... (Lemon Studio's design, spec: ui/plugin-window.md "Change icon"): the icons a channel or an effect slot
/// can show, by name.
pub const ICONS: &[(&str, crate::icons::Icon)] = {
    use crate::icons::Icon::*;
    &[
        ("Drum", Kick),
        ("Keys", PianoRoll),
        ("Microphone", Mic),
        ("Wave", Wave),
        ("Note", Note),
        ("Speaker", Speaker),
        ("Metronome", Metronome),
        ("Star", Star),
        ("Plug", Plug),
        ("Slice", Slice),
        ("Touch", Touch),
        ("Blend", Blend),
        ("Envelope", Envelope),
        ("Repeat", Repeat),
    ]
};

/// The icon numbers of a project file (a channel's event 155, a mixer track's event 95) whose pictures [`ICONS`] has,
/// and the icon each opens as (Lemon Studio's design, spec: ui/plugin-window.md "Change icon", the pictures in
/// flp/events/mixer.md "Icon numbers"): a snare drum or a drum kit the drum, the piano keys the keys, the microphone,
/// the waveform the wave, the note, a speaker (with a plug or without) the speaker, the jack cable the plug. Other
/// numbers open with no icon.
pub const FLP_ICONS: &[(u32, crate::icons::Icon)] = {
    use crate::icons::Icon::*;
    &[(4, Kick), (80, Kick), (71, PianoRoll), (30, Mic), (75, Wave), (70, Note), (27, Speaker), (29, Speaker), (31, Plug)]
};

/// The icon a project file's icon number opens as ([`FLP_ICONS`]), if it has one.
pub fn flp_icon(n: u32) -> Option<crate::icons::Icon> {
    FLP_ICONS.iter().find(|&&(k, _)| k == n).map(|&(_, i)| i)
}

pub use os_session::edit::playlist::IconOwner;

/// Icon keys from here up to `plugins::FX_KEY` are mixer tracks: `TRACK_ICON_KEY + track` (no rack has that many rows).
pub const TRACK_ICON_KEY: usize = 1 << 23;

/// The owner of an icon `key`: a rack row, a mixer track (`TRACK_ICON_KEY + track`) or an `fx_key`.
fn icon_owner(p: &os_model::Project, key: usize) -> Option<IconOwner> {
    match crate::plugins::fx_of(key) {
        Some((t, k)) => Some(IconOwner::Slot(t, k)),
        None if key >= TRACK_ICON_KEY => Some(IconOwner::Track((key - TRACK_ICON_KEY) as u16)),
        None => p.channels.get(key).map(|c| IconOwner::Channel(c.id.0)),
    }
}

/// The icon `owner` shows: the project's, kept by name.
pub fn icon_of(p: &os_model::Project, owner: IconOwner) -> Option<crate::icons::Icon> {
    let icon = os_session::edit::playlist::icon_of(p, owner)?;
    let name = os_session::icon::ICONS.iter().find(|(_, i)| *i == icon)?.0;
    ICONS.iter().find(|(n, _)| *n == name).map(|&(_, i)| i)
}

/// Sets (`None`: clears) the icon `owner` shows.
pub fn put_icon(s: &mut State, owner: IconOwner, icon: Option<crate::icons::Icon>) {
    let name = icon.and_then(|i| ICONS.iter().find(|(_, x)| *x == i)).map(|&(n, _)| n);
    let icon = name.and_then(|n| os_session::icon::ICONS.iter().find(|(x, _)| *x == n)).map(|&(_, i)| i);
    os_session::edit::playlist::put_icon(&mut s.session, owner, icon);
}

/// Every icon the project shows, by owner.
#[cfg(test)]
pub(crate) fn icons(p: &os_model::Project) -> HashMap<IconOwner, crate::icons::Icon> {
    let channels = p.channels.iter().map(|c| IconOwner::Channel(c.id.0));
    let mixer = p.mixer.iter().flat_map(|m| std::iter::once(IconOwner::Track(m.index)).chain((0..m.slots.len() as u8).map(|k| IconOwner::Slot(m.index, k))));
    channels.chain(mixer).filter_map(|o| Some((o, icon_of(p, o)?))).collect()
}

/// The icon chosen for `key` (a rack row, a mixer track's `TRACK_ICON_KEY + track` or an `fx_key`), if any.
pub fn window_icon(p: &os_model::Project, key: usize) -> Option<crate::icons::Icon> {
    icon_of(p, icon_owner(p, key)?)
}

/// Change icon... ▸: None, then [`ICONS`], the current one ticked; each sets the icon of `key` (a rack row, a mixer
/// track's `TRACK_ICON_KEY + track` or an `fx_key`).
pub fn icon_items(s: &State, key: usize) -> Vec<PItem> {
    // A container's member: its own icon, saved with the container (`crate::container::Member::icon`).
    let cur = match crate::container::of_key(s, key) {
        Some((t, k, id)) => crate::container::member(s, t, k, id).and_then(|m| m.icon),
        None => window_icon(&s.project, key),
    };
    let mut v = vec![PItem::new("None", Cmd::SetIcon(key, None)).mark(Mark::Check(cur.is_none()))];
    v.extend(ICONS.iter().enumerate().map(|(i, &(name, icon))| PItem::new(name, Cmd::SetIcon(key, Some(i))).mark(Mark::Check(cur == Some(icon)))));
    v
}

/// Sets (or with `None` clears) the icon of `key`, one undo step. A channel or a mixer track shows one icon: this one
/// takes the place of its instrument picture (`crate::channel_icons`).
fn set_icon(s: &mut State, key: usize, icon: Option<usize>) {
    if let Some((t, k, id)) = crate::container::of_key(s, key) {
        let icon = icon.and_then(|i| ICONS.get(i)).map(|&(_, i)| i);
        crate::container::edit_own(s, t, k, id, crate::container::ICON, |m| m.icon = icon);
        return;
    }
    let Some(owner) = icon_owner(&s.project, key) else { return };
    let icon = icon.and_then(|i| ICONS.get(i)).map(|&(_, i)| i);
    let (track, picture) = match owner {
        IconOwner::Channel(_) => (s.project.channels[key].mixer_track, Some(crate::channel_icons::Target::Channel(key))),
        IconOwner::Track(t) => (t, Some(crate::channel_icons::Target::Mixer(t))),
        IconOwner::Slot(t, _) => (t, None),
    };
    if crate::mixer::locked(s, track) {
        s.message = Some(crate::mixer::LOCK_MESSAGE.into());
        return;
    }
    let region = match picture {
        Some(crate::channel_icons::Target::Channel(row)) => crate::control::command::Region::Channel(row),
        _ => crate::control::command::Region::Track(track),
    };
    crate::control::edit(s, crate::channel_icons::CHANGE, region, |s| {
        if let Some(target) = picture {
            crate::channel_icons::drop_picture(s, target);
        }
        put_icon(s, owner, icon);
    });
}

impl Default for PlaylistState {
    fn default() -> Self {
        PlaylistState {
            compound_brush: None,
            compound_editor: None,
            arranger_pending: None,
            arranger_focus:None,
            attached: None,
            inspector_layouts: Default::default(),
            placement_edge: None,
            placed: false,
            plays: Plays::AsItWas,
            last_setting: None,
            placement_room: None,
            warp: None,
            warp_loading: None,
            vocal:Default::default(),
            tool_changed: None,
            controls: Default::default(),
            original_values: HashMap::new(),
            after_wave: None,
            tool: PlTool::Paint,
            snap: EditorSnap::Main,
            source: None,
            picker_visible: crate::settings_file::flag("playlist_picker",false),
            picker_ui: Default::default(),
            picker: PickKind::Pattern,
            pick_scroll: 0.0,
            pick_rows: [PICK_ROW; 3],
            sel: Vec::new(),
            header_selection:Vec::new(),header_anchor:None,drop_folder:None,
            track: 0,
            selected_points: None,
            automation_last: HashMap::new(),
            sampler_rows: HashMap::new(),
            automation_views: HashMap::new(),
            folder_motion: Default::default(),
            automation_owners: HashMap::new(),
            pos: 0,
            jump_quantize: 0,
            key_root: 0,
            key_scale: -2,
            clipboard: Vec::new(),
            clipboard_sources: Vec::new(),
            overlay: None,
            popup: None,
            edit: None,
            normalize_request: None,
            typein_norm: false,
            solo: None,
            zoom_back: None,
            hover_clip: None,
            hover_handle: None,
            hover_menu: false,
            arr_anchor: (300.0, 90.0),
            stretch: false,
            stretch_base: Vec::new(),
            brush: None,
            brush_whole: false,
            row_h: ROW_H,
            last_header: None,
            rename_focus: RenameFocus::default(),
            last_clip: None,
            scoring: Default::default(),
            visuals: Default::default(),
            last_ruler: None,
            consolidation_range: None,
            waves: RefCell::new(HashMap::new()),
            tones: RefCell::new(HashMap::new()),
            wave_wait: false,
            perform: crate::perform::Perform::default(),
            perf_clip_progress: true,
            perf_track_progress: false,
            perf_plus_scene: false,
            perf_velocity_subclips: true,
            wave_jobs: Default::default(),
        }
    }
}

impl PlaylistState {
    pub(crate) fn remember_edge_placement(&mut self, edge: Option<PlacementEdge>, first: usize) {
        let Some(edge) = edge else { return };
        let first = self.placement_edge.filter(|(earlier, _)| *earlier == edge)
            .map_or(first, |(_, earlier)| earlier.min(first));
        self.placement_edge = Some((edge, first));
    }

    /// Forget everything tied to the previous project (keeps tool, snap and the picker's item sizes; the track height
    /// comes with the project, `load_view`).
    pub fn reset(&mut self) {
        let (tool, snap, pick_rows) = (self.tool, self.snap, self.pick_rows);
        *self = PlaylistState { tool, snap, pick_rows, ..PlaylistState::default() };
    }

    /// The shown picker list's item pitch.
    pub fn pick_row(&self) -> f32 {
        self.pick_rows[self.picker as usize]
    }

    /// The waveform of a sample path (loaded and summarised once).
    pub fn wave(&self, path: &str) -> Option<Rc<Wave>> {
        if let Some(w) = self.waves.borrow().get(path) {
            return w.clone();
        }
        if self.wave_wait {
            return None;
        }
        self.wave_now(path)
    }

    /// `wave` for a sound that is being brought in: the others wait until the song is loaded, this one does not. It was
    /// refused as unreadable, for as long as a template took to load its plug-ins. What could not be read before is tried
    /// again: its disk may be back.
    pub fn wave_now(&self, path: &str) -> Option<Rc<Wave>> {
        if let Some(Some(w)) = self.waves.borrow().get(path) {
            return Some(w.clone());
        }
        // The decode is shared with the sampler playing the file (decoded once, while the project loaded).
        let file = crate::plugins::resolve_sample(path);
        let w = os_engine::sample::load_shared(std::path::Path::new(&file)).ok()
            .map(|s| Rc::new(Wave::from_sample(&s)));
        self.waves.borrow_mut().insert(path.to_string(), w.clone());
        w
    }

    /// The tones of a sample path, block by block (spec: ui/settings-choices.md "Display: Colorful waveforms
    /// (2026-10-16)"): analysed once, the first time a waveform is drawn in colour, and kept with the peaks.
    pub fn tones(&self, path: &str) -> Option<Rc<os_dsp::tone::Tones>> {
        if let Some(t) = self.tones.borrow().get(path) {
            return t.clone();
        }
        if self.wave_wait {
            return None;
        }
        self.wave_jobs.borrow_mut().request(path, wave_cache::Kind::Tones);
        None
    }
}

// ---------------------------------------------------------------------------------------------------------
// Geometry

/// Height of a member row of a collapsed group: a thin strip showing its clips as bars (§6a).
pub const STRIP_H: f32 = 6.0;

/// Track positions in content pixels. A collapsing folder's rows keep their
/// expanded layout for painting while the visible height shrinks to zero.
#[derive(Debug, Clone, PartialEq)]
pub struct Rows {
    top: Vec<f32>,
    base:Vec<f32>,
    heights:Vec<f32>,
    revealed: Vec<f32>,
    pub order:Vec<u16>,
    rank:Vec<u16>,
    pub row_h: f32,
    pub count: u16,
    pub can_add: bool,
    /// What a row leaves free under its clips.
    gap: f32,
}

/// The Playlist stays on its tracks when its window grows or tracks go. Otherwise it would stand scrolled past them,
/// with no scroll bar to come back by. Returns whether it moved.
pub(crate) fn keep_rows_in_view(s: &mut State) -> bool {
    let own = crate::app::Win::Playlist;
    let here = s.native_view.map_or_else(
        || s.shown(own) && !s.native_detached.contains(&own) && !s.is_detached(own),
        |view| view == own);
    if !here || s.playlist_scroll.1 <= 0.0 { return false; }
    let Some(grid) = crate::views::playlist::grid_of(s) else { return false };
    let end = (Rows::new(s).scroll_height() - grid.h).max(0.0);
    let past = s.playlist_scroll.1 > end;
    if past { s.playlist_scroll.1 = end; }
    past
}

/// Include content created by all placement paths, even before a live take becomes a clip.
pub fn track_count(s: &State) -> u16 {
    let Some(arr) = s.project.arrangement() else { return if s.studio { 0 } else { TRACKS } };
    let count = match arr.visible_tracks {
        Some(count) => count,
        // A song that counts no tracks has them all: the Studio skin shows those in use.
        None if s.studio => used_tracks(arr),
        None => return TRACKS,
    };
    let last = arr.clips.iter().map(|clip| clip.track)
        .chain(s.project.instrument_lanes.iter().filter(|lane| lane.1 == arr.number).map(|lane| lane.2))
        .chain(s.mixer.recording.live.iter().map(|take| take.row)).max();
    count.max(last.map_or(0, |row| row.saturating_add(1))).min(TRACKS)
}

/// The tracks up to the last one that was named, coloured, grouped, bound to a channel or otherwise set.
fn used_tracks(arr: &Arrangement) -> u16 {
    let set = |t: &PlaylistTrack| t.name.is_some() || t.color.is_some() || t.folder || t.grouped || t.locked || t.attached_mixer.is_some()
        || t.comp.is_some() || t.frozen.is_some() || !t.enabled;
    arr.tracks.iter().rposition(set).map_or(0, |i| i as u16 + 1)
}

pub(crate) fn reveal_track(s: &mut State, row: u16) {
    if let Some(count) = s.project.arrangement_mut().and_then(|arr| arr.visible_tracks.as_mut()) {
        *count = (*count).max(row.saturating_add(1)).min(TRACKS);
    }
}

impl Rows {
    pub fn new(s: &State) -> Rows {
        let tracks = s.project.arrangement().map(|a| a.tracks.as_slice()).unwrap_or(&[]);
        // On the drawing grid, so tops and heights add up exactly (`PGeom::xs64`).
        let row_h = snap(f64::from((if s.vintage_2005 { s.playlist.row_h / 3.0 } else { s.playlist.row_h }).clamp(ROW_MIN, ROW_MAX)));
        let zoom = row_zoom(s);
        let mut base=Vec::with_capacity(usize::from(TRACKS));
        let mut top = Vec::with_capacity(usize::from(TRACKS) + 1);
        // Only automation projected onto another lane can hide a populated row.
        let mut projected = [false; TRACKS as usize];
        let mut local = [false; TRACKS as usize];
        if !s.playlist.automation_owners.is_empty() {
            for clip in clips(s) {
                let row = usize::from(clip.track);
                if row >= local.len() { continue; }
                if !clip.independent_automation && matches!(clip.source, ClipSource::Channel(ch) if s.playlist.automation_owners.get(&ch).is_some_and(|&owner|owner!=clip.track)){
                    projected[row]=true;
                } else {
                    local[row]=true;
                }
            }
        }
        let count = track_count(s);
        let projection = crate::attached_mixer::active(s).then(|| crate::attached_mixer::projection(s));
        let mirrored: Option<HashSet<u16>> = projection.as_ref().filter(|_| crate::attached_mixer::mirror_structure(s))
            .map(|p| p.order[..p.lane_count].iter().copied().collect());
        let mut revealed = Vec::new();
        let (mut y, mut openness) = (0., 1.);
        let arrangement = s.project.current_arrangement;
        let mut recording = [false; TRACKS as usize];
        if s.rec.audio && s.mixer.recording.waves.first().is_some_and(|wave| wave.frames_per_tick > 0.0)
            && crate::workspace_visibility::shown(crate::recording_wave::ENLARGE) {
            for lane in &s.mixer.recording.live {
                if let Some(active) = recording.get_mut(usize::from(lane.row)) { *active = true; }
            }
        }
        for t in 0..usize::from(TRACKS) {
            top.push(y);
            let tr = tracks.get(t);
            let height = tr.and_then(|t| t.height).filter(|h| h.is_finite())
                .map_or(row_h, |h| snap(f64::from((h * zoom).clamp(ROW_MIN, 600.0))));
            base.push(height);
            let grouped = t > 0 && tr.is_some_and(|x| x.grouped);
            if !grouped {
                let open = !tr.is_some_and(|track| track.collapsed);
                openness = s.playlist.folder_motion.openness(&(arrangement, t as u16), open);
            }
            if mirrored.as_ref().map_or(t >= usize::from(count), |rows| !rows.contains(&(t as u16))) || (projected[t] && !local[t]) || (grouped && openness == 0.) {
                continue;
            }
            let extra = if crate::warp::expanded(s, t as u16) {
                crate::warp::EXTRA
            } else if crate::vocal::expanded(s, t as u16) {
                s.playlist.vocal.size.extra(s, height)
            } else { 0. };
            // Display-only space for the take. Keep the saved height and the resize baseline intact.
            let recording_extra = if recording[t] { (height * 0.35).round().clamp(10.0, 24.0) } else { 0.0 };
            let full = height + extra + recording_extra;
            if grouped && openness < 1. {
                if revealed.is_empty() { revealed.resize(usize::from(TRACKS), 0.); }
                revealed[t] = full;
                y += snap(f64::from(full * openness));
            } else {
                y += full;
            }
        }
        top.push(y);
        let heights:Vec<_>=top.windows(2).map(|p|p[1]-p[0]).collect();
        let order=projection.map_or_else(|| (0..TRACKS).collect(), |p| p.order.clone());
        let mut rank=vec![0;TRACKS as usize];let mut y=0.;
        for (i,&row) in order.iter().enumerate(){rank[row as usize]=i as u16;top[i]=y;y+=heights[row as usize];}
        top[TRACKS as usize]=y;
        let can_add = mirrored.as_ref().map_or(count < TRACKS, |rows| rows.len() < usize::from(TRACKS));
        Rows { top,base,heights,revealed,order,rank,row_h,count,can_add,gap:if s.studio { 1.5 } else { 3.0 } }
    }

    /// The height of row `t` without what is opened under it.
    pub fn base_height(&self,t:u16)->f32{self.base[usize::from(t.min(TRACKS-1))]}
    /// A clip's height: its row less the gap under it.
    pub fn clip_h_for(&self,t:u16)->f32{(self.base_height(t)-self.gap).max(1.)}
    pub fn clip_h(&self) -> f32 {
        self.row_h - self.gap
    }

    pub fn top(&self, t: u16) -> f32 {
        self.top[if t>=TRACKS{TRACKS as usize}else{self.rank[t as usize] as usize}]
    }

    pub fn height(&self, t: u16) -> f32 {
        let i = usize::from(t.min(TRACKS - 1));
        self.heights[i]
    }

    pub(crate) fn folding(&self, t: u16) -> bool {
        self.revealed.get(usize::from(t)).is_some_and(|height| *height > 0.)
    }

    pub(crate) fn expanded_height(&self, t: u16) -> f32 {
        if self.folding(t) { self.revealed[usize::from(t)] } else { self.height(t) }
    }

    /// A collapsed group's member has no visible height.
    pub fn strip(&self, t: u16) -> bool {
        self.height(t) < 0.5
    }

    /// The track at content height `y`.
    pub fn at(&self, y: f32) -> u16 {
        if y >= self.total() { return self.count.min(TRACKS - 1); }
        self.order[self.top.partition_point(|&v| v <= y).saturating_sub(1).min(usize::from(TRACKS) - 1)]
    }

    pub fn rank(&self,row:u16)->u16{self.rank[row.min(TRACKS-1) as usize]}
    pub fn row(&self,index:i32)->u16{self.order[index.clamp(0,i32::from(TRACKS)-1) as usize]}
    pub fn between(&self,row:u16,a:u16,b:u16)->bool{let (a,b)=(self.rank(a),self.rank(b));(a.min(b)..=a.max(b)).contains(&self.rank(row))}
    pub fn scroll_height(&self) -> f32 { self.total() + if self.can_add { 30. } else { 0. } }
    pub fn total(&self) -> f32 {
        self.top[usize::from(TRACKS)]
    }
}

/// Mapping between grid pixels and ticks / tracks for one frame.
#[derive(Debug, Clone)]
pub struct PGeom {
    pub grid: Rect,
    viewport: Rect,
    smooth: bool,
    /// Pixels per tick.
    pub ppt: f32,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub ppq: u32,
    pub bar_w: f32,
    pub(crate) meters: Vec<MeterRegion>,
    swing: i8,
    pub rows: std::rc::Rc<Rows>,
    fine_grid: bool,
    automation_ids: HashSet<u16>,
    vintage: bool,
    pub(crate) graphite: bool,
    pub automation_views: HashMap<u16, u16>,
    pub automation_owners: HashMap<u16, u16>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MeterRegion {
    pub tick: u32,
    pub bar: u32,
    pub beat: u32,
    pub index: u32,
}

impl MeterRegion {
    fn snap_ticks(self, snap: Snap, ppt: f32, ppq: u32) -> u32 {
        match snap {
            Snap::Bar => self.bar,
            Snap::Line | Snap::Cell if self.beat as f32 * ppt < 6.0 => self.bar,
            // Steps and custom divisions are fractions of a quarter note, not of the meter's beat.
            Snap::Custom(..) | Snap::SixthStep | Snap::QuarterStep | Snap::ThirdStep | Snap::HalfStep | Snap::Step =>
                snap.ticks(ppq, self.beat as f32 * ppt * 4.0),
            _ => snap.ticks(self.beat, self.beat as f32 * ppt * 4.0),
        }
    }
}

/// `v` on the grid of 1/256 px that scrolled positions are drawn at (`PGeom::xs`).
pub fn snap64(v: f64) -> f64 {
    (v * 256.0 + 0.5).floor() / 256.0
}

/// [`snap64`] as a drawing coordinate.
pub fn snap(v: f64) -> f32 {
    snap64(v) as f32
}

impl PGeom {
    pub fn new(s: &State, grid: Rect) -> PGeom {
        let ppq = u32::from(s.project.ppq.max(4));
        let bar_w = s.playlist_bar_w;
        let rows = std::rc::Rc::new(Rows::new(s));
        let mut owners=s.playlist.automation_owners.clone();
        for c in clips(s) {
            if let ClipSource::Channel(ch)=c.source {
                if !c.independent_automation && s.project.automation(ch).is_some() && clips(s).iter().any(|other|other.track==c.track && source_kind(s,other.source)!=PickKind::Automation) {
                    owners.entry(ch).or_insert(c.track);
                }
            }
        }
        let fine_grid = crate::playlist_grid::enabled();
        let marks = markers(s);
        let mut meters: Vec<MeterRegion> = Vec::new();
        for (tick, bar, (_, denominator)) in s.project.marker_bars(marks) {
            let beat = if tick == 0 && !marks.iter().any(|m| m.position == 0 && m.kind == TimeMarker::SIGNATURE) {
                s.project.beat_ticks()
            } else {
                (ppq * 4 / u32::from(denominator.max(1))).max(1)
            };
            let index = meters.last().map_or(0, |prev| prev.index.saturating_add((tick - prev.tick).div_ceil(prev.bar)));
            meters.push(MeterRegion { tick, bar, beat, index });
        }
        PGeom { grid, swing:s.global_snap.swing, viewport: grid.intersect(&s.work_rect()), smooth: s.ml_smooth, ppt: bar_w / (ppq * 4) as f32, scroll_x: s.playlist_scroll.0, scroll_y: s.playlist_scroll.1, ppq, bar_w, meters, rows, fine_grid, vintage: s.vintage_2005,
            automation_ids: s.project.automations.iter().map(|a| a.channel).collect(),
            graphite: s.graphite, automation_views: s.playlist.automation_views.clone(), automation_owners: owners }
    }

    pub(crate) fn mixed_meter(&self) -> bool {
        self.meters.len() != 1 || self.meters[0].bar != self.ppq * 4 || self.meters[0].beat != self.ppq
    }

    pub(crate) fn meter_at(&self, tick: u32) -> (MeterRegion, u32) {
        let i = self.meters.partition_point(|m| m.tick <= tick).saturating_sub(1);
        (self.meters[i], self.meters.get(i + 1).map_or(u32::MAX, |m| m.tick))
    }

    pub(crate) fn bar_index(&self, tick: u32) -> u32 {
        let (meter, _) = self.meter_at(tick);
        meter.index + (tick - meter.tick) / meter.bar
    }

    pub(crate) fn snap_unit(&self, snap: Snap, tick: u32) -> u32 {
        if matches!(snap,Snap::Custom(..)) {return snap.ticks(self.ppq, self.bar_w);}
        self.meter_at(tick).0.snap_ticks(snap, self.ppt, self.ppq)
    }

    pub(crate) fn detail(&self,snap:Snap,meter:MeterRegion)->Option<crate::detailed_grid::Grid>{
        crate::detailed_grid::Grid::new(snap,self.swing,meter.tick,self.ppq,self.snap_unit(snap,meter.tick))
    }

    fn snap_tick(&self, snap: Snap, tick: f64, down: bool) -> u32 {
        let (meter, next) = self.meter_at(tick as u32);
        if let Some(grid)=self.detail(snap,meter){
            let t=grid.snap(tick,down).min(next);
            return if !down && f64::from(next)-tick < (tick-f64::from(t)).abs() {next} else {t};
        }
        let unit = meter.snap_ticks(snap, self.ppt, self.ppq);
        let steps = (tick - f64::from(meter.tick)) / f64::from(unit);
        let steps = if down { steps.floor() } else { steps.round() };
        let t = meter.tick.saturating_add((steps as u32).saturating_mul(unit)).min(next);
        // A signature change may cut the last unit short: its line counts as one of the grid's.
        if !down && f64::from(next) - tick <= (tick - f64::from(t)).abs() { next } else { t }
    }

    /// Screen x of content x `px` (pixels from the song start), exact on the 1/256 px grid. Every position the
    /// playlist draws is such a point plus a fixed offset, computed in f64: a scroll by whole device pixels then moves
    /// every shape by exactly that much, so moving the drawn pixels (`App::playlist_scrolled`) equals a repaint.
    pub fn xs64(&self, px: f64) -> f64 {
        snap64(f64::from(self.grid.x) - f64::from(self.scroll_x) + px)
    }

    pub fn xs(&self, px: f64) -> f32 {
        self.xs64(px) as f32
    }

    /// Screen x of `tick`, unrounded to f32 (see [`PGeom::xs64`]).
    pub fn x64(&self, tick: f64) -> f64 {
        self.xs64(tick * f64::from(self.ppt))
    }

    pub fn x_of(&self, tick: f32) -> f32 {
        self.x64(f64::from(tick)) as f32
    }

    pub fn tick_at(&self, x: f32) -> f32 {
        (x - self.grid.x + self.scroll_x) / self.ppt
    }

    pub fn y_of(&self, track: u16) -> f32 {
        snap(f64::from(self.grid.y) - f64::from(self.scroll_y) + f64::from(self.rows.top(track)))
    }

    pub fn track_at(&self, y: f32) -> u16 {
        self.rows.at(y - self.grid.y + self.scroll_y)
    }

    pub fn automation_overlay_row(&self, clip: &Clip) -> Option<u16> {
        if clip.independent_automation {
            return None;
        }
        self.automation_views.iter().find_map(|(&row, &ch)| {
            (clip.source == ClipSource::Channel(ch)).then_some(row)
        })
    }

    pub(crate) fn displayed_track(&self, clip: &Clip) -> Option<u16> {
        if let Some(row) = self.automation_overlay_row(clip) {
            Some(row)
        } else if !clip.independent_automation && matches!(clip.source, ClipSource::Channel(ch) if self.automation_owners.contains_key(&ch)) {
            None
        } else {
            Some(clip.track)
        }
    }

    pub(crate) fn full_row_clip(&self, clip: &Clip) -> bool {
        self.graphite || !matches!(clip.source, ClipSource::Channel(id) if self.automation_ids.contains(&id))
    }

    /// The Fine grid reserves the separator stroke at presentation time.
    pub fn clip_rect(&self, c: &Clip) -> Rect {
        let mut rect = self.full_clip_rect(c);
        if let Some(track) = self.displayed_track(c).filter(|track| self.rows.folding(*track)) {
            rect.h = rect.h.min(self.rows.height(track));
        }
        rect
    }

    fn full_clip_rect(&self, c: &Clip) -> Rect {
        let Some(track) = self.displayed_track(c) else {
            return Rect::new(-100000.0, -100000.0, 0.0, 0.0);
        };
        let x = self.x64(f64::from(c.position));
        let w = ((self.x64(f64::from(c.position) + f64::from(c.length)) - x) as f32).max(3.0);
        let x = x as f32;
        if self.rows.strip(track) {
            return Rect::new(x, -100000., 0., 0.);
        }
        let h = if self.graphite || (self.fine_grid && self.full_row_clip(c)) {
            self.rows.base_height(track)
        } else if self.vintage && matches!(c.source, ClipSource::Channel(_)) && self.full_row_clip(c) {
            (self.rows.base_height(track) - 1.).max(1.)
        } else {
            self.rows.clip_h_for(track)
        };
        Rect::new(x, self.y_of(track), w, h)
    }

    /// `clip_rect` for drawing: an edge further than 2048 px outside the grid is pulled in to that distance, so every
    /// drawn position stays small and exact on the drawing grid (`PGeom::xs64`); nothing drawn from an edge reaches
    /// that far. Also the clip's left edge in f64, where the content is measured from.
    pub fn clip_draw_rect(&self, c: &Clip) -> (Rect, f64) {
        const FAR: f64 = 2048.0;
        let r = self.full_clip_rect(c);
        let x = self.x64(f64::from(c.position));
        let x0 = x.max(f64::from(self.grid.x) - FAR);
        let x1 = (x + f64::from(r.w)).min(f64::from(self.grid.right()) + FAR);
        (Rect::new(x0 as f32, r.y, (x1 - x0).max(0.0) as f32, r.h), x)
    }

    /// The body of a clip below its title strip (automation curves, notes, waveforms).
    pub fn body(&self, c: &Clip) -> Rect {
        let r = self.full_clip_rect(c);
        Rect::new(r.x, r.y + TITLE_H, r.w, (r.h - TITLE_H - 1.0).max(1.0))
    }
}

// ---------------------------------------------------------------------------------------------------------
// Model helpers

/// The arrangement being edited, created (with FL's 500 default tracks) when the project has none.
pub fn arr_mut(s: &mut State) -> &mut Arrangement {
    if s.project.arrangements.is_empty() {
        s.project.arrangements.push(os_flp::project::default_arrangement());
    }
    let a = s.project.arrangement_mut().expect("not empty");
    while a.tracks.len() < usize::from(TRACKS) {
        let n = a.tracks.len() as u32 + 1;
        a.tracks.push(PlaylistTrack::new(n));
    }
    a
}

pub fn clips(s: &State) -> &[Clip] {
    s.project.arrangement().map(|a| a.clips.as_slice()).unwrap_or(&[])
}

pub(crate) fn selected_midi_session(s: &State) -> Option<usize> {
    let active = clips(s);
    let mut selected = s.playlist.sel.iter().copied().filter(|&i| {
        active.get(i).is_some_and(|clip| matches!(clip.source, ClipSource::Pattern(_)))
    });
    let first = selected.next()?;
    selected.next()?;
    Some(first)
}

pub fn markers(s: &State) -> &[TimeMarker] {
    s.project.arrangement().map(|a| a.markers.as_slice()).unwrap_or(&[])
}

// ---------------------------------------------------------------------------------------------------------
// Time markers (§7a)

/// Adds a marker among the others, which stay in position order as FL saves them (spec: flp/events/playlist.md
/// "Marker kinds"); returns its index.
pub fn add_marker(s: &mut State, m: TimeMarker) -> usize {
    sort_markers(s);
    let list = &mut arr_mut(s).markers;
    let i = list.partition_point(|o| o.position <= m.position);
    list.insert(i, m);
    s.piano.dirty = true;
    i
}

/// Puts the markers in position order (markers on one tick keep theirs).
pub fn sort_markers(s: &mut State) {
    if let Some(a) = s.project.arrangement_mut() {
        a.markers.sort_by_key(|m| m.position);
    }
}

/// The Start marker's tick, the later one of two (§7a; spec: audio/transport.md "Time markers in SONG mode").
pub fn start_marker(s: &State) -> Option<u32> {
    markers(s).iter().filter(|m| m.kind == TimeMarker::START).map(|m| m.position).max()
}

/// Place loop (§7a): a Loop marker named with one space at `tick`; one already there goes instead.
fn place_loop(s: &mut State, tick: u32) {
    let list = &mut arr_mut(s).markers;
    let before = list.len();
    list.retain(|m| !(m.kind == TimeMarker::LOOP && m.position == tick));
    if list.len() == before {
        add_marker(s, TimeMarker { kind: TimeMarker::LOOP, ..TimeMarker::new(tick, " ") });
    }
    s.piano.dirty = true;
}

/// Add one every `n` bars (§7a): "<base> #1", "<base> #2" … every `n` bars from the time selection's start until its
/// end, over the whole song without one (OS).
fn add_every(s: &mut State, n: u32, base: &str) {
    let end = clips(s).iter().map(|c| c.end()).max().unwrap_or(0);
    let (a, b) = s.project.playlist_loop.unwrap_or((0, end));
    let step = (bar(s) * n).max(1);
    for (k, t) in (a..b).step_by(step as usize).enumerate() {
        add_marker(s, TimeMarker::new(t, &format!("{base} #{}", k + 1)));
    }
}

/// Move content right / left (§7a): marker `i`'s section (from it to the next marker) trades places with the section
/// after it (to the marker after that, or the song's end), or with the one before it (from the previous marker). The
/// clips that start in the two sections move, automation clips too, and so do the markers at their starts. False
/// when there is no section to trade with.
pub fn move_content(s: &mut State, i: usize, right: bool) -> bool {
    let Some(here) = markers(s).get(i).map(|m| m.position) else { return false };
    let mut cuts: Vec<u32> = markers(s).iter().map(|m| m.position).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let end = clips(s).iter().map(|c| c.end()).max().unwrap_or(0);
    let k = cuts.partition_point(|&p| p < here);
    // Where the section from cut j ends: the next cut, else the song's end.
    let after = |j: usize| cuts.get(j + 1).copied().unwrap_or(end);
    let (a, b, c) = if right {
        let Some(&b) = cuts.get(k + 1) else { return false };
        (here, b, after(k + 1))
    } else {
        let Some(&a) = k.checked_sub(1).and_then(|j| cuts.get(j)) else { return false };
        (a, here, after(k))
    };
    if !(a < b && b < c) {
        return false;
    }
    let (first, second) = (b - a, c - b);
    let to = |t: u32| match t {
        _ if t >= a && t < b => Some(t + second),
        _ if t >= b && t < c => Some(t - first),
        _ => None,
    };
    let arr = arr_mut(s);
    for cl in &mut arr.clips {
        if let Some(t) = to(cl.position) {
            cl.position = t;
        }
    }
    for m in &mut arr.markers {
        if let Some(t) = to(m.position) {
            m.position = t;
        }
    }
    sort_markers(s);
    s.piano.dirty = true;
    true
}

/// The group track leading track `t`'s group (§6a): the nearest ungrouped track above a grouped track.
pub fn group_track(s: &State, t: u16) -> Option<u16> {
    if t == 0 || !track_info(s, t).is_some_and(|x| x.grouped) {
        return None;
    }
    (0..t).rev().find(|&k| !track_info(s, k).is_some_and(|x| x.grouped))
}

/// Track `t` leads a group: it is not grouped and the track below it is.
pub fn is_group_track(s: &State, t: u16) -> bool {
    track_info(s,t).is_some_and(|x|x.folder) || (!track_info(s, t).is_some_and(|x| x.grouped) && track_info(s, t + 1).is_some_and(|x| x.grouped))
}

pub fn track_info(s: &State, t: u16) -> Option<&PlaylistTrack> {
    s.project.arrangement().and_then(|a| a.tracks.get(usize::from(t)))
}

pub fn track_on(s: &State, t: u16) -> bool {
    track_info(s, t).is_none_or(|t| t.enabled)
}

pub fn track_name_for_edit(s: &State, t: u16) -> String {
    track_info(s, t).and_then(|track| track.name.clone()).filter(|name| !name.is_empty())
        .or_else(|| crate::playlist_links::name_output(s, t).and_then(|n| crate::mixer::track(s,n)?.name.clone()))
        .unwrap_or_else(|| format!("Track {}", t + 1))
}

pub fn track_name(s: &State, t: u16) -> String {
    if !track_info(s, t).is_some_and(|row| row.grouped)
        && let Some(insert) = crate::attached_mixer::owner(s, t)
        && let Some(name) = track_info(s, t).and_then(|track| track.name.as_deref())
            .filter(|name| !name.is_empty())
            .or_else(|| crate::prefs::check(&crate::prefs::ATTACHED_NAMES).then(|| crate::attached_mixer::lane_name(s, insert)).flatten())
    {
        return format!("{insert}  {name}");
    }
    if let Some(l)=s.mixer.recording.live.iter().find(|l|l.row==t){return l.name.clone();}
    let name = track_name_for_edit(s, t);
    if track_info(s,t).is_some_and(|t|t.frozen.is_some()) {format!("{name} - FROZEN")} else if track_info(s,t).is_some_and(|t|t.comp.is_some()) {format!("{name} - COMP")}else{name}
}

/// The current clip source (the current pattern unless another was picked).
pub fn source(s: &State) -> ClipSource {
    s.playlist.source.unwrap_or(ClipSource::Pattern(s.pattern.max(1)))
}

/// The source Draw and Paint place on `track`: the one it is locked to, else the current one (`source`).
pub fn source_for(s: &State, track: u16) -> ClipSource {
    track_info(s, track).and_then(|t| t.clip_lock).unwrap_or_else(|| source(s))
}

/// TOOLS ▸ Lock all tracks to their clips (Lemon Studio's design; spec: ui/playlist.md "Locking tracks to their
/// clips"): each track of the arrangement whose clips all share one source is locked to it; a track without clips or
/// with clips of several sources is left as it is. Returns (tracks locked, tracks skipped for mixed sources).
pub fn lock_tracks(s: &mut State) -> (usize, usize) {
    let mut one: std::collections::BTreeMap<u16, Option<ClipSource>> = std::collections::BTreeMap::new();
    for c in clips(s) {
        one.entry(c.track).and_modify(|e| if *e != Some(c.source) { *e = None }).or_insert(Some(c.source));
    }
    let tracks = &mut arr_mut(s).tracks;
    let (mut locked, mut mixed) = (0, 0);
    for (t, src) in one {
        match (src, tracks.get_mut(usize::from(t))) {
            (Some(src), Some(tr)) => {
                tr.clip_lock = Some(src);
                locked += 1;
            }
            (None, Some(_)) => mixed += 1,
            _ => {}
        }
    }
    (locked, mixed)
}

/// TOOLS ▸ Unlock all tracks from their clips: clears every lock of the arrangement; returns how many there were.
pub fn unlock_tracks(s: &mut State) -> usize {
    arr_mut(s).tracks.iter_mut().filter_map(|t| t.clip_lock.take()).count()
}

fn ppq(s: &State) -> u32 {
    u32::from(s.project.ppq.max(4))
}

/// The project's bar in ticks (its time signature: `Project::bar_ticks`).
pub(crate) fn bar(s: &State) -> u32 {
    s.project.bar_ticks()
}

/// Four quarter notes: the span the playlist's zoom is counted in (`State::playlist_bar_w` is the width of this many
/// ticks, whatever the time signature), so the width of a tick does not change with it.
fn ref_bar(s: &State) -> u32 {
    ppq(s) * 4
}

/// The song's bars. The project's bar from the start; a time-signature marker of the arrangement starts bars of its
/// own length at its position (the bar it lands in is cut short there), as a pattern's marker sets the pattern's bars
/// (spec: ui/pattern-time-signature.md). Bar numbers count from 0.
#[derive(Debug, Clone)]
pub struct Bars {
    /// (first tick, bar length in ticks), ascending; the first starts at 0.
    segs: Vec<(u32, u32)>,
}

impl Bars {
    pub fn new(s: &State) -> Bars {
        let ppq = u32::from(s.project.ppq.max(1));
        let mut marks: Vec<&TimeMarker> = markers(s).iter().filter(|m| m.kind == TimeMarker::SIGNATURE && m.numerator > 0 && m.denominator > 0).collect();
        marks.sort_by_key(|m| m.position);
        let mut segs = vec![(0, s.project.bar_ticks())];
        for m in marks {
            let len = (ppq * 4 * u32::from(m.numerator) / u32::from(m.denominator)).max(1);
            match segs.last_mut() {
                Some(l) if l.0 == m.position => l.1 = len,
                _ => segs.push((m.position, len)),
            }
        }
        Bars { segs }
    }

    fn seg(&self, t: u32) -> usize {
        self.segs.partition_point(|&(st, _)| st <= t).saturating_sub(1)
    }

    /// How many bars segment `i` holds (the last one cut short counts), `None` for the open-ended last segment.
    fn count(&self, i: usize) -> Option<u32> {
        let (st, len) = self.segs[i];
        self.segs.get(i + 1).map(|n| (n.0 - st).div_ceil(len))
    }

    /// The start of the bar `t` is in.
    pub fn floor(&self, t: u32) -> u32 {
        let (st, len) = self.segs[self.seg(t)];
        st + (t - st) / len * len
    }

    /// The nearest bar line to `t` (halfway goes up).
    pub fn nearest(&self, t: f32) -> u32 {
        let t = t.max(0.0);
        let f = self.floor(t as u32);
        let i = self.seg(f);
        let (_, len) = self.segs[i];
        let next = self.segs.get(i + 1).map_or(f + len, |n| (f + len).min(n.0));
        if t - f as f32 >= (next - f) as f32 / 2.0 { next } else { f }
    }

    /// The number of the bar `t` is in.
    pub fn index(&self, t: u32) -> i32 {
        let i = self.seg(t);
        let before: u32 = (0..i).filter_map(|k| self.count(k)).sum();
        (before + (t - self.segs[i].0) / self.segs[i].1) as i32
    }

    /// The bars that overlap `t0..t1`: (number, first tick, length).
    pub fn lines(&self, t0: u32, t1: u32) -> Vec<(i32, u32, u32)> {
        let mut out = Vec::new();
        let first = self.seg(t0);
        let mut before: u32 = (0..first).filter_map(|k| self.count(k)).sum();
        for i in first..self.segs.len() {
            let (st, len) = self.segs[i];
            let end = self.segs.get(i + 1).map(|n| n.0);
            if st >= t1 {
                break;
            }
            let mut k = if i == first { (t0 - st) / len } else { 0 };
            loop {
                let at = st + k * len;
                if at >= t1 || end.is_some_and(|e| at >= e) {
                    break;
                }
                out.push(((before + k) as i32, at, end.map_or(len, |e| len.min(e - at))));
                k += 1;
            }
            before += self.count(i).unwrap_or(0);
        }
        out
    }
}

fn channel_of(s: &State, ch: u16) -> Option<&Channel> {
    s.project.channel(ch)
}

/// The rack row of the channel an audio clip plays (`None` for pattern and automation clips).
fn audio_clip_row(s: &State, c: &Clip) -> Option<usize> {
    let ClipSource::Channel(ch) = c.source else { return None };
    s.project.channels.iter().position(|x| x.index == ch && x.kind.is_sampler())
}

pub fn source_name(s: &State, src: ClipSource) -> String {
    match src {
        ClipSource::Pattern(n) => s.project.pattern(n).and_then(|p| p.name.clone()).unwrap_or_else(|| format!("Pattern {n}")),
        ClipSource::Channel(c) => channel_of(s, c).and_then(|ch| ch.name.clone()).unwrap_or_else(|| format!("Channel {}", c + 1)),
    }
}

pub fn clip_name<'a>(s: &State, clip: &'a Clip) -> std::borrow::Cow<'a, str> {
    clip.name.as_deref().map_or_else(|| source_name(s, clip.source).into(), Into::into)
}

pub fn set_audio_clip_name(s: &mut State, index: usize, text: &str) {
    let Some(clip) = clips(s).get(index) else { return };
    if !matches!(clip.source,ClipSource::Channel(_)) { return; }
    let text = text.trim();
    let name = (!text.is_empty() && text != source_name(s, clip.source)).then_some(text);
    if clip.name.as_deref() != name {
        snapshot_as(s, "Rename audio clip");
        arr_mut(s).clips[index].name = name.map(Into::into);
    }
}

pub fn set_audio_clip_color(s: &mut State, index: usize, color: Option<Rgb>) {
    let Some(clip) = clips(s).get(index) else { return };
    if source_kind(s, clip.source) == PickKind::Audio && clip.color != color {
        snapshot_as(s, "Change audio clip color");
        arr_mut(s).clips[index].color = color;
    }
}

pub fn source_color(s: &State, src: ClipSource) -> Option<Rgb> {
    match src {
        ClipSource::Pattern(n) => s.project.pattern(n).and_then(|p| p.color),
        ClipSource::Channel(c) => channel_of(s, c).and_then(|ch| ch.color),
    }
}

/// What clips sharing source `src` are (`crate::motion::key`): they flash together (spec: ui/animations.md §4.7).
pub fn source_key(src: ClipSource) -> u64 {
    crate::motion::key(match src {
        ClipSource::Pattern(n) => (0u8, n),
        ClipSource::Channel(ch) => (1u8, ch),
    })
}

/// The colour an audio or automation clip's title strip and waveform take: its channel's colour as the file stores
/// it (custom or not), else a pastel picked from the channel's name (spec: ui/playlist.md §2, "Channel-colour rule").
/// `None` for pattern clips (neutral titles).
pub fn clip_tint(s: &State, src: ClipSource) -> Option<Rgb> {
    let ClipSource::Channel(c) = src else { return None };
    let ch = channel_of(s, c)?;
    ch.color.or(ch.rack.stored_color).or_else(|| Some(pastel(ch.name.as_deref().or(ch.sample_path.as_deref()).unwrap_or(""))))
}

/// A pastel of FL's audio-clip family (one component 0x68, one 0x7e, the third between), its hue from a hash of
/// `seed` (a Lemon Studio choice for clips whose file has no colour).
pub fn pastel(seed: &str) -> Rgb {
    let h = seed.bytes().fold(2_166_136_261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16_777_619));
    let hue = (h % 360) as f32 / 60.0;
    let (lo, hi) = (f32::from(0x68u8), f32::from(0x7eu8));
    let mid = lo + (hi - lo) * (1.0 - (hue % 2.0 - 1.0).abs());
    let (r, g, b) = match hue as u32 {
        0 => (hi, mid, lo),
        1 => (mid, hi, lo),
        2 => (lo, hi, mid),
        3 => (lo, mid, hi),
        4 => (mid, lo, hi),
        _ => (hi, lo, mid),
    };
    Rgb { r: r.round() as u8, g: g.round() as u8, b: b.round() as u8 }
}

pub fn source_kind(s: &State, src: ClipSource) -> PickKind {
    match src {
        ClipSource::Pattern(_) => PickKind::Pattern,
        ClipSource::Channel(c) => match channel_of(s, c).map(|ch| ch.kind) {
            Some(ChannelKind::Automation) => PickKind::Automation,
            _ => PickKind::Audio,
        },
    }
}

/// How fast an audio clip's channel goes through its sample: its stretch in any method (§9b, audio/time-stretch.md),
/// times the channel's pitch where that moves the sample (no stretch time, not a realtime method), as the engine
/// plays it (audio/audio-clips.md "Length for the song").
pub fn audio_speed(s: &State, src: ClipSource) -> f64 {
    if let ClipSource::Channel(id)=src {if channel_of(s,id).is_some_and(crate::ara::is){return 1.0;}}
    let ClipSource::Channel(c) = src else { return 1.0 };
    let Some(ch) = channel_of(s, c) else { return 1.0 };
    let sound = &ch.sound;
    let stretch = if sound.stretch == [0; 4] {
        1.0
    } else {
        // A fitted time needs the sample's duration (the multiplier alone does not).
        let duration = if sound.stretch_time().is_some() { sample_secs(s, ch) } else { 0.0 };
        1.0 / sound.stretch_factor(duration, s.project.tick_tempo(s.tempo))
    };
    let pitched = sound.channel_pitch_applies() && !os_model::stretch_mode::realtime(sound.stretch_mode());
    if !pitched {
        return stretch;
    }
    let main = Some(ch.misc.pitch_follow_offset + if ch.misc.main_pitch { i32::from(s.project.main_pitch.unwrap_or(0)) } else { 0 });
    let cents = f64::from(os_engine::laws::channel_pitch(f64::from(ch.pitch_cents), ch.misc.fine, ch.misc.root, main)) + 6000.0;
    stretch * os_engine::laws::cents_rate(cents)
}

/// Works every audio clip's length out again from its trims and its channel's stretch, pitch and the tempo, as FL
/// does (the stored length is not used for an audio clip): each trim point becomes ticks on its own, rounded; an
/// untrimmed clip spans the whole sample (ui/playlist.md §9c, audio/audio-clips.md). Clips whose sample is not
/// loaded keep their length. Returns whether a length changed. (The app's tick uses `audio_fits` + `fit_clips`.)
#[cfg(test)]
pub fn fit_audio(s: &mut State) -> bool {
    audio_fits(s).is_some_and(|fits| fit_clips(&mut s.project.arrangements, &fits))
}

/// The fits of every channel with clips (`fit_audio`); `None` while waveforms are loading.
pub fn audio_fits(s: &State) -> Option<Fits> {
    if s.playlist.wave_wait {
        return None;
    }
    let mut fits = Fits { clock: (s.project.ppq, s.project.bar().1, s.tempo.max(1.0)), ..Fits::default() };
    for a in &s.project.arrangements {
        for c in &a.clips {
            let ClipSource::Channel(ch) = c.source else { continue };
            if fits.channels.contains_key(&ch) {
                continue;
            }
            let fit = (source_kind(s, c.source) == PickKind::Audio)
                .then(|| channel_of(s, ch))
                .flatten()
                .map(|x| (audio_ticks(s, x), sample_secs(s, x) * 1000.0))
                .filter(|&(t, ms)| ms > 0.0 && t > 0.0 && t.is_finite());
            fits.channels.insert(ch, fit);
            if channel_of(s, ch).is_some_and(|x| x.sound.stretch_time().is_some()) {
                fits.beats.insert(ch);
            }
            if channel_of(s, ch).is_some_and(|x| crate::edit::playlist::pitch_moves_speed(&x.sound)) {
                fits.pitch_moves.insert(ch);
            }
        }
    }
    Some(fits)
}

/// An opened song, once its samples and instruments are ready. Audio clips were as long as at the song's own tempo in
/// a song saved before they followed its Tempo track: past a faster point a whole clip (or one with a fade-out, or one
/// on a voice that does not stop at its trim) stopped at its drawn end, while a trimmed clip on an instrument that ends
/// voices at their trim played on to that trim or to the song's end. Up to 2026.12.26.2 a clip pitched down was drawn
/// as long as at its sample's own pitch as well, and stopped there halfway. Each such clip holds what was heard of it,
/// so opening does not change how the song sounds. No edit: the saved copy gets the same.
pub(crate) fn keep_what_was_heard(app: &mut App) {
    let s = &app.state;
    let Some(fits) = audio_fits(s) else { return };
    let ending_rows: std::collections::HashSet<usize> = s.session.plugins.instruments()
        .into_iter()
        .filter_map(|(row, inst)| inst.lock().unwrap_or_else(|e| e.into_inner()).voice_ends().then_some(row))
        .collect();
    let row_of = |id: u16| {
        let slot = usize::from(id);
        s.project.channels.get(slot).filter(|ch| ch.index == id).map(|_| slot)
            .or_else(|| s.project.channels.iter().position(|ch| ch.index == id))
            .or_else(|| (slot < s.project.channels.len()).then_some(slot))
    };
    let mut heard = Vec::new();
    for (a, arrangement) in s.project.arrangements.iter().enumerate() {
        let map = fits.tempo(arrangement);
        let fades = os_model::crossfade::playing(&s.project, &arrangement.clips, s.tempo);
        let song_end = arrangement.clips.iter().filter(|c| !c.muted).map(Clip::end).max().unwrap_or(0);
        for (i, c) in arrangement.clips.iter().enumerate() {
            if c.muted { continue; }
            let ClipSource::Channel(ch) = c.source else { continue };
            let Some((ticks, ms)) = fits.channels.get(&ch).copied().flatten() else { continue };
            let drawn_by_an_older_one = [None, map.as_ref()].iter().any(|map| fits.length_without_pitch(c, *map) == Some(c.length));
            if !drawn_by_an_older_one || fits.length(c, map.as_ref()) <= Some(c.length) { continue; }
            let has_stop = if c.reversed() {
                c.window.is_some_and(|w| w.0 > 0.0)
            } else {
                c.window.is_some_and(|w| w.0 >= 0.0 && w.1 >= 0.0)
            };
            let has_fade_out = fades[i].1.is_some_and(|f| f.0 > 0.0);
            let ends_at_trim = has_stop && !has_fade_out && row_of(ch).is_some_and(|row| ending_rows.contains(&row));
            let limit = if ends_at_trim {
                if song_end > c.position { song_end } else { continue }
            } else {
                c.end()
            };
            let there = f64::from(limit - c.position);
            let own = map.as_ref().filter(|_| !fits.beats.contains(&ch)).map_or(there, |map| map.seconds_in(c.position, there) / secs_per_tick(s));
            let passed = own * ms / ticks * crate::edit::playlist::clip_pitch_speed(&s.session, c);
            let (from, to) = c.window.unwrap_or((0.0, ms));
            if passed + 1e-3 < to - from {
                heard.push((a, i, if c.reversed() { (to - passed, to) } else { (from, from + passed) }));
            }
        }
    }
    for (a, i, window) in heard {
        let clip = &mut app.state.project.arrangements[a].clips[i];
        if let Some(saved) = app.saved.0.arrangements.get_mut(a).and_then(|a| a.clips.get_mut(i)).filter(|saved| *saved == clip) {
            saved.window = Some(window);
        }
        clip.window = Some(window);
    }
}

/// Automatic crossfades follow the clips and the tempo (spec: audio/audio-clips.md "Automatic crossfades"): set again
/// from the overlaps on the tick an edit reaches playback (clips moved, resized, added, deleted or split, the tempo,
/// undo and redo, a project opened, the switch turned on), before the next undo step is taken, so they undo and redo
/// with the edit that made them. As with the fits, the saved copy gets them too: an opened project's crossfades are
/// not an unsaved change.
pub fn follow_crossfades(app: &mut App) {
    if !app.state.piano.dirty || !os_model::crossfade::derive(&mut app.state.session.project, app.state.tempo) {
        return;
    }
    os_model::crossfade::derive(&mut app.saved.0, app.saved.1);
    app.damage_win(crate::app::Win::Playlist);
}

/// The project's automatic crossfades were switched (`App::toggle_auto_crossfades`): turned off, the crossfades'
/// lengths go to 0 and their tensions stay; turned on, they are set from the overlaps on the next tick.
pub fn crossfades_switched(s: &mut State) {
    if !os_model::crossfade::on(&s.project) {
        os_model::crossfade::clear(&mut s.project);
    }
    s.piano.dirty = true;
}

/// The channel's whole sample in ticks, unrounded: the stretch time (whole 1/192 beats) or the sample's duration at
/// the tempo, times the multiplier, over the channel pitch's rate where that moves the sample (`audio_speed`). 0 while
/// the waveform is not loaded.
fn audio_ticks(s: &State, ch: &os_model::Channel) -> f64 {
    let secs = sample_secs(s, ch);
    if secs <= 0.0 {
        return 0.0;
    }
    let sound = &ch.sound;
    let ppq = f64::from(ppq(s));
    let base = match sound.stretch_time() {
        Some(_) => f64::from(f32::from_bits(sound.stretch[0])) * ppq / 192.0,
        None => secs * s.project.tick_tempo(s.tempo.max(1.0)) / 60.0 * ppq,
    };
    let ticks = base * sound.stretch_multiplier();
    if !sound.channel_pitch_applies() || os_model::stretch_mode::realtime(sound.stretch_mode()) {
        return ticks;
    }
    let main = Some(ch.misc.pitch_follow_offset + if ch.misc.main_pitch { i32::from(s.project.main_pitch.unwrap_or(0)) } else { 0 });
    let cents = f64::from(os_engine::laws::channel_pitch(f64::from(ch.pitch_cents), ch.misc.fine, ch.misc.root, main)) + 6000.0;
    ticks / os_engine::laws::cents_rate(cents)
}

/// Seconds the channel's sample lasts (0 while its waveform is not loaded).
fn sample_secs(s: &State, ch: &os_model::Channel) -> f64 {
    ch.sample_path.as_deref().and_then(|p| s.playlist.audio_duration(p)).unwrap_or(0.0)
}

/// Seconds per tick at the project tempo (the ticks run at `Project::tick_tempo`).
pub(crate) fn secs_per_tick(s: &State) -> f64 {
    60.0 / s.project.tick_tempo(s.tempo.max(1.0)) / f64::from(ppq(s))
}

/// The tempo map of the song shown, when its Tempo track has points.
pub(crate) fn tempo_points(s: &State) -> Option<os_model::timeline::TempoMap> {
    s.project.arrangement().is_some_and(|a| !a.timeline.tempo.is_empty()).then(|| s.project.tempo_map(s.tempo.max(1.0)))
}

/// `tempo_points` for the clips of audio channel `src`: none for a sample fitted to beats, which is stretched at the
/// song's own tempo and lasts its beats wherever it is.
pub(crate) fn clip_tempo(s: &State, src: ClipSource) -> Option<os_model::timeline::TempoMap> {
    let ClipSource::Channel(ch) = src else { return None };
    tempo_points(s).filter(|_| source_kind(s, src) == PickKind::Audio && channel_of(s, ch).is_some_and(|c| c.sound.stretch_time().is_none()))
}

/// The milliseconds of the song that `ticks` from `tick` on last, negative for those before it.
pub(crate) fn song_ms(s: &State, tick: u32, ticks: f64) -> f64 {
    tempo_points(s).map_or_else(|| ticks * secs_per_tick(s), |map| map.seconds_in(tick, ticks)) * 1000.0
}

/// The quarter notes a minute that clip `c` goes by where it lies.
pub(crate) fn tempo_over(s: &State, c: &Clip) -> f64 {
    tempo_points(s).map_or_else(|| s.project.tick_tempo(s.tempo), |map| {
        f64::from(c.length) / f64::from(ppq(s)) * 60.0 / map.seconds_in(c.position, f64::from(c.length.max(1)))
    })
}

/// The ticks that audio clip `c` would be long at the song's own tempo: for what plays or measures it out of its place.
pub(crate) fn length_out_of_place(s: &State, c: &Clip) -> u32 {
    clip_tempo(s, c.source).map_or(c.length, |map| (map.seconds_in(c.position, f64::from(c.length)) / secs_per_tick(s)).round().max(1.0) as u32)
}

/// Natural length of a source in ticks: a pattern's length (its bars, the engine's rule: `Project::pattern_length`,
/// spec: audio/song-structure.md), a sample's duration, an automation's last point.
pub fn source_len(s: &State, src: ClipSource) -> u32 {
    let bar = bar(s);
    match src {
        ClipSource::Pattern(n) => s.project.pattern_length(n),
        ClipSource::Channel(c) => {
            if let Some(a) = s.project.automation(c) {
                let beats = a.points.last().map_or(0.0, |p| p.beat);
                return ((beats * f64::from(ppq(s))).round() as u32).max(ppq(s));
            }
            // The whole sample at the channel's speed (`fit_audio`).
            let t = channel_of(s, c).map_or(0.0, |ch| audio_ticks(s, ch));
            if t > 0.0 && t.is_finite() { (t.round() as u32).max(1) } else { bar }
        }
    }
}

/// `source_len` of a clip that starts at `tick`: an audio clip lasts its seconds at the tempo the song has there.
pub fn source_len_at(s: &State, src: ClipSource, tick: u32) -> u32 {
    let ClipSource::Channel(ch) = src else { return source_len(s, src) };
    clip_tempo(s, src).zip(channel_of(s, ch).map(|c| audio_ticks(s, c)).filter(|t| *t > 0.0 && t.is_finite()))
        .map_or_else(|| source_len(s, src), |(map, t)| (map.ticks_in(tick, t * secs_per_tick(s)).round() as u32).max(1))
}

/// Pattern `n`'s length changed from `old` (its time signature, spec: ui/pattern-time-signature.md §5): its clips that
/// were not resized by hand (uncut, at the old natural length) take the new one, in every arrangement.
pub fn refit_pattern_clips(s: &mut State, n: u16, old: u32) {
    let new = s.project.pattern_length(n);
    for a in &mut s.project.arrangements {
        for c in a.clips.iter_mut().filter(|c| c.source == ClipSource::Pattern(n) && c.window.is_none() && c.pattern_rate()==1. && c.length == old) {
            c.length = new;
        }
    }
    s.piano.dirty = true;
}

/// A clip's window in its source's unit (pattern ticks, audio ms, automation beats), filled in when unset.
pub fn window(s: &State, c: &Clip) -> (f64, f64) {
    c.window.unwrap_or_else(|| (0.0, clip_to_src(s, c, f64::from(c.length))))
}

/// The sample's length in window units (ms) for an audio clip, when its waveform is loaded.
pub(crate) fn clip_sample_ms(s: &State, c: &Clip) -> Option<f64> {
    let ClipSource::Channel(ch) = c.source else { return None };
    let ms = channel_of(s, ch).map_or(0.0, |x| sample_secs(s, x)) * 1000.0;
    (ms > 0.0).then_some(ms)
}

/// `window`, but a reversed audio clip without trims ends at its sample's end (when loaded): that is where it starts
/// playing, whatever its length.
pub(crate) fn play_window_for(s: &State, c: &Clip) -> (f64, f64) {
    match (c.window, clip_sample_ms(s, c)) {
        (None, Some(end)) if c.reversed() && source_kind(s, c.source) == PickKind::Audio => (0.0, end),
        _ => window(s, c),
    }
}

/// The source position a clip plays at song tick `tick` (inside it): from the window's end for a reversed audio clip.
pub(crate) fn clip_source_at(s: &State, c: &Clip, tick: f64) -> f64 {
    let (w0, w1) = play_window_for(s, c);
    let d = clip_to_src(s, c, tick - f64::from(c.position));
    if c.reversed() && source_kind(s, c.source) == PickKind::Audio { w1 - d } else { w0 + d }
}

/// Ticks to the source's unit, for an audio clip at the song's own tempo.
pub fn to_src(s: &State, src: ClipSource, ticks: f64) -> f64 {
    match source_kind(s, src) {
        PickKind::Pattern => ticks,
        PickKind::Audio => ticks * secs_per_tick(s) * 1000.0 * audio_speed(s, src),
        PickKind::Automation => ticks / f64::from(ppq(s)),
    }
}

/// The `ticks` from clip `c`'s start on in its source's unit (negative: those before it), an audio clip's by the tempo
/// the song has there.
pub(crate) fn clip_to_src(s: &State, c: &Clip, ticks: f64) -> f64 {
    let d = match clip_tempo(s, c.source) {
        Some(map) => map.seconds_in(c.position, ticks) * 1000.0 * audio_speed(s, c.source),
        None => to_src(s, c.source, ticks) * if matches!(c.source, ClipSource::Pattern(_)) { c.pattern_rate() } else { 1.0 },
    };
    if source_kind(s, c.source) == PickKind::Audio { d * crate::edit::playlist::clip_pitch_speed(&s.session, c) } else { d }
}

/// The ticks from clip `c`'s start on that `amount` of its source takes (`clip_to_src`, the other way).
pub(crate) fn clip_ticks(s: &State, c: &Clip, amount: f64) -> f64 {
    match clip_tempo(s, c.source) {
        Some(map) => map.ticks_in(c.position, amount / 1000.0 / audio_speed(s, c.source) / crate::edit::playlist::clip_pitch_speed(&s.session, c)),
        None => amount / clip_to_src(s, c, 1.0),
    }
}

/// Undo snapshot of everything the playlist edits: a step of the project's undo history (`crate::history`).
pub fn snapshot(s: &mut State) {
    snapshot_as(s, "Arranger edit");
}

/// `snapshot`, the step named `name` (as the browser's History lists it; spec: ui/settings-choices.md "Undo history:
/// the four checks (2026-10-16)").
pub fn snapshot_as(s: &mut State, name: &'static str) {
    arr_mut(s);
    let snap = crate::history::Snap::Playlist(Box::new(capture(s)));
    crate::history::record(s, name, snap);
}

/// `snapshot_as` for a command that changes more than the playlist: one step named `name`, holding the playlist
/// and `extra`, what the command changes beyond it.
pub fn snapshot_with(s: &mut State, name: &'static str, extra: crate::history::Snap) {
    arr_mut(s);
    let snap = crate::history::Snap::Several(vec![crate::history::Snap::Playlist(Box::new(capture(s))), extra]);
    crate::history::record(s, name, snap);
}

/// Attached audio placement may add an independent source and its editing/automation state.
pub(crate) fn snapshot_placement(s:&mut State,name:&'static str,sources:impl IntoIterator<Item=ClipSource>){
    let audio=sources.into_iter().any(|c|matches!(c,ClipSource::Channel(id) if s.project.channel(id).is_some_and(|ch|ch.kind.is_sampler())));
    if audio&&crate::attached_mixer::active(s){crate::playlist_links::snapshot(s,name);}else{snapshot_as(s,name);}
}

/// The playlist's undo state now (`snapshot`).
pub(crate) fn capture(s: &State) -> Snapshot {
    let (clips, markers, tracks) = s.project.arrangement().map(|a| (a.clips.clone(), a.markers.clone(), a.tracks.clone())).unwrap_or_default();
    let stretch = s.project.channels.iter().map(|c| (c.sound.stretch, c.sound.style, c.mixer_track)).collect();
    (clips, markers, tracks, s.project.automations.clone(), stretch, s.playlist.original_values.clone(),s.project.instrument_lanes.clone(), RowLinks {audio:(!s.project.audio_edits.is_empty()).then(||(s.project.channels.clone(),s.project.vocal_edits.clone(),s.project.audio_edits.clone())),selected:s.playlist.track,last:s.playlist.automation_last.clone(),samplers:s.playlist.sampler_rows.clone(),views:s.playlist.automation_views.clone(),owners:s.playlist.automation_owners.clone(),solo:s.playlist.solo.clone(),picker_order:s.project.clip_picker_order.clone(),
        attached_order:s.project.arrangement().map(|a| a.attached_order.clone()).unwrap_or_default(),
        visible_tracks:s.project.arrangement().and_then(|a| a.visible_tracks),
        attached_hidden:s.project.arrangement().map(|a| a.attached_hidden.clone()).unwrap_or_default()})
}

/// Puts an undo state back (undo and redo, `crate::history`).
/// The song's clips are others now: none of them is selected or under the pointer.
pub(crate) fn forget_clips(s: &mut State) {
    s.playlist.sel.clear();
    s.playlist.hover_clip = None;
    s.playlist.selected_points = None;
}

pub(crate) fn restore(s: &mut State, (c, m, t, a, st, references, lanes, links): Snapshot) {
    s.playlist.folder_motion.clear();
    s.playlist_motion.borrow_mut().clear();
    if let Some((channels,vocals,docs))=links.audio{ s.project.channels=channels;s.project.vocal_edits=vocals;s.project.audio_edits=docs; }
    // Clips that stay where they are stay selected: the inspector goes on showing what the step gave back.
    let lies = |c: &Clip| (c.source, c.track, c.position, c.length);
    let stay = clips(s).len() == c.len()
        && s.playlist.sel.iter().all(|&i| clips(s).get(i).map(lies) == c.get(i).map(lies));
    let arr = arr_mut(s);
    arr.clips = c;
    arr.markers = m;
    arr.tracks = t;
    arr.attached_order = links.attached_order;
    arr.attached_hidden = links.attached_hidden;
    arr.visible_tracks = links.visible_tracks;
    crate::attached_mixer::clear(s);
    s.project.automations = a;
    s.playlist.selected_points = None;
    s.playlist.original_values = references;
    s.project.instrument_lanes=lanes;
    s.playlist.header_selection.clear();s.playlist.header_anchor=None;s.playlist.drop_folder=None;
    s.playlist.track=links.selected;
    s.playlist.automation_last=links.last;
    s.playlist.sampler_rows=links.samplers;
    s.playlist.automation_views=links.views;
    s.playlist.automation_owners=links.owners;
    s.playlist.solo=links.solo;
    s.project.clip_picker_order = links.picker_order;
    for (ch, (v, style, m)) in s.project.channels.iter_mut().zip(st) {
        ch.sound.stretch = v;
        ch.sound.style = style;
        ch.mixer_track = m;
    }
    if !stay { s.playlist.sel.clear(); }
    s.piano.dirty = true;
}

/// Topmost clip under (x, y): the last one in the list (drawn on top).
pub fn clip_at(s: &State, g: &PGeom, x: f32, y: f32) -> Option<usize> {
    if let Some(block) = compound::blocks(s, g).into_iter().rev().find(|block| block.rect.contains(x, y)) {
        return Some(block.primary);
    }
    let hit=|c:&Clip|!compound::is_collapsed(s, c) && g.clip_rect(c).contains(x,y);
    clips(s).iter().enumerate().rev().find(|(_,c)|hit(c) && g.automation_overlay_row(c).is_some())
        .or_else(||clips(s).iter().enumerate().rev().find(|(_,c)|hit(c))).map(|(i,_)|i)
}

/// The playlist snap setting; Events and Markers catch nearby clip edges or timeline markers.
// Event/marker edge catching adapted from upstream Lemon Studio playlist.rs,
// revision 73e6389821c59ffd5d738f0ca43e926d5ab84a89 (GPL-3.0-or-later).
const CATCH_PX:f32=7.;
fn catch(s: &State, g: &PGeom, tick: f32, skip: &[usize]) -> Option<u32> {
    let targets: Vec<u32> = match s.playlist.snap {
        EditorSnap::Events => clips(s).iter().enumerate().filter(|(i, _)| !skip.contains(i)).flat_map(|(_, c)| [c.position, c.end()]).collect(),
        EditorSnap::Markers => markers(s).iter().map(|m| crate::scoring::marker_x(s, m).round() as u32).collect(),
        _ => return None,
    };
    targets.into_iter().map(|t| (t, (t as f32 - tick).abs() * g.ppt)).filter(|&(_, px)| px <= CATCH_PX).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(t, _)| t)
}

fn snap_edge(s: &State, g: &PGeom, from: u32, dt: f32, alt: bool, skip: &[usize]) -> i64 {
    match catch(s, g, from as f32 + dt, skip) {
        Some(c) if !alt => i64::from(c) - i64::from(from),
        _ => snap_delta(s, g, from, dt, alt),
    }
}

pub(crate) const ABSOLUTE_TRIM_SNAP: &str = "enabled_playlist-absolute-trim-snap";
const ABSOLUTE_TRIM_LABEL: &str = "Snap trimmed edges to the grid";
pub(crate) const SLICE_REMOVE_SHORTER: &str = "visible_playlist-slice-remove-shorter";

fn snap_trim_edge(s: &State, g: &PGeom, from: u32, dt: f32, alt: bool, skip: &[usize]) -> i64 {
    let snap = grid_snap(s);
    if !alt && snap != Snap::None && crate::workspace_visibility::shown(ABSOLUTE_TRIM_SNAP) {
        let edge = (f64::from(from) + f64::from(dt)).max(0.0);
        let nearest = g.snap_tick(snap, edge, false);
        i64::from(nearest) - i64::from(from)
    } else {
        snap_edge(s, g, from, dt, alt, skip)
    }
}

#[test]
fn snap_trim_edge_aligns_off_grid_recording_without_changing_move_snap() {
    let mut app = crate::app::App::new(None);
    let s = &mut app.state;
    s.playlist.snap = EditorSnap::Grid(Snap::Beat);
    let g = PGeom::new(s, Rect::new(0.0, 0.0, 600.0, 400.0));
    let unit = grid_snap(s).ticks(g.ppq, g.bar_w);
    let edge = unit + 7;
    let key = ABSOLUTE_TRIM_SNAP;
    crate::settings_file::set_flag(key, false);
    assert_eq!(snap_trim_edge(s, &g, edge, unit as f32, false, &[]), i64::from(unit));
    crate::settings_file::set_flag(key, true);
    assert_eq!(snap_trim_edge(s, &g, edge, unit as f32, false, &[]), i64::from(unit) - 7);
    assert_eq!(snap_trim_edge(s, &g, edge, 2.0, true, &[]), 2);
    assert_eq!(snap_edge(s, &g, edge, unit as f32, false, &[]), i64::from(unit));
    crate::settings_file::set_flag(key, false);
}

pub fn grid_snap(s: &State) -> Snap {
    s.playlist.snap.grid(s.global_snap.now).unwrap_or(Snap::None)
}

/// Where a click at `tick` lands (§4): the nearest unit (Cell: the start of the cell it is in), the tick under the
/// pointer for (none); under Events and Markers a clip edge or marker within 7 px, else the tick. Alt: no snapping.
pub fn snap_place(s: &State, g: &PGeom, tick: f32, alt: bool) -> u32 {
    let t = tick.max(0.0);
    if !alt && let Some(c) = catch(s, g, t, &[]) {
        return c;
    }
    let sn = grid_snap(s);
    if alt || sn == Snap::None {
        return t as u32;
    }
    g.snap_tick(sn, f64::from(t), sn == Snap::Cell)
}

/// The song position set on the ruler: down to the unit (Alt: the tick under the pointer).
fn snap_down(s: &State, g: &PGeom, tick: f32, alt: bool) -> u32 {
    let t = tick.max(0.0) as u32;
    if alt {
        return t;
    }
    if let Some(c) = catch(s, g, tick.max(0.0), &[]) {
        return c;
    }
    g.snap_tick(grid_snap(s), f64::from(t), true)
}


/// Snap a tick delta to the nearest snap unit.
pub fn snap_delta(s: &State, g: &PGeom, from: u32, dt: f32, alt: bool) -> i64 {
    if alt {
        return dt.round() as i64;
    }
    let sn=grid_snap(s);
    if sn!=Snap::None && (s.global_snap.absolute || g.detail(sn,g.meter_at(from).0).is_some()){
        let origin=if s.global_snap.absolute {from} else {g.snap_tick(sn,from.into(),false)};
        return i64::from(g.snap_tick(sn,(f64::from(origin)+f64::from(dt)).max(0.),false))-i64::from(origin);
    }
    let u = g.snap_unit(sn, from) as f32;
    ((dt / u).round() * u) as i64
}

/// Place the edited pattern without resizing, moving or creating linked clips.
pub(crate) fn place_current_pattern(app: &mut App) -> String {
    use crate::app::Win;
    let s = &mut app.state;
    let source = ClipSource::Pattern(s.pattern);
    let length = source_len(s, source);
    let tick = if app.transport.state() != crate::transport::State::Stopped && app.transport.song() {
        app.transport.tick()
    } else {
        f64::from(s.playlist.pos)
    };
    let (frame, client) = crate::views::frame_rects(s, Win::Playlist, s.win_rect(Win::Playlist));
    let rect = crate::views::playlist::grid_rect(s, frame, client);
    let geom = PGeom::new(s, rect);
    let start = snap_place(s, &geom, tick as f32, false);
    let Some(end) = start.checked_add(length) else { return "The playhead is past the last usable Playlist tick.".into(); };
    let mut busy = [false; TRACKS as usize];
    for c in clips(s).iter().filter(|c| c.position < end && c.end() > start) {
        if let Some(row) = busy.get_mut(usize::from(c.track)) { *row = true; }
    }
    let rows = &geom.rows;
    let editable = |row: u16| {
        (rows.height(row) > 0. || (row >= rows.count && !crate::attached_mixer::mirror_structure(s)))
            && !track_info(s, row).is_some_and(|t| t.locked || t.frozen.is_some() || t.folder || t.comp.is_some())
            && crate::comping::parent(s, row).is_none()
            && !s.playlist.automation_views.contains_key(&row)
            && !s.mixer.recording.live.iter().any(|r| r.row == row)
    };
    let attached = crate::attached_mixer::active(s);
    let Some(row) = (attached && editable(s.playlist.track)).then_some(s.playlist.track)
        .or_else(|| rows.order.iter().copied().find(|&row| !busy[usize::from(row)] && editable(row)))
    else { return format!("No free space at the playhead within the {TRACKS}-track Playlist limit."); };

    snapshot_placement(s, "Place Pattern to Playlist", [source]);
    let index = push_placement(s, Clip::new(start, length, row, source), true);
    crate::attached_mixer::clear(s);
    s.playlist.track = row;
    s.playlist.sel = vec![index];
    s.playlist.source = Some(source);
    s.playlist.picker = PickKind::Pattern;
    s.piano.dirty = true;
    s.raise(Win::Playlist);
    let rows = Rows::new(s);
    let row_y = rows.top(row);
    let tick_x = geom.x_of(start as f32) - rect.x + s.playlist_scroll.0;
    if tick_x < s.playlist_scroll.0 || tick_x >= s.playlist_scroll.0 + rect.w {
        s.playlist_scroll.0 = tick_x.max(0.);
    }
    if row_y < s.playlist_scroll.1 || row_y + rows.height(row) > s.playlist_scroll.1 + rect.h {
        s.playlist_scroll.1 = row_y;
    }
    app.invalidate();
    format!("Placed {} on {}", source_name(&app.state, source), track_name(&app.state, row))
}

/// Place a clip of the current source on `track` at `tick`; returns its index.
pub fn place(s: &mut State, track: u16, tick: u32) -> usize {
    let i = place_clip(s, track, tick);
    extend_linked_automation(s, [i]);
    i
}

/// The same consecutive lanes are used for the drag preview and the actual drop.
pub(crate) fn picker_drop_rows(
    s: &State, rows: &Rows, items: &[ClipSource], track: u16, tick: u32,
) -> Result<std::vec::IntoIter<u16>, &'static str> {
    let end = u16::try_from(items.len()).ok()
        .and_then(|count| rows.rank(track).checked_add(count))
        .filter(|&end| end <= TRACKS)
        .ok_or("There are too few Playlist tracks below the drop point")?;
    let destinations:Vec<_>=(rows.rank(track)..end).map(|i|rows.row(i.into())).collect();
    for &row in &destinations {
        if ((row < rows.count || crate::attached_mixer::mirror_structure(s)) && rows.strip(row)) || s.playlist.automation_views.contains_key(&row)
            || track_info(s, row).is_some_and(|t| t.locked || t.frozen.is_some() || t.folder || t.comp.is_some())
        {
            return Err("Drop onto consecutive editable Playlist tracks");
        }
    }
    if items.iter().any(|&source| tick.checked_add(picker_source_len(s, source, tick)).is_none()) {
        return Err("A clip would extend past the last usable Playlist tick");
    }
    Ok(destinations.into_iter())
}

/// Place a picker selection on separate tracks at the same timeline position.
pub fn place_picker_sources(s: &mut State, items: &[ClipSource], track: u16, tick: u32) -> Result<(), &'static str> {
    if items.is_empty() {
        return Ok(());
    }
    let rows = picker_drop_rows(s, &Rows::new(s), items, track, tick)?;
    crate::clip_effects::check_placements(s, items.iter().copied())?;
    snapshot_placement(s, "Drop clips from picker", items.iter().copied());
    let previous = s.playlist.source;
    let mut placed = Vec::with_capacity(items.len());
    for (row, &source) in rows.zip(items) {
        s.playlist.source = Some(source);
        placed.push(place_clip(s, row, tick));
    }
    s.playlist.source = previous;
    extend_linked_automation(s, placed.iter().copied());
    s.playlist.sel = placed;
    Ok(())
}

pub(crate) fn picker_source_len(s: &State, source: ClipSource, tick: u32) -> u32 {
    s.playlist.brush.as_ref().filter(|c| c.source == source && !s.playlist.brush_whole)
        .map_or_else(|| source_len_at(s, source, tick), |c| c.length)
}

fn new_placement(s: &State, track: u16, tick: u32) -> Clip {
    let src = source_for(s, track);
    match s.playlist.brush.as_ref().filter(|b| b.source == src) {
        Some(brush) => {
            let mut c = Clip { length: picker_source_len(s, src, tick), muted: false, ..copy_placement(brush, track, tick) };
            // A shortened pattern stops at its visible end, also when the pattern grows.
            if matches!(src, ClipSource::Pattern(_)) && !s.playlist.brush_whole && c.window.is_none() {
                c.window = Some((0.0, f64::from(c.length)));
            }
            c
        }
        None => Clip { position: tick, track, ..fresh_clip(s, src, source_len_at(s, src, tick)) },
    }
}

/// Clip `c` becomes the brush (§3).
pub fn set_brush(s: &mut State, c: Clip) {
    s.playlist.brush_whole = c.window.is_none() && c.length == source_len_at(s, c.source, c.position);
    s.playlist.brush = Some(c);
}

/// Byte-19 bit FL sets on a clip selected when it saved (spec: flp/events/playlist.md).
const CLIP_SELECTED: u8 = 0x80;

/// A new clip of `src`, `len` ticks long, with FL's defaults: from the start of its source, gain 1.0 for audio.
fn fresh_clip(s: &State, src: ClipSource, len: u32) -> Clip {
    let mut c = Clip::new(0, len, 0, src);
    if source_kind(s, src) == PickKind::Audio && matches!(src, ClipSource::Channel(_)) {
        // FL writes gain 1.0 into a new audio clip (spec: flp/events/playlist.md, byte 52).
        c.set_gain(1.0);
    }
    c
}

fn place_clip(s: &mut State, track: u16, tick: u32) -> usize {
    let clip = new_placement(s, track, tick);
    push_placement(s, clip, true)
}

fn push_placement(s: &mut State, clip: Clip, route_to_lane: bool) -> usize {
    reveal_track(s, clip.track);
    crate::attached_mixer::pin_lane(s, clip.track);
    let a = arr_mut(s);
    let index = a.clips.len();
    a.clips.push(clip);
    if route_to_lane {
        crate::attached_mixer::route_placement(s, index);
    }
    crate::attached_mixer::clear(s);
    s.piano.dirty = true;
    s.playlist.placed = true;
    index
}

/// Whether the pattern being written has something to play and is nowhere in the song.
pub(crate) fn loose_pattern(s: &State) -> bool {
    s.project.pattern(s.pattern).is_some_and(|p| !p.notes.is_empty() || !p.controls.is_empty())
        && !clips(s).iter().any(|c| c.source == ClipSource::Pattern(s.pattern))
}

fn copy_placement(template: &Clip, track: u16, tick: u32) -> Clip {
    let mut clip = template.clone();
    clip.track = track;
    clip.position = tick;
    clip.id = os_model::Id::NONE;
    clip.set_id(0);
    clip.set_group(0);
    clip.raw[19] &= !CLIP_SELECTED;
    clip.compound = None;
    clip.position_locked = false;
    clip
}

/// A source picked in the picker becomes the current one. The brush keeps only its length and window when it is of
/// that source (no fades, no gain), and goes when it is of another (FL, measured for issue #381; spec:
/// ui/playlist.md §3).
pub fn pick_source(s: &mut State, src: ClipSource) {
    s.playlist.source = Some(src);
    if let ClipSource::Pattern(n) = src {
        s.pattern = n;
    }
    s.playlist.brush = match s.playlist.brush.as_ref() {
        Some(b) if b.source == src => Some(Clip { window: b.window, ..fresh_clip(s, src, b.length) }),
        _ => None,
    };
    s.playlist.brush_whole &= s.playlist.brush.is_some();
}

pub(crate) fn clip_position_locked(s: &State, clip: &Clip) -> bool {
    clip.position_locked || (compound::is_collapsed(s, clip)
        && clip.compound.is_some_and(|member| compound::instance(s, member.instance)
            .any(|(_, member)| member.position_locked)))
}

fn indices_position_locked(s: &State, indices: &[usize]) -> bool {
    indices.iter().filter_map(|&i| clips(s).get(i)).any(|clip| placement_locked(s, clip))
}

fn placement_locked(s: &State, clip: &Clip) -> bool {
    track_info(s, clip.track).is_some_and(|track| track.locked) || clip_position_locked(s, clip)
}

const FROZEN_EDIT_MESSAGE: &str = "Unlock or unfreeze the affected tracks before moving a region.";

fn frozen_clip(s: &State, clip: &Clip) -> bool {
    source_kind(s, clip.source) != PickKind::Automation
        && track_info(s, clip.track).is_some_and(|track| track.frozen.is_some())
}

/// Delete clips by index (selection indices are remapped). They ripple away (spec: ui/animations.md §4.10).
pub fn delete(s: &mut State, mut idx: Vec<usize>) {
    idx = compound::linked_selection(s, idx);
    if indices_position_locked(s, &idx) {
        s.message = Some(CLIP_LOCK_MESSAGE.into());
        return;
    }
    if idx.iter().filter_map(|&i| clips(s).get(i)).any(|clip| clip.compound.is_some()
        && track_info(s, clip.track).is_some_and(|track| track.locked || track.frozen.is_some())) {
        s.message = Some("Unlock or unfreeze the compound clip before deleting it.".into());
        return;
    }
    idx.sort_unstable();
    idx.dedup();
    let arrangement = s.project.current_arrangement;
    for &i in &idx {
        if let Some(c) = clips(s).get(i).cloned() {
            let selected = s.playlist.sel.contains(&i);
            s.motion.borrow_mut().ripple(c, selected, arrangement);
        }
    }
    remove(s, idx);
}

/// Delete clips by index with no ripple, for edits that move what is around them too. `idx` is sorted, without
/// duplicates.
fn remove(s: &mut State, idx: Vec<usize>) {
    let a = arr_mut(s);
    for &i in idx.iter().rev() {
        if i < a.clips.len() {
            a.clips.remove(i);
        }
    }
    let sel = std::mem::take(&mut s.playlist.sel);
    s.playlist.sel = sel.into_iter().filter(|i| !idx.contains(i)).map(|i| i - idx.iter().filter(|&&d| d < i).count()).collect();
    s.playlist.hover_clip = None;
    s.piano.dirty = true;
}

const SELECT_CLIP_FIRST: &str = "Select a clip first";

/// First arrangement tool for a fresh profile: the pointer in Studio, the brush in the other looks.
pub(crate) fn default_tool(design: os_theme::design::Design) -> PlTool {
    if design == os_theme::design::Design::Lemon { PlTool::Select } else { PlTool::Paint }
}

/// Clips an edit applies to: the selection, else all.
pub fn targets(s: &State) -> Vec<usize> {
    if s.playlist.sel.is_empty() { (0..clips(s).len()).collect() } else { compound::linked_selection(s, s.playlist.sel.clone()) }
}

/// `idx` plus every clip that shares a group with one of them (grouped clips select and move as one, §3a); just `idx`
/// while Enable groups is off (spec: ui/enable-groups.md §3).
pub fn with_groups(s: &State, mut idx: Vec<usize>) -> Vec<usize> {
    idx = compound::linked_selection(s, idx);
    if !crate::enable_groups::on() {
        return idx;
    }
    let groups: HashSet<u16> = idx.iter().filter_map(|&i| clips(s).get(i)).map(Clip::group).filter(|&g| g != 0).collect();
    if groups.is_empty() {
        return idx;
    }
    let mut included: HashSet<_> = idx.iter().copied().collect();
    for (i, c) in clips(s).iter().enumerate() {
        if groups.contains(&c.group()) && included.insert(i) {
            idx.push(i);
        }
    }
    idx
}

/// A selection containing a routed clip copies the music and keeps its automation on the row.
fn copy_indices(s: &State, indices: Vec<usize>) -> Vec<usize> {
    indices.iter().copied().filter(|&i| {
        let Some(clip) = clips(s).get(i) else { return false };
        if clip.compound.is_some() { return true; }
        let ClipSource::Channel(ch) = clip.source else { return true };
        let Some(automation) = s.project.automation(ch) else { return true };
        if clip.independent_automation { return true; }
        let row = s.playlist.automation_owners.get(&ch).copied().unwrap_or(clip.track);
        !indices.iter().filter_map(|&j| clips(s).get(j)).any(|owner| {
            owner.track == row && automation.targets.iter().any(|&target| clip_matches_target(s, owner, target))
        })
    }).collect()
}

/// Extend the existing curve's right edge after placement. Its points and left edge stay put.
fn extend_linked_automation(s: &mut State, added: impl IntoIterator<Item = usize>) {
    if s.project.automations.is_empty() { return; }
    let added: Vec<_> = added.into_iter().filter_map(|i| clips(s).get(i).cloned())
        .filter(|c| source_kind(s, c.source) != PickKind::Automation).collect();
    if added.is_empty() { return; }
    let mut tails = HashMap::new();
    for (i, clip) in clips(s).iter().cloned().enumerate() {
        let ClipSource::Channel(ch) = clip.source else { continue };
        if clip.independent_automation || s.project.automation(ch).is_none() { continue; }
        let row = s.playlist.automation_owners.get(&ch).copied().unwrap_or(clip.track);
        let tail = tails.entry((row, ch)).or_insert((i, clip.clone()));
        if clip.position > tail.1.position { *tail = (i, clip); }
    }
    for ((row, ch), (i, clip)) in tails {
        // Slicing and manual trims save an explicit window. Respect that boundary after reopening too.
        if clip.window.is_some() { continue; }
        let Some(automation) = s.project.automation(ch) else { continue };
        let end = added.iter().filter(|owner| owner.track == row && owner.position >= clip.position
            && owner.end() > clip.end()
            && automation.targets.iter().any(|&target| clip_matches_target(s, owner, target)))
            .map(Clip::end).max();
        if let Some(end) = end {
            resize_right(s, i, &clip, end - clip.position);
        }
    }
}

/// Shift+G: put the selected clips (and the groups they belong to) into one new group. Returns how many.
pub fn group_clips(s: &mut State) -> usize {
    let idx = with_groups(s, s.playlist.sel.clone());
    if idx.len() < 2 {
        return 0;
    }
    // The selected clips' own groups count as used (FL: group 1 + loose clips regrouped became group 2).
    let used: Vec<u16> = clips(s).iter().map(Clip::group).collect();
    let g = free_group(&used);
    let arr = arr_mut(s);
    for &i in &idx {
        if let Some(c) = arr.clips.get_mut(i) {
            c.set_group(g);
        }
    }
    s.playlist.sel = idx.clone();
    s.piano.dirty = true;
    idx.len()
}

/// Alt+G / Alt+U: take the selected clips' groups apart and deselect them, as FL does. Returns how many clips
/// left a group.
pub fn ungroup_clips(s: &mut State) -> usize {
    let idx = with_groups(s, s.playlist.sel.clone());
    let arr = arr_mut(s);
    let mut n = 0;
    for &i in &idx {
        if let Some(c) = arr.clips.get_mut(i).filter(|c| c.group() != 0) {
            c.set_group(0);
            n += 1;
        }
    }
    if n > 0 {
        s.playlist.sel.retain(|i| !idx.contains(i));
        s.piano.dirty = true;
    }
    n
}

/// The number a new group gets: the lowest from 1 up that none of `used` holds (§3a, checked in FL).
pub(crate) fn free_group(used: &[u16]) -> u16 {
    (1..=u16::MAX).find(|g| !used.contains(g)).unwrap_or(u16::MAX)
}

/// Copies of grouped clips (`from..` in the clip list) form new groups of their own, numbered as Shift+G numbers
/// a new group (§3a).
pub(crate) fn regroup_copies(s: &mut State, from: usize) {
    compound::assign_copies(s, from);
    let arr = arr_mut(s);
    let mut used: Vec<u16> = arr.clips[..from.min(arr.clips.len())].iter().map(Clip::group).collect();
    let mut map: HashMap<u16, u16> = HashMap::new();
    for c in arr.clips.iter_mut().skip(from) {
        let g = c.group();
        if g != 0 {
            let n = *map.entry(g).or_insert_with(|| {
                let n = free_group(&used);
                used.push(n);
                n
            });
            c.set_group(n);
        }
    }
}

/// Copies of the moved clips `orig` (index, clip as the move began) for a held click's pick-up (spec:
/// ui/settings-choices.md "Input: Click-and-hold and both mouse buttons (2026-10-16)"): the originals go back to where
/// they were and the copies are added after every clip, grouped copies in groups of their own as a Shift+drag's are.
/// Returns the copies.
pub fn clone_clips(s: &mut State, orig: &[(usize, Clip)]) -> Vec<(usize, Clip)> {
    // Restore the held originals before copying their positions.
    for (i, o) in orig {
        let i = *i;
        if let Some(c)=arr_mut(s).clips.get_mut(i){c.position=o.position;c.track=o.track;}
    }
    if orig.iter().any(|(_, c)| frozen_clip(s, c)) {
        s.message = Some(FROZEN_EDIT_MESSAGE.into());
        return Vec::new();
    }
    let indices = copy_indices(s, orig.iter().map(|&(i, _)| i).collect());
    if let Err(message) = crate::clip_effects::check_placements(s, indices.iter().map(|&i| clips(s)[i].source)) {
        s.message = Some(message.into());
        return Vec::new();
    }
    let arr = arr_mut(s);
    let first = arr.clips.len();
    for i in indices {
        let mut cp = arr.clips[i].clone();
        cp.set_id(0);
        arr.clips.push(cp);
    }
    regroup_copies(s, first);
    s.piano.dirty = true;
    clips(s).iter().enumerate().skip(first).map(|(i, c)| (i, c.clone())).collect()
}

fn row_zoom(s: &State) -> f32 {
    s.playlist.row_h.clamp(ROW_MIN, ROW_MAX) / ROW_H
}

fn set_track_height(s: &mut State, row: u16, height: Option<f32>) {
    let zoom = row_zoom(s);
    if let Some(track) = arr_mut(s).tracks.get_mut(usize::from(row)) {
        track.height = height.map(|h| h.round().clamp(ROW_MIN, 600.0) / zoom);
    }
    s.piano.dirty = true;
}

pub fn resize_track(s: &mut State, row: u16, height: f32) {
    set_track_height(s, row, Some(height));
}
/// Alt+wheel: change the track height by FL's 6 px steps around the track under the mouse (§6).
pub fn zoom_rows(s: &mut State, grid: Rect, y: f32, notches: f32) {
    let row = s.playlist.row_h + ROW_STEP * notches.round();
    set_row_h(s, grid, y, row);
}

/// Set the track height (clamped to [`ROW_MIN`]..[`ROW_MAX`], whole 2 px steps like the saved view's 16 + 2h),
/// keeping the track at window y `y` in place.
pub fn set_row_h(s: &mut State, grid: Rect, y: f32, row: f32) {
    let rows = Rows::new(s);
    let cy = s.playlist_scroll.1 + (y - grid.y);
    let t = rows.at(cy.max(0.0));
    let frac = ((cy - rows.top(t)) / rows.height(t).max(1.0)).clamp(0.0, 1.0);
    s.playlist.row_h = ((row / 2.0).round() * 2.0).clamp(ROW_MIN, ROW_MAX);
    let rows = Rows::new(s);
    s.playlist_scroll.1 = (rows.top(t) + frac * rows.height(t) - (y - grid.y)).max(0.0);
}

/// Set the shown picker list's item pitch (clamped to [`PICK_ROW`]..[`PICK_ROW_MAX`], whole pixels), keeping the item at
/// the middle of the list's `view` (its height) in place.
pub fn set_pick_row(s: &mut State, view: f32, row: f32) {
    // The list's content: 3 px down, the items, 1 px under them (`views::playlist::picker`).
    let n = crate::views::playlist::pick_items(s).len() as f32;
    let max = |pitch: f32| (n * pitch + 4.0 - view).max(0.0);
    let old = s.playlist.pick_row();
    let scroll = s.playlist.pick_scroll.min(max(old));
    let mid = ((scroll + view / 2.0 - 3.0) / old).clamp(0.0, n);
    let new = row.round().clamp(PICK_ROW, PICK_ROW_MAX);
    s.playlist.pick_rows[s.playlist.picker as usize] = new;
    s.playlist.pick_scroll = (3.0 + mid * new - view / 2.0).clamp(0.0, max(new));
}

/// Take the project's stored playlist view (event 242): track height, time zoom and scroll (spec:
/// flp/events/playlist.md "Arranger view"). A project without one gets the default height. The song position starts
/// at the Start marker (§7a).
pub fn load_view(s: &mut State) {
    s.playlist.compound_brush = None;
    s.playlist.compound_editor = None;
    s.playlist.pos = start_marker(s).unwrap_or(0);
    s.playlist.row_h = ROW_H;
    let Some(v) = s.project.playlist_view else { return };
    s.playlist.row_h = (v.row_px() as f32).clamp(ROW_MIN, ROW_MAX);
    let tpp = v.ticks_per_px();
    if tpp.is_finite() && tpp > 0.0 {
        s.playlist_bar_w = (f64::from(ref_bar(s)) / tpp).clamp(4.0, f64::from(zoom_limit(s))) as f32;
        let left = v.left();
        let tpp = f64::from(ref_bar(s)) / f64::from(s.playlist_bar_w);
        s.playlist_scroll.0 = if left.is_finite() { (left / tpp).max(0.0) as f32 } else { 0.0 };
    }
    s.playlist_scroll.1 = v.scroll_y() as f32;
}

/// Keep the saved loop in view when it starts past the first screen of the Playlist.
pub(crate) fn reveal_saved_loop(s: &mut State) {
    let Some((start, _)) = s.project.playlist_loop else { return };
    let Some(grid) = crate::views::playlist::grid_of(s).filter(|grid| grid.w > 0.0) else { return };
    let left = PGeom::new(s, grid).x_of(start as f32) - grid.x;
    if left >= grid.w {
        s.playlist_scroll.0 = (left - grid.w * 0.1).max(0.0);
    }
}

/// Write the playlist's track height, time zoom and scroll into the project for saving (event 242).
pub fn store_view(s: &mut State) {
    let mut v = s.project.playlist_view.unwrap_or_else(|| os_model::PlaylistView::new(s.project.ppq));
    let tpp = f64::from(ref_bar(s)) / f64::from(s.playlist_bar_w.max(1.0));
    v.set_ticks_per_px(tpp);
    v.set_left(f64::from(s.playlist_scroll.0) * tpp);
    v.set_scroll_y(s.playlist_scroll.1.max(0.0).round() as u32);
    v.set_height(((s.playlist.row_h.clamp(ROW_MIN, ROW_MAX) - ROW_MIN) / 2.0).round() as u32);
    if s.project.playlist_view != Some(v) {
        s.project.playlist_view = Some(v);
    }
}

/// Shift+Tab: the next of the common snap settings (Line, Cell, Beat, Bar, none); from any other setting, Line.
pub fn next_snap(p: EditorSnap) -> EditorSnap {
    const CYCLE: [Snap; 5] = [Snap::Line, Snap::Cell, Snap::Beat, Snap::Bar, Snap::None];
    let at = match p {
        EditorSnap::Grid(sn) => CYCLE.iter().position(|&x| x == sn),
        _ => None,
    };
    EditorSnap::Grid(at.map_or(Snap::Line, |i| CYCLE[(i + 1) % CYCLE.len()]))
}

/// Split clip `i` at `tick` (inside it); the right part keeps the content in place. Returns the new clip's index.
pub fn split(s: &mut State, i: usize, tick: u32) -> Option<usize> {
    let c = clips(s).get(i)?;
    if placement_locked(s, c) || compound::is_collapsed(s, c) || tick <= c.position || tick >= c.end() {
        return None;
    }
    if let Err(message) = crate::clip_effects::check_placements(s, [c.source]) {
        s.message = Some(message.into());
        return None;
    }
    Some(split_at(s, i, tick))
}

/// Split inside the clip after the complete edit has passed the insert-capacity check.
fn split_at(s: &mut State, i: usize, tick: u32) -> usize {
    if crate::audio_edits::channel(s,i).is_some_and(|ch|s.project.audio_edits.iter().any(|h|h.channel==ch)){crate::audio_edits::isolate(s,i);}
    let (left, mut right) = split_placements(s, &clips(s)[i], tick);
    right.set_id(0);
    let a = arr_mut(s);
    a.clips[i] = left;
    a.clips.push(right);
    let n = a.clips.len();
    if crate::audio_edits::channel(s,i).is_some_and(|ch|s.project.audio_edits.iter().any(|d|d.channel==ch)){
        crate::audio_edits::isolate(s,n-1);crate::audio_edits::restrict(s,n-1);crate::audio_edits::restrict(s,i);
    }
    s.piano.dirty = true;
    n - 1
}

/// A clip as two, cut at a moment inside it.
pub(crate) fn split_placements(s: &State, c: &Clip, tick: u32) -> (Clip, Clip) {
    let (w0, w1) = play_window_for(s, c);
    let left_len = tick - c.position;
    let cut = clip_to_src(s, c, f64::from(left_len));
    let mut left = c.clone();
    left.length = left_len;
    let mut right = c.clone();
    right.position = tick;
    right.length = c.end() - tick;
    if c.reversed() && source_kind(s, c.source) == PickKind::Audio {
        let m = w1 - cut;
        left.window = Some((m.max(w0), w1));
        right.window = Some((m.max(0.0).min(w0), m.max(0.0)));
    } else {
        left.window = Some((w0, w0 + cut));
        right.window = Some((w0 + cut, w1.max(w0 + cut)));
    }
    if source_kind(s, c.source) == PickKind::Audio {
        left.set_fade_out(None);
        right.set_fade_in(None);
    }
    (left, right)
}

fn slice_remove_shorter(s: &mut State, i: usize, tick: u32) {
    let c = &clips(s)[i];
    if placement_locked(s, c) || compound::is_collapsed(s, c) || tick <= c.position || tick >= c.end() {
        return;
    }
    snapshot_as(s, "Slice and remove shorter side");
    if crate::audio_edits::channel(s, i)
        .is_some_and(|ch| s.project.audio_edits.iter().any(|edit| edit.channel == ch))
        && crate::audio_edits::isolate(s, i).is_none()
    {
        crate::history::unrecord(s);
        return;
    }
    let (left, right) = split_placements(s, &clips(s)[i], tick);
    // Keep the existing placement identity, including its clip effects, on either side.
    arr_mut(s).clips[i] = if left.length >= right.length { left } else { right };
    crate::audio_edits::restrict(s, i);
    s.piano.dirty = true;
}

#[test]
fn playlist_slice_right_click_keeps_the_longer_piece_at_its_original_time() {
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.playlist.tool = PlTool::Slice;
    app.alt = true;
    let grid = Rect::new(0.0, 0.0, 1200.0, 350.0);
    let mut first = Clip::new(0, 192, 0, ClipSource::Pattern(1));
    first.window = Some((96.0, 288.0));
    first.set_id(11);
    let second = Clip::new(288, 96, 0, ClipSource::Pattern(1));
    arr_mut(&mut app.state).clips = vec![first.clone(), second.clone()];

    for (cut, position, length, source_window) in [
        (48.0, 48, 144, (144.0, 288.0)),
        (144.0, 0, 144, (96.0, 240.0)),
    ] {
        let g = PGeom::new(&app.state, grid);
        app.mouse = (g.x_of(cut), g.clip_rect(&first).cy());
        press_grid(&mut app, grid, true);
        let edited = clips(&app.state)[0].clone();
        assert_eq!((edited.position, edited.length, edited.window), (position, length, Some(source_window)));
        assert_eq!(edited.id(), first.id());
        assert_eq!(clips(&app.state)[1], second);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(clips(&app.state)[0], first);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(clips(&app.state)[0], edited);
        crate::history::undo(&mut app.state).unwrap();
    }
}

#[test]
fn playlist_clip_position_lock_menu_editing_and_roundtrip() {
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.project.channels[0].kind = ChannelKind::AudioClip;
    app.state.playlist.tool = PlTool::Draw;
    let source = ClipSource::Channel(app.state.project.channels[0].index);
    let first = Clip::new(0, 192, 0, source);
    let linked = Clip::new(0, 192, 1, source);
    arr_mut(&mut app.state).clips = vec![first.clone(), linked.clone()];

    let old = os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
    let old_project = os_flp::project::load(&os_flp::FlpFile::parse(&old).unwrap()).unwrap();
    assert!(old_project.arrangement().unwrap().clips.iter().all(|clip| !clip.position_locked));

    let grid = Rect::new(0.0, 0.0, 1200.0, 350.0);
    let rect = PGeom::new(&app.state, grid).clip_rect(&first);
    app.mouse = (rect.x + 12.0, rect.y + 4.0);
    press_grid(&mut app, grid, false);
    let command = app.state.playlist.popup.as_ref().unwrap().items.iter()
        .find(|item| item.label == "Lock clip position").unwrap().cmd.clone();
    run(&mut app, command.clone());
    assert_eq!(command, Cmd::ClipPositionLock(0));
    assert!(clips(&app.state)[0].position_locked);
    assert_eq!(clips(&app.state)[1], linked);

    assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Lock clip position"));
    assert_eq!(clips(&app.state)[0], first);
    assert_eq!(crate::history::redo(&mut app.state).as_deref(), Some("Lock clip position"));
    let locked = clips(&app.state)[0].clone();
    app.state.playlist.sel = vec![0];
    app.alt = true;
    for x in [rect.cx(), rect.right() - 0.5] {
        app.mouse = (x, rect.cy());
        press_grid(&mut app, grid, false);
        assert!(app.drag.is_none());
    }
    press_grid(&mut app, grid, true);
    assert_eq!(clips(&app.state), &[locked.clone(), linked.clone()]);
    assert_eq!(slice(&mut app.state, 96, 0, 0), 0);
    assert_eq!(run(&mut app, Cmd::ShiftTime(1)).as_deref(), Some(CLIP_LOCK_MESSAGE));
    assert_eq!(run(&mut app, Cmd::ShiftTracks(1)).as_deref(), Some(CLIP_LOCK_MESSAGE));
    assert_eq!(run(&mut app, Cmd::Cut).as_deref(), Some(CLIP_LOCK_MESSAGE));
    assert_eq!(run(&mut app, Cmd::Delete).as_deref(), Some(CLIP_LOCK_MESSAGE));
    assert_eq!(insert_space(&mut app.state), (0, 0));
    assert_eq!(clips(&app.state), &[locked.clone(), linked.clone()]);
    app.drag = None;

    crate::workspace_visibility::toggle(CLIP_LOCK_VISIBILITY);
    let menu = clip_menu(&app.state, 0, 0.0, 0.0);
    assert!(!menu.items.iter().any(|item| item.cmd == command));
    assert_eq!(clips(&app.state)[0], locked);
    crate::workspace_visibility::toggle(CLIP_LOCK_VISIBILITY);

    let stored = os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
    let mut reopened = App::new(None);
    *reopened.state.project = os_flp::project::load(&os_flp::FlpFile::parse(&stored).unwrap()).unwrap();
    assert!(clips(&reopened.state)[0].position_locked);
    assert!(!clips(&reopened.state)[1].position_locked);
    assert!(clip_menu(&reopened.state, 0, 0.0, 0.0).items.iter()
        .any(|item| item.cmd == command && item.mark == Mark::Check(true)));

    reopened.state.playlist.sel = vec![0];
    copy(&mut reopened.state);
    reopened.state.playlist.pos = 384;
    paste(&mut reopened.state);
    assert_eq!(clips(&reopened.state).len(), 3);
    assert!(!clips(&reopened.state)[2].position_locked);
    assert_eq!(clips(&reopened.state)[2].source, clips(&reopened.state)[0].source);

    run(&mut reopened, command);
    assert!(!clips(&reopened.state)[0].position_locked);
    reopened.state.playlist.sel = vec![0];
    assert!(run(&mut reopened, Cmd::ShiftTime(1)).is_none());
    assert!(clips(&reopened.state)[0].position > 0);
    assert_eq!(clips(&reopened.state)[1].position, 0);
}

/// Slice only the editable layer on each displayed row; hidden automation and audio
/// underneath an active automation overlay are independent editing surfaces.
pub fn slice(s: &mut State, tick: u32, t0: u16, t1: u16) -> usize {
    let g=PGeom::new(s,Rect::new(0.,0.,1.,1.));
    let hit: Vec<usize> = clips(s).iter().enumerate().filter(|(_, c)| {
        if c.position_locked || c.position>=tick || c.end()<=tick || compound::is_collapsed(s, c) {return false;}
        let is_auto=source_kind(s,c.source)==PickKind::Automation;
        let Some(row) = g.displayed_track(c) else { return false };
        g.rows.between(row,t0,t1) && !track_info(s,row).is_some_and(|t|t.locked || t.frozen.is_some())
            && (is_auto || !g.automation_views.contains_key(&row))
    }).map(|(i, _)| i).collect();
    if let Err(message) = crate::clip_effects::check_placements(s, hit.iter().map(|&i| clips(s)[i].source)) {
        s.message = Some(message.into());
        return 0;
    }
    for &i in &hit { split_at(s, i, tick); }
    hit.len()
}

/// Move the content of a clip by `dt` ticks inside it (Slip tool).
pub fn slip(s: &mut State, i: usize, orig: &Clip, dt: i64) {
    let (w0, w1) = play_window_for(s, orig);
    let rev = orig.reversed() && source_kind(s, orig.source) == PickKind::Audio;
    // Both ways by the clip's own ticks: the Tempo track may say otherwise of those before it; a reversed clip's
    // content moves right when its window moves later in the sample.
    let d = clip_to_src(s, orig, dt as f64) * if rev { 1.0 } else { -1.0 };
    let (mut a, mut b) = (w0 + d, w1 + d);
    if a < 0.0 {
        b -= a;
        a = 0.0;
    }
    if let Some(end) = clip_sample_ms(s, orig).filter(|&end| rev && b > end) {
        a = (a - (b - end)).max(0.0);
        b = end;
    }
    if let Some(c) = arr_mut(s).clips.get_mut(i) {
        c.window = Some((a, b));
    }
    s.piano.dirty = true;
}

/// Resize from the right: the window end follows the length.
pub fn resize_right(s: &mut State, i: usize, orig: &Clip, len: u32) {
    let (w0, w1) = play_window_for(s, orig);
    let rev = orig.reversed() && source_kind(s, orig.source) == PickKind::Audio;
    let span = clip_to_src(s, orig, f64::from(len));
    let (w, len) = if rev {
        let start = crate::playlist_controls::zero_crossing(s, orig.source, (w1 - span).max(0.0)).min(w1).max(0.0);
        let len = clip_ticks(s, orig, w1 - start).round().max(1.0) as u32;
        ((start, w1), len)
    } else {
        let end = crate::playlist_controls::zero_crossing(s, orig.source, w0 + span);
        let len = clip_ticks(s, orig, end - w0).round().max(1.0) as u32;
        ((w0, end), len)
    };
    // An audio clip without trims plays its whole sample (`fit_audio`), and an uncut pattern clip its whole pattern
    // whatever its length (spec: audio/song-structure.md): resized, either gets a window and plays only that. An
    // unset automation window already means "from the start for the clip's length".
    let cuts = match orig.source {
        ClipSource::Pattern(_) => true,
        ClipSource::Channel(_) => source_kind(s, orig.source) == PickKind::Audio,
    };
    let shortens_automation = len < orig.length && source_kind(s, orig.source) == PickKind::Automation;
    if let Some(c) = arr_mut(s).clips.get_mut(i) {
        c.length = len.max(1);
        c.window = if orig.window.is_some() || cuts || shortens_automation { Some(w) } else { None };
    }
    s.piano.dirty = true;
}

/// Stretch mode (§9b): an audio clip resized to `len` ticks at `pos` keeps showing the same part of its sample: its
/// channel's stretch time becomes the whole sample's stretched length times the new / old clip length, the multiplier
/// back at 1, the method and pitch kept (FL does this). False when not stretching.
pub fn stretch_clip(s: &mut State, i: usize, orig: &Clip, pos: u32, len: u32) -> bool {
    if s.playlist.stretch && matches!(orig.source,ClipSource::Pattern(_)) {
        let rate=(orig.pattern_rate()*f64::from(orig.length.max(1))/f64::from(len.max(1))).clamp(1./64.,64.);
        let length=(f64::from(orig.length.max(1))*orig.pattern_rate()/rate).round().max(1.) as u32;
        let source_window=window(s,orig);
        if let Some(c)=arr_mut(s).clips.get_mut(i){c.pattern_speed=rate;c.length=length;c.position=if pos!=orig.position{orig.end().saturating_sub(length)}else{pos};c.window=Some(source_window);}
        s.piano.dirty=true;return true;
    }

    if let ClipSource::Channel(id)=orig.source {if s.project.channels.iter().any(|c|c.index==id && crate::ara::is(c)) {
        s.message=Some("Use Trim mode for this ARA clip; edit timing in the ARA editor".into());return false;
    }}
    let ClipSource::Channel(ch) = orig.source else { return false };
    let Some(&(_, base)) = s.playlist.stretch_base.iter().find(|b| b.0 == ch) else { return false };
    if let Some(map) = clip_tempo(s, orig.source) {
        // By the Tempo track a sample lasts seconds: `base` times its own length, and as much longer as the clip.
        let at = if pos != orig.position { orig.end().saturating_sub(len) } else { pos };
        let longer = map.seconds_in(at, f64::from(len)) / map.seconds_in(orig.position, f64::from(orig.length.max(1)));
        if let Some(c) = s.project.channels.iter_mut().find(|c| c.index == ch) {
            c.sound.stretch[2] = ((base * longer).clamp(1.0 / 64.0, 64.0).log2() * 10000.0).round() as i32 as u32;
        }
        if let Some(c) = arr_mut(s).clips.get_mut(i) {
            (c.position, c.length) = (at, len);
        }
        s.piano.dirty = true;
        return true;
    }
    // Up to Lemon Sampler's longest TIME.
    let beats = (base * f64::from(len) / f64::from(orig.length.max(1))).clamp(1.0 / 192.0, 4096.0);
    if let Some(c) = s.project.channels.iter_mut().find(|c| c.index == ch) {
        c.sound.set_stretch_time(beats);
    }
    // The length that time allows (clamped), the window unchanged.
    let len = (f64::from(orig.length) * beats / base).round().max(1.0) as u32;
    let end = orig.position + orig.length;
    if let Some(c) = arr_mut(s).clips.get_mut(i) {
        c.length = len;
        c.position = if pos != orig.position { end.saturating_sub(len) } else { pos };
    }
    s.piano.dirty = true;
    true
}

/// Resize from the left (trim start): the content stays in place (§2a).
pub fn resize_left(s: &mut State, i: usize, orig: &Clip, dt: i64) {
    let (w0, w1) = play_window_for(s, orig);
    let rev = orig.reversed() && source_kind(s, orig.source) == PickKind::Audio;
    let rate = clip_to_src(s, orig, 1.0);
    // The window start may not go below the source start; a reversed clip's left edge is its window's end, which
    // may not go past the sample's end (when its length is known).
    let room = if rev { clip_sample_ms(s, orig).map_or(f64::INFINITY, |end| (end - w1).max(0.0)) } else { w0 };
    let min_dt = if room.is_finite() && rate > 0.0 { -(room / rate).floor() as i64 } else if room.is_finite() { 0 } else { i64::MIN };
    let dt = dt.max(min_dt).max(-i64::from(orig.position)).min(i64::from(orig.length) - 1);
    let raw = if rev { (w1 - clip_to_src(s, orig, dt as f64)).max(0.0) } else { (w0 + clip_to_src(s, orig, dt as f64)).max(0.0) };
    let snapped = crate::playlist_controls::zero_crossing(s, orig.source, raw);
    let dt = (if rev { clip_ticks(s, orig, w1 - snapped) } else { clip_ticks(s, orig, snapped - w0) }).round() as i64;
    let dt = dt.max(min_dt).max(-i64::from(orig.position)).min(i64::from(orig.length) - 1);
    let d = clip_to_src(s, orig, dt as f64);
    let w = if rev { (w0, (w1 - d).max(w0)) } else { ((w0 + d).max(0.0), w1) };
    let is_automation = source_kind(s, orig.source) == PickKind::Automation;
    if let Some(c) = arr_mut(s).clips.get_mut(i) {
        c.position = (i64::from(orig.position) + dt) as u32;
        c.length = (i64::from(orig.length) - dt) as u32;
        c.window = if dt == 0 && orig.window.is_none() && is_automation { None } else { Some(w) };
    }
    s.piano.dirty = true;
}

/// What clip `i` of `count` is known by as it glides (`Motion::clip_glide`). Clips deleted or added change the count,
/// so a glide doesn't pass to the clip that takes the index.
pub fn glide_key(i: usize, count: usize) -> u64 {
    crate::motion::key(("clip glide", i, count))
}

/// `c` as drawn with its edges `left` and `right` px from where they are, for a resize on its way
/// (spec: ui/animations.md §4.10). The window goes with the edges, as in [`resize_left`] and [`resize_right`], so that
/// the content stays put.
pub fn with_edges(s: &State, g: &PGeom, c: &Clip, left: f32, right: f32) -> Clip {
    let dl = f64::from(left / g.ppt).round() as i64;
    let dr = f64::from(right / g.ppt).round() as i64;
    let end = (i64::from(c.end()) + dr).max(1);
    let pos = (i64::from(c.position) + dl).clamp(0, end - 1);
    let mut drawn = c.clone();
    drawn.position = pos as u32;
    drawn.length = (end - pos) as u32;
    if c.window.is_some() || dl != 0 {
        let (w0, w1) = play_window_for(s, c);
        let at = |tick: i64| clip_to_src(s, c, (tick - i64::from(c.position)) as f64);
        drawn.window = Some(if c.reversed() {
            ((w1 - at(end)).max(0.0), (w1 - at(pos)).max(0.0))
        } else {
            ((w0 + at(pos)).max(0.0), w1 + at(end) - at(i64::from(c.end())))
        });
    }
    drawn
}

/// Ctrl+B: duplicate the selection right after itself, or by the time selection's length.
pub fn duplicate(s: &mut State) {
    if s.playlist.sel.is_empty() {
        return;
    }
    let idx = copy_indices(s, targets(s));
    let cs: Vec<Clip> = idx.iter().filter_map(|&i| clips(s).get(i).cloned()).collect();
    let (Some(a), Some(b)) = (cs.iter().map(|c| c.position).min(), cs.iter().map(Clip::end).max()) else { return };
    if cs.iter().any(|c| frozen_clip(s, c)) {
        s.message = Some(FROZEN_EDIT_MESSAGE.into());
        return;
    }
    if let Err(message) = crate::clip_effects::check_placements(s, cs.iter().map(|c| c.source)) {
        s.message = Some(message.into());
        return;
    }
    snapshot(s);
    let span = match s.project.playlist_loop {
        Some((r0, r1)) if r1 > r0 => r1 - r0,
        _ => {
            // Whole bars, as FL duplicates sections.
            let bar = PGeom::new(s, Rect::new(0., 0., 1., 1.)).meter_at(a).0.bar;
            (b - a).div_ceil(bar) * bar
        }
    };
    let arr = arr_mut(s);
    let first = arr.clips.len();
    for c in cs {
        let mut n = c;
        n.position += span;
        n.position_locked = false;
        n.set_id(0);
        arr.clips.push(n);
    }
    let n = arr.clips.len();
    regroup_copies(s, first);
    s.playlist.sel = (first..n).collect();
    extend_linked_automation(s, first..n);
    if let Some((r0, r1)) = s.project.playlist_loop {
        s.project.playlist_loop = Some((r0 + span, r1 + span));
    }
    s.piano.dirty = true;
}

fn source_ids(s: &State, cs: &[Clip]) -> Vec<os_model::Id> {
    cs.iter()
        .map(|c| match c.source {
            ClipSource::Pattern(n) => s.project.patterns.iter().find(|p| p.number == n).map(|p| p.id).unwrap_or(os_model::Id::NONE),
            ClipSource::Channel(ch) => s.project.channel(ch).map(|c| c.id).unwrap_or(os_model::Id::NONE),
        })
        .collect()
}

pub fn copy(s: &mut State) {
    crate::control_ui::settle_ids(s);
    let idx = copy_indices(s, with_groups(s, s.playlist.sel.clone()));
    let cs: Vec<Clip> = idx.iter().filter_map(|&i| clips(s).get(i).cloned()).collect();
    s.playlist.clipboard_sources = source_ids(s, &cs);
    s.playlist.clipboard = cs;
}

/// Paste at the song position, anchoring to the selected lane in the attached view.
pub fn paste(s: &mut State) {
    let raw = s.playlist.clipboard.clone();
    let ids = s.playlist.clipboard_sources.clone();
    let mut cb = Vec::with_capacity(raw.len());
    for (i, mut clip) in raw.into_iter().enumerate() {
        let Some(&id) = ids.get(i) else {
            cb.push(clip);
            continue;
        };
        let mapped = match clip.source {
            ClipSource::Pattern(n) => {
                if id.0 == 0 {
                    s.project.patterns.iter().any(|p| p.number == n).then_some(ClipSource::Pattern(n))
                } else {
                    s.project.patterns.iter().find(|p| p.id.0 == id.0).map(|p| ClipSource::Pattern(p.number))
                }
            }
            ClipSource::Channel(ch) => {
                if id.0 == 0 {
                    s.project.channel(ch).map(|_| ClipSource::Channel(ch))
                } else {
                    s.project.channels.iter().find(|c| c.id.0 == id.0).map(|c| ClipSource::Channel(c.index))
                }
            }
        };
        if let Some(source) = mapped {
            clip.source = source;
            cb.push(clip);
        }
    }
    if cb.is_empty() {
        if !s.playlist.clipboard.is_empty() {
            s.message = Some("The copied clips' patterns or channels are gone.".into());
        }
        return;
    }
    let Some(first) = cb.iter().map(|c| c.position).min() else { return };
    if let Err(message) = crate::clip_effects::check_placements(s, cb.iter().map(|c| c.source)) {
        s.message = Some(message.into());
        return;
    }
    let at = s.playlist.pos;
    let mut placed: Vec<_> = cb.into_iter().map(|clip| (clip.track, clip)).collect();
    if crate::attached_mixer::active(s) {
        let rows = Rows::new(s);
        let first_row = placed.iter().map(|(_, c)| rows.rank(c.track)).min().unwrap_or(0);
        let dest = rows.rank(s.playlist.track);
        for (_, clip) in &mut placed {
            let rank = dest + rows.rank(clip.track) - first_row;
            if rank >= TRACKS { return; }
            clip.track = rows.row(rank.into());
            if rows.strip(clip.track) || track_info(s, clip.track).is_some_and(|t| t.locked) {
                return;
            }
        }
    }
    if placed.iter().any(|(_, clip)| frozen_clip(s, clip)) {
        s.message = Some(FROZEN_EDIT_MESSAGE.into());
        return;
    }
    snapshot_placement(s, "Playlist edit", placed.iter().map(|(_, clip)| clip.source));
    let start = clips(s).len();
    for (original_track, mut clip) in placed {
        clip.position = at.saturating_add(clip.position - first);
        clip.position_locked = false;
        clip.set_id(0);
        // Keep the copied source and its routing when pasting back to its own lane.
        let route_to_lane = clip.track != original_track;
        push_placement(s, clip, route_to_lane);
    }
    let n = clips(s).len();
    regroup_copies(s, start);
    s.playlist.sel = (start..n).collect();
    extend_linked_automation(s, start..n);
    s.piano.dirty = true;
}

/// Ctrl+Insert, and Ctrl+Alt+Insert (Slice and insert space, spec: ui/playlist-chop.md §2): insert the time
/// selection's length of empty space at its start (all tracks), slicing the clips that cross it; without a time
/// selection, one bar at the song position (§5, OS).
pub fn insert_space(s: &mut State) -> (u32, u32) {
    let (r0, r1) = s.project.playlist_loop.filter(|r| r.1 > r.0).unwrap_or_else(|| (s.playlist.pos, s.playlist.pos + bar(s)));
    if clips(s).iter().any(|clip| clip.end() > r0 && placement_locked(s, clip)) {
        s.message = Some(CLIP_LOCK_MESSAGE.into());
        return (r0, r0);
    }
    if clips(s).iter().any(|clip| clip.end() > r0 && frozen_clip(s, clip)) {
        s.message = Some(FROZEN_EDIT_MESSAGE.into());
        return (r0, r0);
    }
    let len = r1 - r0;
    let ids: Vec<usize> = clips(s).iter().enumerate().filter(|(_, c)| c.position < r0 && c.end() > r0).map(|(i, _)| i).collect();
    if let Err(message) = crate::clip_effects::check_placements(s, ids.iter().map(|&i| clips(s)[i].source)) {
        s.message = Some(message.into());
        return (r0, r0);
    }
    if let Err(message) = regions::time_edit(s,r0,r1,true) {
        s.message = Some(message.into());
        return (r0, r0);
    }
    for i in ids {
        split_at(s, i, r0);
    }
    let arr = arr_mut(s);
    for c in &mut arr.clips {
        if c.position >= r0 {
            c.position += len;
        }
    }
    for m in &mut arr.markers {
        if m.position >= r0 {
            m.position += len;
        }
    }
    s.piano.dirty = true;
    (r0, r1)
}

/// Ctrl+Delete: remove the time selection and pull later clips left.
pub fn delete_space(s: &mut State) -> bool {
    let Some((r0, r1)) = s.project.playlist_loop.filter(|r| r.1 > r.0) else { return false };
    if clips(s).iter().any(|clip| clip.end() > r0 && placement_locked(s, clip)) {
        s.message = Some(CLIP_LOCK_MESSAGE.into());
        return false;
    }
    if clips(s).iter().any(|clip| clip.end() > r0 && frozen_clip(s, clip)) {
        s.message = Some(FROZEN_EDIT_MESSAGE.into());
        return false;
    }
    let len = r1 - r0;
    // Only a clip crossing both edges still has two placements after the middle is removed.
    let cuts = clips(s).iter().filter(|c| c.position < r0 && c.end() > r1).map(|c| c.source);
    if let Err(message) = crate::clip_effects::check_placements(s, cuts) {
        s.message = Some(message.into());
        return false;
    }
    if let Err(message) = regions::time_edit(s,r0,r1,false) {
        s.message = Some(message.into());
        return false;
    }
    // Cut clips at both edges, drop what lies inside, move the rest.
    for t in [r0, r1] {
        let ids: Vec<usize> = clips(s).iter().enumerate().filter(|(_, c)| c.position < t && c.end() > t).map(|(i, _)| i).collect();
        for i in ids {
            split_at(s, i, t);
        }
    }
    let inside: Vec<usize> = clips(s).iter().enumerate().filter(|(_, c)| c.position >= r0 && c.end() <= r1).map(|(i, _)| i).collect();
    remove(s, inside);
    let arr = arr_mut(s);
    for c in &mut arr.clips {
        if c.position >= r1 {
            c.position -= len;
        }
    }
    arr.markers.retain(|m| m.position < r0 || m.position >= r1);
    for m in &mut arr.markers {
        if m.position >= r1 {
            m.position -= len;
        }
    }
    s.playlist.sel.clear();
    s.piano.dirty = true;
    true
}

/// Shift+Up / Down: move the selected clips' tracks (or the selected track) and their clips by `d`, swapping with
/// the neighbours (track names, colours and states go along).
pub fn shift_tracks(s: &mut State, d: i32) {
    let rows=Rows::new(s);
    let sel = s.playlist.sel.clone();
    if !sel.is_empty() {
        let arr = arr_mut(s);
        let lo = sel.iter().filter_map(|&i| arr.clips.get(i)).map(|c| i32::from(rows.rank(c.track))).min().unwrap_or(0);
        let hi = sel.iter().filter_map(|&i| arr.clips.get(i)).map(|c| i32::from(rows.rank(c.track))).max().unwrap_or(0);
        if lo + d < 0 || hi + d >= i32::from(TRACKS) {
            return;
        }
        let targets: Vec<_> = sel.iter().filter_map(|&i| {
            let c = arr.clips.get(i)?;
            Some((i, rows.row(i32::from(rows.rank(c.track)) + d)))
        }).collect();
        if crate::attached_mixer::active(s) && targets.iter().any(|&(_, row)| !attached_destination_editable(s, &rows, row)) {
            return;
        }
        for (i, row) in targets {
            crate::attached_mixer::pin_lane(s, row);
            arr_mut(s).clips[i].track = row;
            crate::attached_mixer::route_placement(s, i);
        }
        s.piano.dirty = true;
        return;
    }
    let row = move_track(s, rows.row(i32::from(rows.rank(s.playlist.track))), d);
    s.playlist.track = row;
}

/// Move one playlist row up or down (`d` is -1 or 1), keeping folders and groups whole. A member moves
/// inside its group and stays put at the group's edge; a leader moves its whole family; a loose track
/// passes a whole family. Returns the row's new number.
pub fn move_track(s: &mut State, t: u16, d: i32) -> u16 {
    arr_mut(s);
    if d == 0 || t >= TRACKS || track_info(s, t).is_none() {
        return t;
    }
    let end_of = |s: &State, r: u16| {
        let mut e = r + 1;
        while e < TRACKS && track_info(s, e).is_some_and(|x| x.grouped) {
            e += 1;
        }
        e
    };
    let info = track_info(s, t).unwrap();
    if info.grouped {
        let root = group_track(s, t).unwrap_or(t);
        let end = end_of(s, root);
        let u = i32::from(t) + d;
        if u <= i32::from(root) || u >= i32::from(end) {
            return t;
        }
        let u = u as u16;
        let mut order: Vec<u16> = (0..TRACKS).collect();
        order.swap(t as usize, u as usize);
        return apply_track_order(s, &order, t, &[], &[]);
    }
    let end = end_of(s, t);
    if end > t + 1 {
        let u = i32::from(t) + d;
        if u < 0 || u >= i32::from(TRACKS) {
            return t;
        }
        let target = if d > 0 {
            end
        } else {
            group_track(s, u as u16).unwrap_or(u as u16)
        };
        if target >= TRACKS {
            return t;
        }
        return reorder_track(s, t, target);
    }
    let u = i32::from(t) + d;
    if u < 0 || u >= i32::from(TRACKS) || track_info(s, u as u16).is_none() {
        return t;
    }
    let u = u as u16;
    let u_info = track_info(s, u).unwrap();
    if u_info.grouped || end_of(s, u) > u + 1 {
        return reorder_track(s, t, group_track(s, u).unwrap_or(u));
    }
    let mut order: Vec<u16> = (0..TRACKS).collect();
    order.swap(t as usize, u as usize);
    apply_track_order(s, &order, t, &[], &[])
}

/// Move a track family as one block, retaining clip identity, routing and automation links.
pub fn reorder_track(s: &mut State, row: u16, target: u16) -> u16 {
    arr_mut(s);
    let root=group_track(s,row).unwrap_or(row);
    let end=|s:&State,r:u16| {let mut e=r+1;while e<TRACKS && track_info(s,e).is_some_and(|t|t.grouped){e+=1;}e};
    let mut family:Vec<u16>=(root..end(s,root)).collect();
    let mut automation=Vec::new();
    for &r in &family {automation.extend(automation_channels(s,r));}
    automation.extend(s.playlist.automation_owners.iter().filter(|(_,r)|family.contains(r)).map(|(ch,_)|*ch));
    for r in 0..TRACKS {
        if family.contains(&r) || track_info(s,r).is_some_and(|t|t.grouped) {continue;}
        let cs:Vec<_>=clips(s).iter().filter(|c|c.track==r).collect();
        if !cs.is_empty() && cs.iter().all(|c|!c.independent_automation && matches!(c.source,ClipSource::Channel(ch) if automation.contains(&ch) && s.project.automation(ch).is_some())) {
            family.extend(r..end(s,r));
        }
    }
    family.sort_unstable();
    if family.iter().any(|&row| track_info(s, row).is_some_and(|track| track.locked)) {
        s.message = Some("Unlock the Playlist track before moving it.".into());
        return root;
    }
    if family.contains(&target) {return root;}
    let dst=group_track(s,target).unwrap_or(target);
    let boundary=if target>root {end(s,dst)}else{dst};
    let mut order:Vec<u16>=(0..TRACKS).filter(|r|!family.contains(r)).collect();
    let at=order.iter().position(|r|*r>=boundary).unwrap_or(order.len());
    order.splice(at..at,family.iter().copied());
    if order.iter().enumerate().all(|(i,&r)|i==r as usize){return root;}
    apply_track_order(s,&order,root,&family,&automation)
}

fn apply_track_order(s:&mut State,order:&[u16],root:u16,family:&[u16],automation:&[u16])->u16 {
    s.playlist.folder_motion.clear();
    crate::attached_mixer::clear(s);
    let mut map=vec![0u16;TRACKS as usize];
    for (new,&old) in order.iter().enumerate(){map[old as usize]=new as u16;}
    let remap=|r:u16|map.get(r as usize).copied().unwrap_or(r);
    s.playlist.header_selection=s.playlist.header_selection.iter().map(|&t|remap(t)).collect();
    s.playlist.header_anchor=s.playlist.header_anchor.map(remap);
    s.playlist.vocal.row=s.playlist.vocal.row.map(remap);
    let arr=arr_mut(s);
    let old=arr.tracks.clone();
    arr.attached_order.iter_mut().for_each(|r| *r=remap(*r));
    arr.tracks=order.iter().enumerate().map(|(i,&r)|PlaylistTrack {number:i as u32+1,..old[r as usize].clone()}).collect();
    for c in &mut arr.clips {
        // An associated automation sharing another row travels with its owner,
        // without pulling unrelated clips from that shared row along.
        c.track=if !c.independent_automation && !family.contains(&c.track) && matches!(c.source,ClipSource::Channel(ch) if automation.contains(&ch)) {remap(root)}else{remap(c.track)};
    }
    for t in &mut arr.tracks{if let Some(frozen)=&mut t.frozen{for c in frozen{c.track=remap(c.track);}}}
    let number=arr.number;
    for v in &mut s.project.instrument_lanes {if v.1==number {v.2=remap(v.2);}}
    s.playlist.automation_last=std::mem::take(&mut s.playlist.automation_last).into_iter().map(|(r,ch)|(remap(r),ch)).collect();
    s.playlist.automation_views=std::mem::take(&mut s.playlist.automation_views).into_iter().map(|(r,ch)|(remap(r),ch)).collect();
    for r in s.playlist.automation_owners.values_mut(){*r=remap(*r);}
    for r in s.playlist.sampler_rows.values_mut(){*r=remap(*r);}
    if let Some((r,states))=&mut s.playlist.solo {
        *r=remap(*r);let old=states.clone();
        for (i,&r) in order.iter().enumerate(){if let (Some(dst),Some(src))=(states.get_mut(i),old.get(r as usize)){*dst=*src;}}
    }
    s.playlist.track=remap(root);
    s.playlist.last_header=None;
    s.piano.dirty=true;
    remap(root)
}

/// Swap two tracks with their clips.
pub fn swap_tracks(s: &mut State, a: u16, b: u16) {
    crate::attached_mixer::clear(s);
    s.playlist.vocal.row=s.playlist.vocal.row.map(|r|if r==a{b}else if r==b{a}else{r});
    s.playlist.header_selection.clear();s.playlist.header_anchor=None;
    let number=arr_mut(s).number;
    for v in &mut s.project.instrument_lanes {if v.1==number {if v.2==a{v.2=b;}else if v.2==b{v.2=a;}}}
    let arr = arr_mut(s);
    for row in &mut arr.attached_order { if *row == a { *row = b; } else if *row == b { *row = a; } }
    let (ta, tb) = (arr.tracks[usize::from(a)].clone(), arr.tracks[usize::from(b)].clone());
    arr.tracks[usize::from(a)] = PlaylistTrack { number: ta.number, ..tb };
    arr.tracks[usize::from(b)] = PlaylistTrack { number: tb.number, ..ta };
    for c in &mut arr.clips {
        if c.track == a {
            c.track = b;
        } else if c.track == b {
            c.track = a;
        }
    }
    s.piano.dirty = true;
}

/// Insert an empty track at `t` (the rest move down; the last track's clips stay on it).
pub fn insert_track(s: &mut State, t: u16) {
    if t >= TRACKS { return; }
    let count = track_count(s);
    reveal_track(s, t.max(count));
    crate::attached_mixer::clear(s);
    s.playlist.header_selection.clear();s.playlist.header_anchor=None;
    let shift = |r:u16| if r>=t {r.saturating_add(1).min(TRACKS-1)} else {r};
    s.playlist.vocal.row=s.playlist.vocal.row.map(shift);
    s.playlist.automation_last=std::mem::take(&mut s.playlist.automation_last).into_iter().map(|(r,ch)|(shift(r),ch)).collect();
    s.playlist.automation_views=std::mem::take(&mut s.playlist.automation_views).into_iter().map(|(r,ch)|(shift(r),ch)).collect();
    for r in s.playlist.automation_owners.values_mut(){*r=shift(*r);}
    for r in s.playlist.sampler_rows.values_mut(){*r=shift(*r);}
    s.playlist.track=shift(s.playlist.track);
    if let Some((r,states))=&mut s.playlist.solo { *r=shift(*r); if (t as usize)<states.len() {states.insert(t as usize,true);states.pop();} }

    let number=arr_mut(s).number;
    for v in &mut s.project.instrument_lanes {if v.1==number&&v.2>=t&&v.2<TRACKS-1 {v.2+=1;}}
    let arr = arr_mut(s);
    for c in &mut arr.clips {
        if c.track >= t && c.track < TRACKS - 1 {
            c.track += 1;
        }
    }
    arr.attached_order.retain_mut(|r| { if *r == TRACKS - 1 { false } else { *r = shift(*r); true } });
    let n = arr.tracks.len();
    for k in (usize::from(t) + 1..n).rev() {
        let prev = arr.tracks[k - 1].clone();
        arr.tracks[k] = PlaylistTrack { number: arr.tracks[k].number, ..prev };
    }
    arr.tracks[usize::from(t)] = PlaylistTrack::new(u32::from(t) + 1);
    for track in &mut arr.tracks {
        if let Some(clips) = &mut track.frozen {
            for clip in clips { clip.track = shift(clip.track); }
        }
    }
    s.piano.dirty = true;
}

/// Delete track `t` with its clips (the rest move up).
pub fn delete_track(s: &mut State, t: u16) {
    let count = track_count(s);
    if t >= count { return; }
    if track_info(s, t).is_some_and(|track| track.locked) {
        s.message = Some("Unlock the Playlist track before deleting it.".into());
        return;
    }
    arr_mut(s).visible_tracks = Some(count - 1);
    crate::attached_mixer::clear(s);
    // Deleting a folder header preserves unselected children without joining the preceding group.
    if is_group_track(s,t)&&track_info(s,t+1).is_some_and(|r|r.grouped){arr_mut(s).tracks[t as usize+1].grouped=false;}
    if s.playlist.solo.as_ref().is_some_and(|(row,_)|*row==t){end_solo(s);}
    let remap=|r:u16|if r==t{None}else{Some(if r>t{r-1}else{r})};
    s.playlist.automation_last=std::mem::take(&mut s.playlist.automation_last).into_iter().filter_map(|(r,ch)|remap(r).map(|r|(r,ch))).collect();
    s.playlist.automation_views=std::mem::take(&mut s.playlist.automation_views).into_iter().filter_map(|(r,ch)|remap(r).map(|r|(r,ch))).collect();
    s.playlist.automation_owners.retain(|_,r|if let Some(next)=remap(*r){*r=next;true}else{false});
    s.playlist.sampler_rows.retain(|_,r|if let Some(next)=remap(*r){*r=next;true}else{false});
    s.playlist.track=remap(s.playlist.track).unwrap_or(t.saturating_sub(1));
    if let Some((row,states))=&mut s.playlist.solo{*row=remap(*row).unwrap_or(0);if(t as usize)<states.len(){states.remove(t as usize);states.push(true);}}
    if s.playlist.vocal.row == Some(t) { crate::vocal::resize::restore(s); }
    s.playlist.vocal.row = s.playlist.vocal.row.and_then(remap);
    s.playlist.header_selection.clear();s.playlist.header_anchor=None;
    let number=arr_mut(s).number;
    let gone: Vec<usize> = clips(s).iter().enumerate().filter(|(_, c)| c.track == t).map(|(i, _)| i).collect();
    remove(s, gone);
    s.project.instrument_lanes.retain(|v|v.1!=number||v.2!=t);
    for v in &mut s.project.instrument_lanes {if v.1==number&&v.2>t{v.2-=1;}}

    let arr = arr_mut(s);
    for c in &mut arr.clips {
        if c.track > t {
            c.track -= 1;
        }
    }
    arr.attached_order.retain_mut(|r| if let Some(next) = remap(*r) { *r=next; true } else { false });
    let n = arr.tracks.len();
    for k in usize::from(t)..n - 1 {
        let next = arr.tracks[k + 1].clone();
        arr.tracks[k] = PlaylistTrack { number: arr.tracks[k].number, ..next };
    }
    arr.tracks[n - 1] = PlaylistTrack::new(n as u32);
    for track in &mut arr.tracks{if let Some(clips)=&mut track.frozen{for c in clips{if c.track>t{c.track-=1;}}}}
    s.piano.dirty = true;
}

/// Track LED: mute / unmute only this track. During a solo the other tracks stay as they are and the solo is over (its
/// saved states are forgotten), with "Restore previous state after solo" on or off, as in the channel rack and the
/// mixer: unmuting a second track after a solo leaves both on.
pub fn toggle_track(s: &mut State, t: u16) {
    s.playlist.solo = None;
    let arr = arr_mut(s);
    if let Some(tr) = arr.tracks.get_mut(usize::from(t)) {
        tr.enabled = !tr.enabled;
    }
    s.piano.dirty = true;
}

pub const SOLO_BUTTON_VISIBILITY: &str = "visible_playlist-solo-selection";

/// Ctrl+click / right-click on the LED: solo the track (others muted); again ends the solo (see [`end_solo`]).
pub fn toggle_solo(s: &mut State, t: u16) {
    // A solo no longer in effect (another arrangement shown, tracks moved or an undo since) is over: its saved states
    // belong to the tracks as they were.
    if !solo_in_effect(s) {
        s.playlist.solo = None;
    }
    let keep=solo_keep(s,t);
    if s.playlist.solo.is_some() {
        let same_group = s.project.arrangement().is_some_and(|arrangement| arrangement.tracks.iter().enumerate()
            .all(|(i, track)| track.enabled == keep.contains(&(i as u16))));
        end_solo(s);
        if same_group { return; }
    }
    let arr = arr_mut(s);
    let states: Vec<bool> = arr.tracks.iter().map(|t| t.enabled).collect();
    for (k, tr) in arr.tracks.iter_mut().enumerate() {
        tr.enabled = keep.contains(&(k as u16));
    }
    s.playlist.solo = Some((t, states));
    s.piano.dirty = true;
}

/// Whether track `t` is the one soloed, for its header's solo button.
pub fn soloed(s: &State, t: u16) -> bool {
    s.playlist.solo.as_ref().is_some_and(|(row, _)| *row == t) && {
        let keep = solo_keep(s, t);
        s.project.arrangement().is_some_and(|a| a.tracks.iter().enumerate().all(|(k, r)| r.enabled == keep.contains(&(k as u16))))
    }
}

/// Whether the last solo still holds: its track alone on, in a playlist of as many tracks as when it started.
fn solo_in_effect(s: &mut State) -> bool {
    let Some((t, states)) = s.playlist.solo.clone() else { return false };
    let keep = solo_keep(s, t);
    let arr = arr_mut(s);
    arr.tracks.len() == states.len() && arr.tracks.iter().enumerate().all(|(k, tr)| tr.enabled == keep.contains(&(k as u16)))
}

/// The tracks a solo of `t` leaves on: its folder's members, a group's tracks and a member's group track.
fn solo_keep(s: &State, t: u16) -> Vec<u16> {
    solo_rows(s, &folder_members(s, t))
}

pub(crate) fn solo_rows(s: &State, chosen: &[u16]) -> Vec<u16> {
    let mut keep=chosen.to_vec();
    for &row in chosen{if is_group_track(s,row){keep.extend((row+1..TRACKS).take_while(|&r|track_info(s,r).is_some_and(|r|r.grouped)));}if let Some(parent)=group_track(s,row).filter(|_| crate::comping::parent(s,row).is_none()){keep.push(parent);}}
    keep
}

/// Unsolo: every track on, or, with "Restore previous state after solo" on, the states from before the solo (spec:
/// ui/settings-choices.md "Miscellaneous").
fn end_solo(s: &mut State) {
    if let Some((row, states)) = s.playlist.solo.take() {
        let back = crate::comping::parent(s,row).is_some() || track_info(s,row).is_some_and(|t|t.comp.is_some()) || crate::prefs::check(&crate::prefs::RESTORE_AFTER_SOLO);
        let arr = arr_mut(s);
        for (k, tr) in arr.tracks.iter_mut().enumerate() {
            tr.enabled = !back || states.get(k).copied().unwrap_or(tr.enabled);
        }
        s.piano.dirty = true;
    }
}

/// Keeps a clip-effect insert owned by `new` when `old` is replaced (or adds `new` when another clip still plays `old`).
pub(crate) fn transfer_clip_fx_owner(s: &mut State, old: u16, new: u16) {
    let Some(pos) = s.project.clip_fx_channels.iter().position(|&c| c == old) else { return };
    let used_elsewhere = s.project.arrangements.iter().any(|a| {
        a.clips.iter().any(|c| c.source == ClipSource::Channel(old))
            || a.tracks.iter().any(|t| t.frozen.as_ref().is_some_and(|clips| clips.iter().any(|c| c.source == ClipSource::Channel(old))))
    });
    if used_elsewhere {
        if !s.project.clip_fx_channels.contains(&new) {
            s.project.clip_fx_channels.push(new);
        }
    } else {
        s.project.clip_fx_channels[pos] = new;
    }
}

/// Make unique: an audio clip gets its own channel; a pattern clip gets its own pattern (§5).
pub fn make_unique(s: &mut State, i: usize) -> Option<u16> {
    let c = clips(s).get(i)?.clone();
    if let ClipSource::Channel(index) = c.source {
        if source_kind(s,c.source)!=PickKind::Audio {return None;}
        let row=s.project.channels.iter().position(|ch|ch.index==index)?;
        let mut ch=s.project.channels[row].clone();
        let next=s.project.channels.iter().map(|ch|ch.index).max().unwrap_or(0).checked_add(1)?;
        ch.index=next;
        ch.name=Some(crate::rack::clone_name(s,row));
        // Share the immutable source file, but give this slice independent sample settings
        // and mixer routing. Its clip window/offset and placement remain untouched.
        let row=s.project.channels.len();
        s.project.channels.push(ch);
        crate::vocal::clone_source(s,index,next);
        arr_mut(s).clips.get_mut(i)?.source=ClipSource::Channel(next);
        transfer_clip_fx_owner(s, index, next);
        s.playlist.source=Some(ClipSource::Channel(next));
        s.selected_channel=row;
        s.piano.dirty=true;
        return Some(next);
    }
    let ClipSource::Pattern(n) = c.source else { return None };
    let mut p = s.project.pattern(n).cloned().unwrap_or(os_model::Pattern { number: n, ..Default::default() });
    let next = s.project.patterns.iter().map(|p| p.number).max().unwrap_or(0).max(n).checked_add(1)?;
    let default = format!("Pattern {n}");
    let base = c.name.as_deref().or(p.name.as_deref()).unwrap_or(&default);
    let base = base.strip_prefix(&format!("{n} · ")).unwrap_or(&base);
    p.number = next;
    p.name = Some(format!("{next} · {base}"));
    s.project.patterns.push(p);
    if let Some(cl) = arr_mut(s).clips.get_mut(i) {
        cl.source = ClipSource::Pattern(next);
        cl.name = None;
    }
    s.playlist.source = Some(ClipSource::Pattern(next));
    s.pattern = next;
    s.piano.dirty = true;
    Some(next)
}

/// Makes audio clip `i` unique with an undo step, copying any unsaved Lemon Sampler edits into the new channel.
pub(crate) fn make_unique_audio_clip(app: &mut App, i: usize) -> Option<usize> {
    let live = live_sampler_state(&app.state.session.plugins, &app.state, i);
    snapshot_unique(&mut app.state);
    let new_id = make_unique(&mut app.state, i)?;
    let row = app.state.project.channels.iter().position(|c| c.index == new_id)?;
    if let Some(st) = live {
        crate::plugins::store_sampler(&mut app.state.project.channels[row], &st);
    }
    Some(row)
}

/// One undo step includes newly created channels/patterns as well as clip references.
fn snapshot_unique(s: &mut State) {
    use crate::history::{Snap,Tail};
    let extra=Snap::Several(vec![Snap::Tail(Box::new(Tail::now(s,s.project.channels.len()))),
        Snap::Patterns{patterns:s.project.patterns.clone(),current:s.pattern},Snap::Vocals(s.project.vocal_edits.clone()),
        Snap::ClipFxOwners(s.project.clip_fx_channels.clone())]);
    snapshot_with(s,"Make Unique",extra);
}

/// One undo step named `name` for an edit that changes the playlist and adds a channel at the end of the rack.
pub(crate) fn snapshot_new_channel(s: &mut State, name: &'static str) {
    arr_mut(s);
    let rack = crate::history::Snap::Rack(Box::new(crate::history::RackSide::now(s, s.project.channels.len())));
    let owners = crate::history::Snap::ClipFxOwners(s.project.clip_fx_channels.clone());
    crate::history::record(s, name, crate::history::Snap::Several(vec![crate::history::Snap::Playlist(Box::new(capture(s))), rack, owners]));
}

/// A new channel at the end of the rack: `ch` under the next free index. Returns its index.
pub(crate) fn push_channel(s: &mut State, mut ch: Channel) -> u16 {
    let index = s.project.channels.iter().map(|c| c.index + 1).max().unwrap_or(0);
    ch.id = os_model::Id::NONE;
    ch.index = index;
    s.project.channels.push(ch);
    index
}

/// The live hosted Lemon Sampler state of clip `i`, so Make Unique preserves edits made since the last save.
fn live_sampler_state(plugins: &crate::plugins::Plugins, s: &State, i: usize) -> Option<Vec<u8>> {
    let ClipSource::Channel(ch) = clips(s).get(i)?.source else { return None };
    let row = s.project.channels.iter().position(|c| c.index == ch)?;
    plugins
        .descriptor(row)
        .is_some_and(|d| d.name == crate::plugins::LEMON_SAMPLER)
        .then(|| plugins.state(row))
        .flatten()
}

/// Make unique on an audio clip: the clip gets a copy of its channel (sample and settings), named as a clone, so a
/// change to one channel no longer reaches the other's clips. One undo step.
pub fn make_unique_audio(s: &mut State, i: usize) -> Option<String> {
    let ClipSource::Channel(ch) = clips(s).get(i)?.source else { return None };
    let row = s.project.channels.iter().position(|c| c.index == ch)?;
    snapshot_new_channel(s, "Make unique");
    let name = crate::rack::clone_name(s, row);
    let mut copy = s.project.channels[row].clone();
    copy.name = Some(name.clone());
    let index = push_channel(s, copy);
    arr_mut(s).clips[i].source = ClipSource::Channel(index);
    transfer_clip_fx_owner(s, ch, index);
    s.playlist.source = Some(ClipSource::Channel(index));
    s.piano.dirty = true;
    Some(format!("Made unique: {name}"))
}

/// Make unique as sample on an audio clip: the clip as it sounds alone (its part of the sample, fades, gain and the
/// channel's settings) is rendered to a new WAV file beside the project (`Rendered/`, as Consolidate), with a channel of
/// its own; the clip plays all of it from then on, with no trims, fades or gain of its own. One undo step.
pub fn make_unique_sample(s: &mut State, i: usize) -> String {
    let Some(c) = clips(s).get(i).cloned() else { return "Make unique as sample: no clip".into() };
    let ClipSource::Channel(ch) = c.source else { return "Make unique as sample: not an audio clip".into() };
    let Some(row) = s.project.channels.iter().position(|x| x.index == ch) else { return "Make unique as sample: the clip's channel is gone".into() };
    // The clip alone, at the start of a playing track; a fade the automatic crossfades derived from its neighbours
    // (no handle bit) is theirs, not the clip's.
    let mut p = s.project.clone();
    p.tempo = Some(s.tempo);
    let mut alone = c.clone();
    // At the song's own tempo: the Tempo track says how it is where the clip lies, not at the start.
    alone.length = length_out_of_place(s, &c);
    let length = alone.length;
    alone.position = 0;
    alone.track = 0;
    alone.muted = false;
    if !alone.fade_in_set() {
        alone.set_fade_in_length(0.0);
    }
    if !alone.fade_out_set() {
        alone.set_fade_out_length(0.0);
    }
    if let Some(arr) = p.arrangement_mut() {
        arr.clips = vec![alone];
        arr.timeline.tempo.clear();
        for t in &mut arr.tracks {
            t.enabled = true;
        }
    }
    let rate = 44100;
    let mut lib = os_engine::SampleLibrary::new(crate::factory_folder::dir());
    let mut e = os_engine::Engine::new(&p, &mut lib, rate, os_engine::PlayMode::Song);
    let mut audio = e.render_all(512);
    let want = (os_engine::laws::tick_to_frame(f64::from(length), p.ppq, p.tick_tempo(s.tempo), rate) as usize) * 2;
    audio.resize(want.max(2), 0.0);
    let dir = s.path.as_ref().and_then(|p| p.parent()).map(|d| d.join("Rendered")).unwrap_or_else(|| std::env::temp_dir().join("AQUILA").join("Rendered"));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return format!("Make unique as sample: {e}");
    }
    let base: String = crate::rack::channel_name(s, row).chars().map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let file = (1..).map(|k| dir.join(if k == 1 { format!("{base} (unique).wav") } else { format!("{base} (unique {k}).wav") })).find(|f| !f.exists()).expect("unbounded");
    let written = std::fs::File::create(&file).and_then(|f| {
        let mut w = std::io::BufWriter::new(f);
        os_engine::wav::write_f32_stereo(&mut w, rate, &audio)
    });
    if let Err(e) = written {
        return format!("Make unique as sample: {e}");
    }
    let path = file.to_string_lossy().into_owned();
    if s.playlist.wave(&path).is_none() {
        return format!("Make unique as sample: could not read back {}", file.display());
    }
    snapshot_new_channel(s, "Make unique as sample");
    // A plain audio clip channel for the new sample, on the old one's mixer track and in its colour.
    let old = &s.project.channels[row];
    let old_index = old.index;
    let ch = Channel {
        name: std::path::Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned()),
        color: old.color,
        mixer_track: old.mixer_track,
        sample_path: Some(path.clone()),
        ..audio_clip_channel()
    };
    let index = push_channel(s, ch);
    let mut transferred = false;
    if let Some(cl) = arr_mut(s).clips.get_mut(i) {
        cl.source = ClipSource::Channel(index);
        transferred = true;
        cl.window = None;
        // The rendered sample holds the clip's own pitch, pan and reverse: applying them again would double them.
        cl.props = Default::default();
        cl.set_gain(1.0);
        cl.set_fade_in(None);
        cl.set_fade_out(None);
        cl.set_fade_in_tension(0.0);
        cl.set_fade_out_tension(0.0);
    }
    if transferred {
        transfer_clip_fx_owner(s, old_index, index);
    }
    s.playlist.source = Some(ClipSource::Channel(index));
    s.piano.dirty = true;
    format!("Made unique as sample: {}", file.display())
}

/// First track at or below `from` with no clips overlapping `[a, b)`.
pub fn free_track(s: &State, from: u16, a: u32, b: u32) -> u16 {
    (from..TRACKS).find(|&t| !s.mixer.recording.live.iter().any(|d| d.row == t) && !clips(s).iter().any(|c| c.track == t && c.position < b && c.end() > a)).unwrap_or(from)
}

/// The track below the last one that has clips.
pub fn track_after_used(s: &State) -> u16 {
    clips(s).iter().map(|c| c.track + 1).max().unwrap_or(0).min(TRACKS - 1)
}

/// Create an automation clip for `target` (§8): a new type-5 channel named `name` (its colour from
/// `State::clip_colors`), two flat points at `value`,
/// Linked controls overlay the selected matching loop (otherwise a matching loop at the playhead or first match).
/// Unlinked controls retain the time-selection/song-span placement on a free track. The channel becomes the rack's only selected one, in the filter group "Automation"
/// with the filter on it, as the original's rack shows after every Create automation clip (spec: ui/channel-rack.md
/// §19, measured 2026-11-02).
pub fn create_automation(s: &mut State, tgt: u32, name: &str, value: f64) -> u16 {
    create_automation_on(s,tgt,name,value,None,true,None)
}

/// `create_automation` with the clip from tick `a` to `b`, on the first free track from `track` on, when `over` gives
/// them (Audio clip ▸ Automate, spec: ui/automation-targets.md §1).
pub fn create_automation_over(s: &mut State, tgt: u32, name: &str, value: f64, over: Option<(u32, u32, u16)>) -> u16 {
    match over {
        Some((a, b, track)) => create_automation_on(s, tgt, name, value, Some(track), false, Some((a, b.max(a + 1)))),
        None => create_automation(s, tgt, name, value),
    }
}

/// Move control uses the same routed placement as direct creation. Unlinked controls use an empty row.
pub fn capture_automation(s: &mut State,tgt:u32,name:&str,value:f64)->Option<u16> {
    let linked = automation_destination(s, tgt).is_some()
        || matches!(target::decode(tgt), target::Target::SlotParam(insert, ..) if insert > 0);
    let free = if linked {
        None
    } else {
        Some((0..TRACKS).find(|&t| !s.mixer.recording.live.iter().any(|d| d.row == t)
            && !clips(s).iter().any(|c| c.track == t))?)
    };
    Some(create_automation_on(s,tgt,name,value,free,true,None))
}

pub(crate) fn recording_row(s:&State,start:u32,end:u32)->Option<u16> {
    (0..TRACKS).find(|&t| track_on(s,t) && !track_info(s,t).is_some_and(|r|r.locked||r.frozen.is_some()||r.folder)
        && !s.mixer.recording.live.iter().any(|d|d.row==t)
        && !clips(s).iter().any(|c|c.track==t && c.position<end && c.end()>start))
}
fn automation_owner(s:&State,tgt:u32)->Option<u16> {
    let linked=automation_destination(s,tgt);
    linked.map(|clip| clip.track).or_else(|| {
        match target::decode(tgt) {
            target::Target::SlotParam(insert, ..) if insert > 0 => {
                let arrangement = s.project.arrangement().map(|a| a.number);
                s.project.instrument_lanes.iter().find(|&&(ch, number, _, _)| {
                    Some(number) == arrangement && s.project.channels.iter().any(|c| c.index == ch && c.mixer_track == insert)
                }).map(|&(_, _, row, _)| row).or(Some((insert - 1).min(TRACKS - 1)))
            }
            _ => None,
        }
    })
}
/// Linked recordings share the same row and overlay controls as manual clips.
pub(crate) fn recording_destination(s:&State,tgt:u32,start:u32,end:u32)->Option<Option<u16>> {
    if let Some(row)=automation_owner(s,tgt) {
        if track_info(s,row).is_some_and(|r|r.locked||r.frozen.is_some()||r.folder){return None;}
        Some(None)
    }else {recording_row(s,start,end).map(Some)}
}
pub(crate) fn recorded_automation(s:&mut State,tgt:u32,name:&str,start:u32,end:u32,value:f64)->Option<u16> {
    let free=recording_destination(s,tgt,start,end)?;
    Some(create_automation_on(s,tgt,name,value,free,false,Some((start,end.max(start+1)))))
}
pub(crate) fn recorded_automation_on_row(s:&mut State,tgt:u32,name:&str,start:u32,end:u32,value:f64,row:u16)->u16 {
    create_automation_on(s,tgt,name,value,Some(row),false,Some((start,end.max(start+1))))
}

pub(crate) fn create_visual_automation(s: &mut State, target: u32, name: &str, value: f64, row: u16, span: (u32, u32), scene: Option<crate::history::Snap>) {
    create_automation_with_history(s, target, name, value, Some(row), false, Some(span), scene);
}

pub(crate) fn create_automation_on(s:&mut State,tgt:u32,name:&str,value:f64,free:Option<u16>,initialize:bool,span:Option<(u32,u32)>)->u16 {
    create_automation_with_history(s,tgt,name,value,free,initialize,span,None)
}

fn create_automation_with_history(s:&mut State,tgt:u32,name:&str,value:f64,free:Option<u16>,initialize:bool,span:Option<(u32,u32)>,extra:Option<crate::history::Snap>)->u16 {
    // One undo step, "Create automation clip": the playlist, the rack's side (the channel, its group, the filter and the
    // selection) and the control's initial value while "Initialize controls automatically" is on (spec:
    // ui/settings-choices.md "Advanced: Initialize controls automatically").
    let init = if initialize || crate::init::entry(s,tgt).is_none() {crate::init::automatic(tgt, value)} else {None};
    arr_mut(s);
    let rack = crate::history::Snap::Rack(Box::new(crate::history::RackSide::now(s, s.project.channels.len())));
    let mut snaps = vec![crate::history::Snap::Playlist(Box::new(capture(s))), rack];
    if init.is_some() {
        snaps.push(crate::history::Snap::Init(tgt, crate::init::entry(s, tgt)));
    }
    if let Some(extra) = extra { snaps.push(extra); }
    crate::history::record(s, crate::history::CREATE_AUTOMATION, crate::history::Snap::Several(snaps));
    let name = &unique_channel_name(s, name);
    let index = s.project.channels.iter().map(|c| c.index + 1).max().unwrap_or(0);
    let owner=if free.is_some(){None}else{automation_owner(s,tgt)};
    let coverage = owner.and_then(|row| clips(s).iter()
        .filter(|clip| clip.track == row && clip_matches_target(s, clip, tgt))
        .map(|clip| (clip.position, clip.end()))
        .reduce(|(start, end), (a, b)| (start.min(a), end.max(b))));
    let (a,b) = span.or(coverage).unwrap_or_else(|| match s.project.playlist_loop {
        Some((r0,r1)) if r1>r0 => (r0,r1), _=>automation_span(s),
    });
    let beats = f64::from(b - a) / f64::from(ppq(s));
    s.session.project.channels.push(Channel {
        id: os_model::Id::NONE,
        index,
        kind: ChannelKind::Automation,
        name: Some(name.to_string()),
        plugin: None,
        plugin_state: None,
        midi_out_cc_map: None,
        // Spec: ui/settings-choices.md "Light mode and clip note colours (2026-10-16)" (`clip_colors`).
        color: Some(s.session.clip_colors.new_channel(index)),
        enabled: true,
        // The clip's range 0..1: stored pan 0 (minimum), volume 12800 (maximum), as FL stores a new clip's
        // (spec: audio/automation.md "Range").
        volume: 1.0,
        pan: -1.0,
        pitch_cents: 0,
        mixer_track: 0,
        sample_path: None,
        layer_children: Vec::new(),
        envelopes: Default::default(), rack: Default::default(), misc: Default::default(), sound: Default::default(),
        lemon_icon: None,
    });
    s.project.automations.push(os_flp::project::new_automation(index, tgt, value.clamp(0.0, 1.0), beats));
    s.playlist.original_values.insert(index, value.clamp(0.0, 1.0));
    let row = s.project.channels.len() - 1;
    s.selected_channel = row;
    s.rack.select_only(row);
    crate::rack::join_group(s, row, "Automation");
    let track = free.unwrap_or_else(||owner.unwrap_or_else(||free_track(s,track_after_used(s),a,b)));
    let arr = arr_mut(s);
    arr.clips.push(Clip::new(a, b - a, track, ClipSource::Channel(index)));
    let n = arr.clips.len();
    if owner.is_some() {
        s.playlist.automation_last.insert(track,index);
        s.playlist.automation_owners.insert(index,track);
        s.playlist.automation_views.insert(track,index);
    }
    s.playlist.track = track;
    s.playlist.sel = vec![n - 1];
    s.playlist.source = Some(ClipSource::Channel(index));
    s.playlist.picker = PickKind::Automation;
    if init.is_some() {
        crate::init::put(s, tgt, init);
    }
    s.piano.dirty = true;
    crate::rack::organize_channels(s);
    index
}

/// Turn into automation clip (spec: ui/event-editor.md §5): an automation clip channel at the end of the rack named
/// `name` (made unique), linked to `target`, with `points`, in the rack group "Automation" and the playlist's clip
/// source, as ADD > Automation clip makes one. One undo step, which also holds the selected pattern (whose events
/// the caller then takes away). Returns its rack row.
pub fn automation_channel(s: &mut State, target: u32, name: &str, points: Vec<os_model::AutoPoint>) -> usize {
    let rack = crate::history::Snap::Rack(Box::new(crate::history::RackSide::now(s, s.project.channels.len())));
    let before = crate::history::Snap::Several(vec![rack, crate::history::Snap::pattern(s, s.pattern)]);
    snapshot_with(s, crate::events::TURN_INTO_CLIP, before);
    let name = unique_channel_name(s, name);
    let index = s.project.channels.iter().map(|c| c.index + 1).max().unwrap_or(0);
    s.session.project.channels.push(Channel { midi_out_cc_map: None,
        id: os_model::Id::NONE,
        index,
        kind: ChannelKind::Automation,
        name: Some(name),
        plugin: None,
        plugin_state: None,
        color: Some(s.session.clip_colors.new_channel(index)),
        enabled: true,
        // The clip's range 0..1, as `create_automation` makes it.
        volume: 1.0,
        pan: -1.0,
        pitch_cents: 0,
        mixer_track: 0,
        sample_path: None,
        layer_children: Vec::new(),
        envelopes: Default::default(), rack: Default::default(), misc: Default::default(), sound: Default::default(),
        lemon_icon: None,
    });
    let beats = points.last().map_or(0.0, |p| p.beat);
    let mut a = os_flp::project::new_automation(index, target, points.first().map_or(0.0, |p| p.value), beats);
    a.points = points;
    s.project.automations.push(a);
    let row = s.project.channels.len() - 1;
    crate::rack::join_group(s, row, "Automation");
    s.playlist.source = Some(ClipSource::Channel(index));
    s.playlist.picker = PickKind::Automation;
    s.piano.dirty = true;
    row
}

/// Where a new automation clip goes without a time selection (spec: ui/settings-choices.md "Miscellaneous: seven
/// more checks, Default template and Startup project", "Create automation clips at the playback position"): from the
/// song position with the check on, from bar 1 with it off; to the song's end (the largest end of a clip that is not
/// muted, audio/song-structure.md) when that lies after the start, else for the current pattern's length.
pub fn automation_span(s: &State) -> (u32, u32) {
    let a = if crate::prefs::check(&crate::prefs::AUTOMATION_AT_PLAYBACK_POSITION) { s.playlist.pos } else { 0 };
    let end = clips(s).iter().filter(|c| !c.muted).map(|c| c.end()).max().unwrap_or(0);
    let b = if end > a { end } else { a + source_len(s, ClipSource::Pattern(s.pattern)).max(1) };
    (a, b)
}

/// `name`, or `name #2`, `name #3`... when a channel already has it (spec: plugins/plugin-parameters.md §4).
pub fn unique_channel_name(s: &State, name: &str) -> String {
    let taken = |n: &str| s.project.channels.iter().any(|c| c.name.as_deref() == Some(n));
    if !taken(name) {
        return name.to_string();
    }
    (2..).map(|k| format!("{name} #{k}")).find(|n| !taken(n)).unwrap_or_default()
}

/// ADD > Audio clip and ADD > Automation clip (spec: ui/add-clip-channels.md §3): a channel of `kind` at the end of
/// the rack named "Audio Clip" / "Automation Clip" (made unique), on the master, the only selected channel, in the
/// rack filter group "Audio" / "Automation" with the filter on it, and the playlist's clip source; no clip is
/// placed. An audio clip has no sample and the default stretch and declick settings; an automation clip has FL's
/// two default points and no target. One undo step. Returns the rack row.
pub fn add_clip_channel(s: &mut State, kind: ChannelKind) -> usize {
    let audio = kind == ChannelKind::AudioClip;
    let index = s.project.channels.iter().map(|c| c.index + 1).max().unwrap_or(0);
    let before = crate::history::Snap::Rack(Box::new(crate::history::RackSide::now(s, s.project.channels.len())));
    snapshot_with(s, if audio { "Add audio clip" } else { "Add automation clip" }, before);
    let name = unique_channel_name(s, if audio { "Audio Clip" } else { "Automation Clip" });
    s.session.project.channels.push(Channel {
        id: os_model::Id::NONE,
        index,
        kind,
        name: Some(name),
        plugin: None,
        plugin_state: None,
        midi_out_cc_map: None,
        color: (!audio).then(|| Rgb::new(0x5a, 0x74, 0x4c)),
        enabled: true,
        volume: if audio { 0.78125 } else { 1.0 },
        // An automation clip's range 0..1: its pan knob is the minimum (spec: audio/automation.md "Range").
        pan: if audio { 0.0 } else { -1.0 },
        pitch_cents: 0,
        mixer_track: 0,
        sample_path: None,
        layer_children: Vec::new(),
        envelopes: Default::default(), rack: Default::default(), misc: Default::default(), sound: Default::default(),
        lemon_icon: None,
    });
    if !audio {
        // Two points, at 0 and at 4 beats (one 4/4 bar), both 0.5, single curve without tension (§2).
        s.project.automations.push(os_flp::project::untargeted_automation(index, 0.5, 4.0));
    }
    let row = s.project.channels.len() - 1;
    s.selected_channel = row;
    s.rack.select_only(row);
    crate::rack::join_group(s, row, if audio { "Audio" } else { "Automation" });
    s.playlist.source = Some(ClipSource::Channel(index));
    s.playlist.picker = if audio { PickKind::Audio } else { PickKind::Automation };
    s.piano.dirty = true;
    row
}

/// ADD > Layer (spec: ui/add-clip-channels.md §4, Lemon Studio's design): a layer channel at the end of the rack named
/// "Layer" (made unique), on the master, at full volume so its children keep their levels; its children are the
/// channels selected in the rack, in rack order (FL's Set children, done at once). It becomes the only selected
/// channel. One undo step. Returns the rack row.
pub fn add_layer_channel(s: &mut State) -> usize {
    let index = s.project.channels.iter().map(|c| c.index + 1).max().unwrap_or(0);
    let children: Vec<u16> = s.rack.sel.iter().filter_map(|&r| s.project.channels.get(r)).map(|c| c.index).collect();
    let before = crate::history::Snap::Rack(Box::new(crate::history::RackSide::now(s, s.project.channels.len())));
    snapshot_with(s, "Add layer", before);
    let name = unique_channel_name(s, "Layer");
    s.session.project.channels.push(Channel {
        id: os_model::Id::NONE,
        index,
        kind: ChannelKind::Layer,
        name: Some(name),
        plugin: None,
        plugin_state: None,
        midi_out_cc_map: None,
        color: None,
        enabled: true,
        volume: 1.0,
        pan: 0.0,
        pitch_cents: 0,
        mixer_track: 0,
        sample_path: None,
        layer_children: children,
        envelopes: Default::default(), rack: Default::default(), misc: Default::default(), sound: Default::default(),
        lemon_icon: None,
    });
    let row = s.project.channels.len() - 1;
    s.selected_channel = row;
    s.rack.select_only(row);
    s.piano.dirty = true;
    row
}

/// Import a sample for a Browser audio editor without assigning the clip its own Mixer output.
pub fn import_audio_clip(s: &mut State, path: &str, from: u16, tick: u32) -> Result<usize, &'static str> {
    place_imported_audio(s, path, from, tick, false)
}

/// Drop on the Playlist timeline, moving down to an available visible lane when clips overlap.
/// `TRACKS`: under the last track.
pub fn drop_audio_clip(s: &mut State, path: &str, from: u16, tick: u32) -> Result<usize, &'static str> {
    let placed = if !crate::attached_mixer::mirror_structure(s) {
        place_imported_audio(s, path, from, tick, true)
    } else {
        // It may bring a track with it: one step all the same.
        let before = s.history.begin_sequence();
        let placed = place_imported_audio(s, path, from, tick, true);
        crate::history::end_sequence(s, before, "Arranger edit");
        placed
    };
    if let Ok(clip) = placed {
        crate::loop_fit::after_clip_placement(s, path, clip);
    }
    placed
}

fn empty_audio_lane_insert(s: &State, row: u16) -> Option<(u16, bool)> {
    use os_model::PlaylistTrackMode;
    let attached = crate::attached_mixer::active(s);
    if !(attached || s.studio)
        || (attached && !crate::prefs::check(&crate::prefs::ATTACHED_DROPS))
        || !crate::prefs::check(&crate::prefs::ROUTE_RACK_SAMPLES)
        || track_info(s, row).is_some_and(|track| {
            track.mode != PlaylistTrackMode::Legacy
                || track.attached_mixer.is_some()
                || track.comp.is_some()
                || track.grouped
                || track.folder
        })
        || track_info(s, row + 1).is_some_and(|next| next.grouped)
        || clips(s).iter().any(|clip| clip.track == row)
        || crate::playlist_links::instrument(s, row).is_some()
    {
        return None;
    }
    if let Some(insert) = crate::attached_mixer::owner(s, row) {
        return crate::sample_route::unused(s, insert).then_some((insert, false));
    }
    if s.studio && !attached {
        return crate::sample_route::available_insert(s);
    }
    None
}

fn place_imported_audio(
    s: &mut State, path: &str, from: u16, tick: u32, route_empty_lane: bool,
) -> Result<usize, &'static str> {
    let secs = s.playlist.wave_now(path).ok_or("Could not read the file as audio")?.secs();
    crate::loop_fit::placing(s, path, |s, fit| {
        let window = crate::browser_preview::import_window(path);
        let len = fitted_drop_length(s, tick, secs, window, fit.map(|fit| fit.beats));
        let (track, route) = match audio_drop_track(s, from, tick, len, &[]) {
            Some(track) => (track, route_empty_lane.then(|| empty_audio_lane_insert(s, track)).flatten()),
            // With the mixer attached a track stands for one of the mixer's: the sound brings both.
            None => {
                let track = crate::attached_mixer::row_below(s).ok_or("No available Playlist track below this position")?;
                (track, crate::attached_mixer::owner(s, track).map(|insert| (insert, false)))
            }
        };
        let i = add_audio_clip_fitted(s, path, tick, "Arranger edit", fit, route, |_| track)
            .ok_or("Could not read the file as audio")?;
        if let Some(window) = window {
            let clip = &mut arr_mut(s).clips[i];
            clip.window = Some(window);
            clip.length = len;
        }
        Ok(i)
    })
}
#[cfg(test)]
#[test]
fn timeline_audio_drop_assigns_and_names_empty_lanes_without_stealing_routes() {
    use os_model::PlaylistTrackMode as Mode;
    let fixture = tempfile::tempdir().unwrap();
    let kick = fixture.path().join("Kick.wav");
    let clap = fixture.path().join("Clap.wav");
    for path in [&kick, &clap] {
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(path).unwrap(), 48_000, &[0.2; 4_800]).unwrap();
    }
    let kick = kick.to_str().unwrap();
    let clap = clap.to_str().unwrap();
    for attached in [false, true] {
        let mut app = crate::app::App::new(None);
        *app.state.project = crate::app::default_project();
        crate::prefs::set_check(&crate::prefs::ROUTE_RACK_SAMPLES, true);
        arr_mut(&mut app.state);
        if attached { crate::attached_mixer::toggle(&mut app); }
        let s = &mut app.state;
        assert_eq!(track_name(s, 2), "Track 3");
        let initial = s.project.clone();
        let kick_index = drop_audio_clip(s, kick, 2, 0).unwrap();
        let kick_insert = s.project.channels.last().unwrap().mixer_track;
        if !attached {
            assert_eq!(kick_insert, 0);
            assert_eq!(track_name(s, 2), "Track 3");
            crate::prefs::set_check(&crate::prefs::DETACHED_DROPS, true);
            drop_audio_clip(s, clap, 3, 0).unwrap();
            assert_eq!(s.project.channels.last().unwrap().mixer_track, 4);
            continue;
        }
        assert_eq!(kick_insert, 3);
        assert_eq!(crate::mixer::name(s, kick_insert), "Kick");
        assert!(track_name(s, 2).ends_with("Kick"));
        assert_eq!(crate::playlist_links::mode(s, 2), Mode::Legacy);
        let kick_state = s.project.clone();
        assert!(crate::history::undo(s).is_some());
        assert_eq!(s.project, initial);
        assert!(crate::history::redo(s).is_some());
        assert_eq!(s.project, kick_state);

        drop_audio_clip(s, clap, 3, 0).unwrap();
        let clap_insert = s.project.channels.last().unwrap().mixer_track;
        assert_eq!(clap_insert, 4);
        assert_eq!(crate::mixer::name(s, clap_insert), "Clap");
        let next_tick = clips(s)[kick_index].end();
        drop_audio_clip(s, clap, 2, next_tick).unwrap();
        assert_eq!(s.project.channels.last().unwrap().mixer_track, kick_insert);
        assert_eq!(crate::mixer::name(s, kick_insert), "Kick");
        let reopened = os_flp::project::load(&os_flp::project::create(&s.project).unwrap()).unwrap();
        assert_eq!(reopened.channels.last().unwrap().mixer_track, kick_insert);
        assert_eq!(reopened.arrangement().unwrap().tracks[3].attached_mixer, Some(clap_insert));

        assert_eq!(crate::playlist_links::run(&mut app, crate::playlist_links::Command::Free(4)), None);
        let s = &mut app.state;
        drop_audio_clip(s, kick, 4, 0).unwrap();
        assert_eq!(s.project.channels.last().unwrap().mixer_track, 0);
        assert_eq!(crate::playlist_links::mode(s, 4), Mode::Free);
        assert_eq!(crate::playlist_links::run(&mut app, crate::playlist_links::Command::Audio(4, clap_insert)), None);
        let s = &app.state;
        let ClipSource::Channel(source) = clips(s).last().unwrap().source else { panic!("audio clip expected") };
        assert_eq!(s.project.channel(source).unwrap().mixer_track, clap_insert);
        assert_eq!(crate::playlist_links::mode(s, 4), Mode::Audio);
    }
}

pub fn audio_drop_length_for_window(s:&State,tick:u32,secs:f64,window:Option<(f64,f64)>)->u32{
    if let Some(map)=tempo_points(s){return map.ticks_in(tick,window.map_or(secs,|(a,b)|(b-a)/1000.)).round().clamp(1.,u32::MAX as f64) as u32;}
    if let Some((a,b))=window{return ((b-a)/1000.*s.tempo/60.*f64::from(s.project.ppq)).round().clamp(1.,u32::MAX as f64) as u32;}
    let ticks=secs/secs_per_tick(s);
    if ticks>0. && ticks.is_finite(){(ticks.round() as u32).max(1)}else{bar(s)}
}
pub fn audio_drop_track(s:&State,from:u16,tick:u32,len:u32,reserved:&[u16])->Option<u16>{
    if from >= TRACKS { return None; }
    let end = u64::from(tick) + u64::from(len);
    let rows = Rows::new(s);
    rows.order[usize::from(rows.rank(from))..].iter().copied().find(|&t| {
        !reserved.contains(&t) && ((!crate::attached_mixer::mirror_structure(s) && t >= rows.count) || !rows.strip(t))
            && !track_info(s, t).is_some_and(|tr| tr.locked || tr.frozen.is_some())
            && !clips(s).iter().any(|c| c.track == t && u64::from(c.position) < end
                && u64::from(c.position) + u64::from(c.length) > u64::from(tick))
    })
}

/// Place Browser samples consecutively from the playhead with one undo step.
pub(crate) fn place_audio_sequence(s: &mut State, paths: &[String], separate: bool) -> Result<usize, &'static str> {
    let highest = s.project.channels.iter().map(|ch| usize::from(ch.index) + 1).max().unwrap_or(0);
    if highest.saturating_add(paths.len()) > usize::from(u16::MAX) {
        return Err("The project has reached its channel limit");
    }
    let mut tick = s.playlist.pos;
    let mut track = s.playlist.track;
    let mut reserved = Vec::new();
    let mut plan = Vec::with_capacity(paths.len());
    for path in paths {
        let secs = s.playlist.wave_now(path).ok_or("Could not read one of the files as audio")?.secs();
        let window = crate::browser_preview::import_window(path);
        let fit = crate::loop_fit::fitted(s, path);
        let length = fitted_drop_length(s, tick, secs, window, fit.map(|fit| fit.beats));
        let row = audio_drop_track(s, track, tick, length, &reserved)
            .filter(|&row| separate || plan.is_empty() || row == track)
            .ok_or("No room for the audio sequence from the selected Playlist track")?;
        plan.push((path, row, tick));
        tick = tick.checked_add(length).ok_or("The audio sequence exceeds the Playlist length limit")?;
        track = row;
        if separate { reserved.push(row); }
    }
    if plan.is_empty() { return Ok(0); }
    let previous = s.history.begin_sequence();
    let mut clips = Vec::with_capacity(plan.len());
    for (path, row, tick) in plan {
        crate::playlist_links::snapshot(s, "Place audio sequence");
        if let Some(clip) = add_audio_clip(s, path, row, tick) { clips.push(clip); }
    }
    if clips.len() != paths.len() {
        while crate::history::undo(s).is_some() {}
        s.history = previous;
        return Err("The files changed during import. The audio sequence was not placed.");
    }
    s.playlist.sel = clips;
    crate::history::end_sequence(s, previous, "Place audio sequence");
    Ok(paths.len())
}

#[cfg(test)]
#[test]
fn workflow_pass_playlist_places_consecutive_audio_with_one_undo() {
    let fixture = tempfile::tempdir().unwrap();
    let paths = ["first.wav", "second.wav"].map(|name| {
        let path = fixture.path().join(name);
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &[0.2; 48_000]).unwrap();
        path.to_string_lossy().into_owned()
    });
    for separate in [false, true] {
        let mut app = crate::app::App::new(None);
        let state = &mut app.state;
        arr_mut(state);
        let count = clips(state).len();
        let channels = state.project.channels.len();
        state.playlist.pos = 7;
        assert_eq!(place_audio_sequence(state, &paths, separate), Ok(2));
        let parts = &clips(state)[count..];
        assert_eq!(parts[0].position, 7);
        assert_eq!(parts[1].position, parts[0].end());
        assert_eq!(parts[0].track != parts[1].track, separate);
        let after = state.project.clone();
        assert_eq!(crate::history::undo(state).as_deref(), Some("Place audio sequence"));
        assert_eq!(clips(state).len(), count);
        assert_eq!(state.project.channels.len(), channels);
        crate::history::redo(state).unwrap();
        assert_eq!(state.project, after);
    }
}

/// Add an audio clip channel for a sample file and place it at `tick` on `track` (§9). The channel's colour comes from
/// `State::clip_colors`.
pub fn add_audio_clip(s: &mut State, path: &str, track: u16, tick: u32) -> Option<usize> {
    let secs=s.playlist.wave_now(path)?.secs();
    let fit=if crate::loop_fit::first_loop_takes_song(s) { None } else { crate::loop_fit::fitted(s,path) };
    let i=add_audio_clip_fitted(s, path, tick, "Arranger edit", fit, None, |_| track)?;
    if let Some(window)=crate::browser_preview::import_window(path){let length=fitted_drop_length(s,tick,secs,Some(window),fit.map(|fit|fit.beats));let clip=&mut arr_mut(s).clips[i];clip.window=Some(window);clip.length=length;}
    if !s.history.sequence {
        crate::loop_fit::after_clip_placement(s, path, i);
    }
    Some(i)
}

fn fitted_drop_length(s:&State,tick:u32,secs:f64,window:Option<(f64,f64)>,fit:Option<f64>)->u32 {
    fit.map(|beats| (beats*f64::from(s.project.ppq)*window.map_or(1.,|(a,b)|((b-a)/1000./secs).clamp(0.,1.))).round().clamp(1.,u32::MAX as f64) as u32)
        .unwrap_or_else(||audio_drop_length_for_window(s,tick,secs,window))
}

/// `add_audio_clip` as the undo step `name` (One-click audio recording's "Recorded items").
pub fn add_audio_clip_as(s: &mut State, path: &str, track: u16, tick: u32, name: &'static str) -> Option<usize> {
    add_audio_clip_fitted(s, path, tick, name, None, None, |_| track)
}

/// Prepare the destination only after the WAV and channel slot are available and history is captured.
pub(crate) fn add_recording(
    s: &mut State, path: &str, tick: u32, prepare_row: impl FnOnce(&mut State) -> u16,
) -> Option<usize> {
    add_audio_clip_fitted(s, path, tick, crate::one_click::RECORDED, None, None, prepare_row)
}

fn add_audio_clip_fitted(
    s: &mut State, path: &str, tick: u32, name: &'static str, fit: Option<crate::loop_fit::Fitted>,
    route: Option<(u16, bool)>, prepare_row: impl FnOnce(&mut State) -> u16,
) -> Option<usize> {
    s.playlist.wave_now(path)?;
    let index = next_channel_index(s)?;
    let row = s.project.channels.len();
    if route.is_none() && crate::attached_mixer::active(s) {
        crate::playlist_links::snapshot(s, name);
    } else {
        use crate::history::{RackSide, Snap};
        let rack = Snap::Rack(Box::new(RackSide::now(s, row)));
        snapshot_with(s, name, crate::sample_route::with_route(rack, route));
    }
    let track = prepare_row(s);
    // Not on an instrument track: the next free track below it (§6c).
    let track = crate::track_links::audio_drop_track(s, track, tick, tick + 1);
    Some(place_loaded_audio(s, path, track, tick, index, fit, route, None))
}

/// The index a new channel takes: one past the highest, `None` when none is left.
fn next_channel_index(s: &State) -> Option<u16> {
    s.project.channels.iter().map(|c| c.index).max().map_or(Some(0), |id| id.checked_add(1))
}

/// The channel an audio file plays from, at the end of the rack.
pub(crate) fn push_audio_source(s: &mut State, path: &str, index: u16, name: String, mixer_track: u16) {
    s.session.project.channels.push(Channel {
        index,
        name: Some(name),
        // Spec: ui/settings-choices.md "Light mode and clip note colours (2026-10-16)" (`clip_colors`).
        color: Some(s.session.clip_colors.new_channel(index)),
        mixer_track,
        sample_path: Some(path.to_string()),
        ..audio_clip_channel()
    });
}

/// An audio clip's channel as one is made: no sample, name or colour yet, on the master, FL's sampler flags.
fn audio_clip_channel() -> Channel {
    Channel { midi_out_cc_map: None,
        id: os_model::Id::NONE,
        index: 0,
        kind: ChannelKind::AudioClip,
        name: None,
        plugin: None,
        plugin_state: None,
        color: None,
        enabled: true,
        volume: 0.78125,
        pan: 0.0,
        pitch_cents: 0,
        mixer_track: 0,
        sample_path: None,
        layer_children: Vec::new(),
        envelopes: Default::default(),
        rack: Default::default(),
        misc: Default::default(),
        sound: os_model::ChannelSound { sampler_flags: Some(os_model::ChannelSound::AUDIO_CLIP_FLAGS), ..Default::default() },
        lemon_icon: None,
    }
}

/// `add_audio_clip` for several (file, track) pairs at `tick`, as one undo step; files that are not audio are left out.
/// The clips placed, as arrangement indices.
pub fn add_audio_clips(s: &mut State, files: &[(&str, u16)], tick: u32) -> Vec<usize> {
    let mut cmds = Vec::new();
    for &(path, track) in files {
        if s.session.samples.wave(&s.session.settings, path).is_some() {
            cmds.push(Command::AddAudioClip { path: path.to_string(), track: track + 1, position: tick, mixer: None });
        }
    }
    if cmds.is_empty() {
        return Vec::new();
    }
    let Ok(r) = crate::control_ui::command(s, "Arranger edit", None, cmds) else { return Vec::new() };
    let ids: Vec<u32> = r.iter().filter_map(|v| v["clip"].as_u64()).map(|c| c as u32).collect();
    clips(s).iter().enumerate().filter(|(_, c)| ids.contains(&c.id.0)).map(|(i, _)| i).collect()
}

/// `add_audio_clip_as` with no undo step of its own (the caller took one), its channel on mixer track `mixer` (`None`:
/// the track after the highest any channel uses).
pub fn add_audio_clip_in(s: &mut State, path: &str, track: u16, tick: u32, mixer: Option<u16>) -> Option<usize> {
    s.playlist.wave_now(path)?;
    // Not on an instrument track: the next free track below it (§6c); on an audio track, through its mixer track.
    let track = crate::track_links::audio_drop_track(s, track, tick, tick + 1);
    let index = next_channel_index(s)?;
    Some(place_loaded_audio(s, path, track, tick, index, None, None, mixer))
}

/// Shared mutation after callers have checked the sample, allocated a channel, and recorded history. `mixer`: the
/// track a recording or an audio track supplies.
#[allow(clippy::too_many_arguments)]
fn place_loaded_audio(
    s: &mut State, path: &str, track: u16, tick: u32, index: u16,
    fit: Option<crate::loop_fit::Fitted>, route: Option<(u16, bool)>, mixer: Option<u16>,
) -> usize {
    let row = s.project.channels.len();
    let name = std::path::Path::new(path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Audio".into());
    let mixer = mixer.or_else(|| crate::track_links::audio_mixer(s, track));
    // Reuse an existing audio lane's output, including lanes shown by the attached Mixer.
    let mixer_track = mixer.or_else(|| crate::playlist_links::sample_output(s, track)).unwrap_or(0);
    if mixer.is_none() && mixer_track > 0 && crate::attached_mixer::active(s) {
        crate::attached_mixer::pin_lane(s, track);
    }
    push_audio_source(s, path, index, name.clone(), mixer_track);
    if let Some(route) = route {
        let lane_name = track_info(s, track).and_then(|lane| lane.name.clone())
            .filter(|name| !name.is_empty()).unwrap_or(name);
        let insert_name = (crate::prefs::check(&crate::prefs::ATTACHED_NAMES) || (s.studio && !crate::attached_mixer::active(s)))
            .then(|| lane_name.clone());
        crate::sample_route::assign(s, row, route, insert_name);
        // An automatic drop uses the current preference. Only an explicit Audio track
        // should keep routing future drops to this insert after detaching.
        if s.studio && !crate::attached_mixer::active(s) {
            crate::attached_mixer::bind(s, track, route.0);
            s.selected_mixer = route.0;
        }
        arr_mut(s).tracks[usize::from(track)].name = Some(lane_name);
    }
    if let Some(fit) = fit { crate::loop_fit::set_fitted_time(&mut s.project.channels[row].sound, fit.beats); }
    s.playlist.source = Some(ClipSource::Channel(index));
    s.playlist.picker = PickKind::Audio;
    let i = place(s, track, tick);
    if let Some(fit) = fit.filter(|fit| fit.semitones != 0) { arr_mut(s).clips[i].set_pitch_semitones(fit.semitones); }
    s.playlist.sel = vec![i];
    crate::rack::autosize(s);
    i
}

/// Fit the selected layers together on available tracks with one Playlist edit.
pub(crate) fn place_loop_starter(
    s: &mut State, tick: u32, layers: &[crate::loop_starter::Layer],
) -> Result<usize, &'static str> {
    let Some(beats) = layers.iter().map(|layer| layer.beats).max() else {
        return Err("Enable a drum layer to send it to the Playlist.");
    };
    let ppq = u32::from(s.project.ppq.max(1));
    let length = beats * ppq;
    tick.checked_add(length).ok_or("The beat would extend beyond the Playlist length limit.")?;
    let next_id = s.project.channels.iter().map(|channel| usize::from(channel.index) + 1).max().unwrap_or(0);
    if next_id + layers.len() > usize::from(u16::MAX) {
        return Err("The project has reached its channel limit.");
    }
    // Preflight the entire stack. Never put audio over a clip, folder or instrument lane.
    let mut reserved: Vec<_> = (0..TRACKS).filter(|&row| {
        s.playlist.automation_views.contains_key(&row)
            || track_info(s, row).is_some_and(|t| t.folder || t.comp.is_some())
            || crate::playlist_links::mode(s, row) == os_model::PlaylistTrackMode::Instrument
    }).collect();
    let mut plan = Vec::with_capacity(layers.len());
    for layer in layers {
        s.playlist.wave_now(&layer.path).ok_or("Could not open a loop in the library.")?;
        let row = audio_drop_track(s, s.playlist.track, tick, length, &reserved)
            .ok_or("There are too few free Playlist tracks below the selected lane.")?;
        plan.push(row);
        reserved.push(row);
    }

    crate::playlist_links::snapshot(s, "Insert Loop Starter");
    let mut selection = Vec::new();
    for (i, (layer, track)) in layers.iter().zip(plan.iter().copied()).enumerate() {
        let index = (next_id + i) as u16;
        let first = place_loaded_audio(s, &layer.path, track, tick, index, Some(crate::loop_fit::Fitted { beats: f64::from(layer.beats), semitones: 0 }), None, None);
        let channel = s.project.channels.last_mut().expect("new loop channel");
        channel.name = Some(layer.name.clone());
        channel.volume = f64::from(layer.gain);
        let duration = layer.beats * ppq;
        let clip = &mut arr_mut(s).clips[first];
        clip.length = duration;
        selection.push(first);
        for offset in (duration..length).step_by(duration as usize) {
            selection.push(place(s, track, tick + offset));
        }
    }
    s.playlist.track = plan[0];
    s.playlist.sel = selection;
    s.piano.dirty = true;
    Ok(layers.len())
}

// ---------------------------------------------------------------------------------------------------------
// Automation points (§8)

/// Height of a value in a clip body.
pub fn value_y(body: Rect, v: f64) -> f32 {
    snap(f64::from(body.bottom()) - 2.0 - v * f64::from(body.h - 4.0))
}

pub fn value_at_y(body: Rect, y: f32) -> f64 {
    f64::from(((body.bottom() - 2.0 - y) / (body.h - 4.0).max(1.0)).clamp(0.0, 1.0))
}

/// Screen x of an automation point of clip `c`.
pub fn point_x(s: &State, g: &PGeom, c: &Clip, beat: f64) -> f32 {
    let (w0, _) = window(s, c);
    g.x_of(c.position as f32 + ((beat - w0) * f64::from(g.ppq)) as f32)
}

/// Beat in the automation under screen x for clip `c`.
pub fn beat_at(s: &State, g: &PGeom, c: &Clip, x: f32) -> f64 {
    let (w0, _) = window(s, c);
    w0 + f64::from(g.tick_at(x) - c.position as f32) / f64::from(g.ppq)
}

/// The point of an automation clip near (x, y) (8 px).
pub fn point_near(s: &State, g: &PGeom, ci: usize, x: f32, y: f32) -> Option<usize> {
    let c = clips(s).get(ci)?;
    let ClipSource::Channel(ch) = c.source else { return None };
    let a = s.project.automation(ch)?;
    let body = g.body(c);
    a.points
        .iter()
        .enumerate()
        .map(|(i, p)| (i, (point_x(s, g, c, p.beat) - x).hypot(value_y(body, p.value) - y)))
        .filter(|&(_, d)| d <= 8.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn select_points(s: &mut State, g: &PGeom, ci: usize, start: (f32, f32), end: (f32, f32)) {
    let Some(c) = clips(s).get(ci) else { return };
    let ClipSource::Channel(ch) = c.source else { return };
    let Some(a) = s.project.automation(ch) else { return };
    let body = g.body(c);
    let points = a.points.iter().copied().filter(|p| {
        let x = point_x(s, g, c, p.beat);
        let y = value_y(body, p.value);
        x >= body.x - 4.0 && x <= body.right() + 4.0
            && x >= start.0.min(end.0) - 4.0 && x <= start.0.max(end.0) + 4.0
            && y >= start.1.min(end.1) - 4.0 && y <= start.1.max(end.1) + 4.0
    }).collect();
    s.playlist.selected_points = Some((ch, points));
    s.playlist.sel.clear();
}

/// The tension handle (the segment's midpoint on the curve) near (x, y): index of the segment's end point.
pub fn handle_near(s: &State, g: &PGeom, ci: usize, x: f32, y: f32) -> Option<usize> {
    let c = clips(s).get(ci)?;
    let ClipSource::Channel(ch) = c.source else { return None };
    let a = s.project.automation(ch)?;
    let body = g.body(c);
    (1..a.points.len()).find(|&i| {
        let (p, q) = (a.points[i - 1], a.points[i]);
        if !q.mode.has_tension() || matches!(q.mode, AutoMode::Hold) {
            return false;
        }
        let mid = (p.beat + q.beat) / 2.0;
        let hx = point_x(s, g, c, mid);
        let hy = value_y(body, a.value_at(mid).unwrap_or(0.0));
        (hx - x).hypot(hy - y) <= 6.0 && (point_x(s, g, c, q.beat) - point_x(s, g, c, p.beat)) > 16.0
    })
}

/// Distance from (x, y) to the curve at x.
pub fn curve_dist(s: &State, g: &PGeom, ci: usize, x: f32, y: f32) -> Option<f32> {
    let c = clips(s).get(ci)?;
    let ClipSource::Channel(ch) = c.source else { return None };
    let a = s.project.automation(ch)?;
    let v = a.value_at(beat_at(s, g, c, x))?;
    Some((value_y(g.body(c), v) - y).abs())
}

/// Add a point to automation channel `ch` at `beat` with `value`; returns its index.
pub fn add_point(s: &mut State, ch: u16, beat: f64, value: f64) -> Option<usize> {
    if let Some(v) = crate::playlist_controls::original(s, ch) { s.playlist.original_values.entry(ch).or_insert(v); }
    let step = s.playlist.controls.step;
    let a = s.project.automation_mut(ch)?;
    let i = a.points.partition_point(|p| p.beat <= beat);
    // A new point takes the mode / tension of the segment it splits ("new segments use the last tension").
    let (mode, tension) = if step { (AutoMode::Hold, 0.0) } else { a.points.get(i).map_or((AutoMode::Single, 0.0), |q| (q.mode, q.tension)) };
    let flag = if mode.has_tension() { 2 } else { 0 };
    a.points.insert(i, AutoPoint { beat: beat.max(0.0), value: value.clamp(0.0, 1.0), tension, mode, flag, id: Default::default() });
    s.piano.dirty = true;
    Some(i)
}

/// Move point `i` to (beat, value), kept between its neighbours; the first point stays at beat 0.
pub fn move_point(s: &mut State, ch: u16, i: usize, beat: f64, value: f64) {
    if let Some(v) = crate::playlist_controls::original(s, ch) { s.playlist.original_values.entry(ch).or_insert(v); }
    let slide = s.playlist.controls.slide;
    let Some(a) = s.project.automation_mut(ch) else { return };
    let n = a.points.len();
    if i >= n {
        return;
    }
    let lo = if i == 0 { 0.0 } else { a.points[i - 1].beat };
    let hi = if i + 1 < n { a.points[i + 1].beat } else { f64::MAX };
    let next = if i == 0 { 0.0 } else { beat.clamp(lo, if slide { f64::MAX } else { hi }) };
    if slide {
        let delta = next - a.points[i].beat;
        for p in &mut a.points[i+1..] { p.beat += delta; }
    }
    a.points[i].beat = next;
    a.points[i].value = value.clamp(0.0, 1.0);
    s.piano.dirty = true;
}

pub fn delete_point(s: &mut State, ch: u16, i: usize) {
    let Some(a) = s.project.automation_mut(ch) else { return };
    // The first and a lone second point stay (a clip needs a curve).
    if a.points.len() > 2 && i > 0 && i < a.points.len() {
        a.points.remove(i);
        s.piano.dirty = true;
    }
}

/// The tempo an automation value stands for: `(10000 + Round(single(v) * 512000)) / 1000` BPM, 10 to 522 (spec:
/// audio/timing.md "Tempo that changes").
pub fn auto_tempo(v: f64) -> f64 {
    (10000.0 + (f64::from(v as f32) * 512000.0).round_ties_even()) / 1000.0
}

/// The automation value of a tempo (the inverse of [`auto_tempo`]).
pub fn tempo_value(bpm: f64) -> f64 {
    ((bpm * 1000.0 - 10000.0) / 512000.0).clamp(0.0, 1.0)
}

/// The text shown for an automation value: the target's own unit where known (spec: audio/voice-levels.md "Values
/// from automation").
pub fn value_text(s: &State, ch: u16, v: f64) -> String {
    let tgt = s.project.automation(ch).and_then(|a| a.target()).map(target::decode);
    match tgt {
        Some(target::Target::Tempo) => format!("{:.3} BPM", auto_tempo(v)),
        Some(target::Target::ChannelPan(_) | target::Target::MixerPan(_)) => crate::knobs::pan_text(((v - 0.5) * 2.0) as f32),
        Some(target::Target::ChannelPitch(_)) => format!("{:+} cents", os_engine::laws::auto_pitch_cents(v)),
        Some(target::Target::MixerVolume(_)) => crate::views::mixer::fader_db_text(v),
        Some(target::Target::MixerStrip(_,0)) => if v<=0.0 {"OUT".into()} else {format!("{:.0} Hz",os_dsp::channel_strip::cut_hz(v as f32))},
        // The rack's swing knob, mixer box and LED as they show the value (spec: flp/events/automation.md "Targets").
        Some(target::Target::MainSwing) => format!("{:.0}%", f64::from(target::swing_of(v)) / 1.28),
        Some(target::Target::MainPitch) => format!("{:+} cents", target::main_pitch_of(v)),
        Some(target::Target::ChannelMixerTrack(_)) => crate::views::rack::insert_name(target::mixer_track_of(v, crate::mixer::max_insert(&s.project))),
        Some(target::Target::ChannelOn(_)) => (if target::channel_on(v) { "On" } else { "Off" }).into(),
        Some(t @ (target::Target::ChannelParam(..) | target::Target::SlotParam(..))) => {
            crate::params::value_text(s, t, v).unwrap_or_else(|| format!("{:.0}%", v * 100.0))
        }
        _ => format!("{:.0}%", v * 100.0),
    }
}

/// Parse a typed value (percent, BPM or 0..1) back to 0..1.
pub fn parse_value(s: &State, ch: u16, text: &str) -> Option<f64> {
    let t = text.trim().trim_end_matches('%').trim_end_matches("BPM").trim();
    let v: f64 = t.parse().ok()?;
    let tgt = s.project.automation(ch).and_then(|a| a.target()).map(target::decode);
    Some(match tgt {
        Some(target::Target::Tempo) => tempo_value(v),
        _ if v > 1.0 || text.contains('%') => v / 100.0,
        _ => v,
    })
    .map(|v| v.clamp(0.0, 1.0))
}

// ---------------------------------------------------------------------------------------------------------
// Menus (§10)

pub fn options_menu(s: &State, x: f32, y: f32) -> Popup {
    crate::menu_layout::Menu::Playlist.popup(default_options_menu(s, x, y))
}

/// Replaces the shortcut letters of the tool hints/labels when the Logic Pro tool keys (A/F/V/M) are in use. The
/// second argument is `State::logic_keys()` (Studio look with the Logic Pro profile); FL Studio and Console keep the
/// classic letters P/B/C/T.
pub fn studio_tool_labels(text: &str, logic_keys: bool) -> String {
    if !logic_keys { return text.to_string(); }
    text.replace("(P)", "(A)")
        .replace("(B)", "(F)")
        .replace("(C)", "(V)")
        .replace("(T)", "(M)")
}

/// The tool menu of the Playlist (T in Studio): every Playlist tool, the current one checked, with its shortcut.
pub fn tool_menu(s: &State, x: f32, y: f32) -> Popup {
    let label = |t: PlTool| match t {
        PlTool::Draw => "Pencil (P)", PlTool::Paint => "Brush (B)", PlTool::Comp => "Comp (G)",
        PlTool::Slice => "Slice (C)", PlTool::Select => "Select (E)", PlTool::Delete => "Delete (D)",
        PlTool::Mute => "Mute (T)", PlTool::Zoom => "Zoom (Z)", PlTool::Slip => "Slip (S)",
        PlTool::Playback => "Playback / Clip Preview (Y)",
    };
    let items = PlTool::ALL.into_iter().chain([PlTool::Slip, PlTool::Playback]).map(|t| {
        PItem::new(studio_tool_labels(label(t), s.logic_keys()), Cmd::Tool(t)).mark(Mark::Radio(s.playlist.tool == t))
    }).collect();
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

pub(crate) fn default_options_menu(s: &State, x: f32, y: f32) -> Popup {
    let snap_items = snap_items(s);
    let tools = PlTool::ALL.into_iter().chain([PlTool::Slip, PlTool::Playback]).map(|t| {
        let label = match t {
            PlTool::Draw => "Pencil (P)", PlTool::Paint => "Brush (B)", PlTool::Comp => "Comp (G)",
            PlTool::Slice => "Slice (C)", PlTool::Select => "Select (E)", PlTool::Delete => "Delete (D)",
            PlTool::Mute => "Mute (T)", PlTool::Zoom => "Zoom (Z)", PlTool::Slip => "Slip (S)",
            PlTool::Playback => "Playback / Clip Preview (Y)",
        };
        PItem::new(studio_tool_labels(label, s.logic_keys()), Cmd::Tool(t)).mark(Mark::Radio(s.playlist.tool == t))
    }).collect();
    let items = vec![
        PItem::sub(
            "Edit",
            vec![
                PItem::new("Undo", Cmd::Undo).key("Ctrl+Z"),
                PItem::new("Cut", Cmd::Cut).key("Ctrl+X"),
                PItem::new("Copy", Cmd::Copy).key("Ctrl+C"),
                PItem::new("Paste", Cmd::Paste).key("Ctrl+V"),
                PItem::new("Duplicate", Cmd::Duplicate).key("Ctrl+B"),
                PItem::new("Delete", Cmd::Delete).key("Del"),
                PItem::sep(),
                PItem::new("Shift left", Cmd::ShiftTime(-1)).key("Shift+Left"),
                PItem::new("Shift right", Cmd::ShiftTime(1)).key("Shift+Right"),
                PItem::new("Shift up", Cmd::ShiftTracks(-1)).key("Shift+Up"),
                PItem::new("Shift down", Cmd::ShiftTracks(1)).key("Shift+Down"),
                PItem::sub("Transpose selected clips", [
                    ("Up one semitone", 1, "Alt+Up"),
                    ("Down one semitone", -1, "Alt+Down"),
                    ("Up an octave", 12, "Ctrl+Alt+Up"),
                    ("Down an octave", -12, "Ctrl+Alt+Down"),
                ].into_iter().map(|(label, n, key)| PItem::new(label, Cmd::Transpose(n)).key(key)).collect())
                    .dim(s.playlist.sel.is_empty()),
                PItem::new("Make unique", Cmd::MakeUnique).key("Shift+Ctrl+C"),
                PItem::sep(),
                PItem::new("Mute", Cmd::Mute(true)).key("Alt+M"),
                PItem::new("Unmute", Cmd::Mute(false)).key("Shift+Alt+M"),
                PItem::sep(),
                PItem::new("Insert space", Cmd::InsertSpace).key("Ctrl+Ins"),
                // FL's two entries; Lemon Studio's Insert space already slices, so both do the same (what FL's plain
                // Insert space does with a crossing clip is not measured: ui/playlist-chop.md §3).
                PItem::new("Slice and insert space", Cmd::InsertSpace).key("Ctrl+Alt+Ins"),
                PItem::new("Delete space", Cmd::DeleteSpace).key("Ctrl+Del"),
                PItem::sep(),
                PItem::new("Merge pattern clips", Cmd::MergeClips(false)).key("Ctrl+G"),
                PItem::new("Merge similar pattern clips", Cmd::MergeClips(true)).key("Shift+Ctrl+G"),
                PItem::new("Merge automation clips", Cmd::MergeAutomation).key("Ctrl+Alt+G"),
                PItem::sep(),
                PItem::new("Pitch selected audio clips one semitone down", Cmd::PitchSelected(-1)).key("7"),
                PItem::new("Pitch selected audio clips one semitone up", Cmd::PitchSelected(1)).key("8"),
                PItem::new("Reverse selected audio clips", Cmd::ReverseSelected).key("9"),
                PItem::sep(),
                PItem::new("Automatic crossfades", Cmd::AutoCrossfades).mark(Mark::Check(s.session.project.auto_crossfades.unwrap_or(false))),
                crate::playlist_tracks::drops::menu(s),
            ].into_iter().chain(compound::menu(s)).collect(),
        ),
        PItem::sub(
            "Tools",
            vec![
                PItem::new(crate::what_now::LABEL, Cmd::WhatNow),
                PItem::new(crate::energy::LABEL, Cmd::Energy),
                PItem::new(crate::how_made::LABEL, Cmd::HowMade),
                PItem::new(crate::how_it_was::LABEL, Cmd::HowItWas),
                PItem::new("Consolidate arranger selection", Cmd::Consolidate).key("Ctrl+Alt+C"),
                PItem::new("Export all arranger tracks", Cmd::ExportTracks),
                PItem::new("Quick quantize start times", Cmd::QuantizeStarts),
                PItem::new("Check audio clips", Cmd::CheckAudio),
                PItem::new("Clone selected playlist track(s)", Cmd::CloneTracks).key("Shift+Ctrl+B"),
            ].into_iter().chain(crate::workspace_visibility::shown(consolidate::MASTER_VISIBILITY)
                .then(|| PItem::new("Bounce Master mix to Playlist", Cmd::MasterBounce)))
                .chain(range_gain::item(s, None)).collect(),
        ),
        PItem::sub("Tool", tools),
        PItem::sub("Snap", snap_items),
        PItem::sub("Visible clip controls", [PickKind::Audio, PickKind::Automation, PickKind::Pattern].into_iter().map(|k| {
            PItem::new(match k { PickKind::Audio => "Audio controls", PickKind::Automation => "Automation controls", PickKind::Pattern => "Pattern color controls" }, Cmd::Control(crate::playlist_controls::Control::Show(k))).mark(Mark::Check(s.playlist.controls.shown == Some(k)))
        }).collect()),
        PItem::sub("Audio clip options", crate::playlist_controls::items(s, PickKind::Audio)),
        PItem::sub("Automation editing", crate::playlist_controls::items(s, PickKind::Automation)),
        PItem::sub("Pattern note colors", crate::playlist_controls::items(s, PickKind::Pattern)),
        PItem::sub(
            "Select",
            vec![
                PItem::new("Deselect", Cmd::Deselect).key("Ctrl+D"),
                PItem::new("Select all", Cmd::SelectAll).key("Ctrl+A"),
                PItem::new("Select by selected source", Cmd::SelectSource).key("Shift+C"),
                PItem::new("Select muted", Cmd::SelectMuted),
                PItem::new("Invert selection", Cmd::InvertSelection).key("Shift+I"),
                PItem::sep(),
                PItem::new("Select time around selection", Cmd::SelectTime).key("Ctrl+Enter"),
            ],
        ),
        PItem::sub(
            "Group",
            vec![PItem::new("Group", Cmd::GroupClips).key("Shift+G"), PItem::new("Ungroup", Cmd::UngroupClips).key("Alt+G")],
        ),
        PItem::sub(
            "Zoom",
            vec![
                PItem::new("Zoom in", Cmd::ZoomIn).key("PgUp"),
                PItem::new("Zoom out", Cmd::ZoomOut).key("PgDn"),
                PItem::new("Zoom out far", Cmd::ZoomAll).key("Shift+4"),
                PItem::new("Zoom on selection", Cmd::ZoomSelection).key("Shift+5"),
            ],
        ),
        PItem::sub("Time markers", time_marker_items(s)),
        PItem::sub("Quantize song jumps", jump_items(s)),
        PItem::sep(),
        PItem::new("Reset empty tracks", Cmd::ResetEmptyTracks),
        PItem::new("Collapse all grouped tracks", Cmd::CollapseAll(true)),
        PItem::new("Expand all grouped tracks", Cmd::CollapseAll(false)),
        PItem::sep(),
        PItem::new("Prepare for performance mode", Cmd::PerfPrepare),
        PItem::new("Performance mode", Cmd::PerfToggle).key(if s.fl_keys() { "" } else { "Ctrl+P" }).mark(Mark::Check(crate::perform::on(s))),
        PItem::new("Performance clip progress", Cmd::PerfClipProgress).mark(Mark::Check(s.playlist.perf_clip_progress)),
        PItem::new("Performance track progress", Cmd::PerfTrackProgress).mark(Mark::Check(s.playlist.perf_track_progress)),
        PItem::new("Ctrl+click triggers +Scene", Cmd::PerfPlusScene).mark(Mark::Check(s.playlist.perf_plus_scene)),
        PItem::new("Velocity picks sub-clips", Cmd::PerfVelocitySubclips).mark(Mark::Check(s.playlist.perf_velocity_subclips)),
    ];
    let mut remaining=items;
    let mut take=|label:&str| {let i=remaining.iter().position(|p|p.label==label).expect("playlist menu entry");remaining.remove(i)};
    let detail=crate::prefs::text("playlist_wave_detail").and_then(|v|v.parse::<u8>().ok()).unwrap_or(0);
    let mut view = vec![
        take("Zoom"),
        take("Visible clip controls"),
        PItem::sub("Waveform detail when zoomed", ["Standard", "High", "Maximum (sample detail)"].iter()
            .enumerate().map(|(i, label)| PItem::new(*label, Cmd::WaveDetail(i as u8)).mark(Mark::Radio(detail == i as u8))).collect()),
    ];
    if crate::workspace_visibility::shown(transients::COLORS_VISIBILITY) {
        view.push(transients::WaveColors::menu());
    }
    if crate::workspace_visibility::shown(crate::playlist_grid::VISIBILITY) {
        let style = &crate::playlist_grid::STYLE;
        let current = crate::prefs::index(style);
        view.push(PItem::sub("Grid line style", style.choices.iter().enumerate()
            .map(|(i, label)| PItem::new(*label, Cmd::Pref(style, i)).mark(Mark::Radio(i == current))).collect()));
    }
    view.extend(crate::scoring::view_menu(s));
    view.extend(crate::advanced_theme::Target::PlaylistGrid.item(s));
    let mut items = vec![
        take("Edit"),take("Select"),take("Group"),PItem::sep(),take("Tool"),take("Snap"),
        crate::playlist_motion::menu_item(),
        PItem::sub("Clip options",vec![take("Audio clip options"),take("Automation editing"),take("Pattern note colors")]),
        PItem::sub("View", view),
        take("Time markers"),PItem::sep(),crate::playlist_tracks::keyboard_picker_item(),take("Tools"),PItem::sub("Track cleanup",vec![take("Reset empty tracks")]),
        take("Quantize song jumps"),PItem::sep(),
        take("Collapse all grouped tracks"),take("Expand all grouped tracks"),PItem::sep(),
        take("Prepare for performance mode"),take("Performance mode"),take("Performance clip progress"),
        take("Performance track progress"),take("Ctrl+click triggers +Scene"),take("Velocity picks sub-clips"),
    ];
    if regions::shown(){
        let i=items.iter().position(|p|p.label=="Time markers").unwrap();
        items.insert(i,PItem::sub("Regions",regions::menu(s,None)));
    }
    items.retain(|item| item.cmd != Cmd::ClipSnapAnimation || crate::workspace_visibility::shown(crate::playlist_motion::VISIBILITY));
    if !crate::workspace_visibility::shown(merge::VISIBILITY) && let Some(edit) = items.first_mut() {
        edit.children.retain(|item| !matches!(item.cmd, Cmd::MergeClips(_) | Cmd::MergeAutomation));
    }
    if !crate::workspace_visibility::shown(TRANSPOSE_VISIBILITY) {
        if let Some(edit) = items.first_mut() {
            edit.children.retain(|item| item.label != "Transpose selected clips");
        }
    }
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// The ▸ menu's Time markers submenu (§7a), in FL's order. FL's Ctrl+T for Add auto is not bound: in Lemon Studio
/// Ctrl+T switches the typing keyboard. Add two... is greyed without a time selection, as in FL. Add one every and
/// Add key marker open their lists as menus of their own (a submenu holds no submenus here).
fn time_marker_items(s: &State) -> Vec<PItem> {
    let two = PItem::new("Add two...", Cmd::AddTwoMarkers);
    vec![
        PItem::sub("Marker profiles",vec![PItem::new("Save profile...",Cmd::MarkerProfile(0)),PItem::new("Load and replace markers...",Cmd::MarkerProfile(1)),PItem::new("Merge profile...",Cmd::MarkerProfile(2)),PItem::new("Manage profiles...",Cmd::MarkerProfile(3))]),
        PItem::new("Add one...", Cmd::AddMarker).key("Alt+T"),
        PItem::new("Add auto", Cmd::AddAutoMarker),
        if s.project.playlist_loop.is_some() { two } else { two.off() },
        PItem { children: every_items(), ..PItem::new("Add one every", Cmd::MarkerEveryMenu) },
        PItem::new("Add jump to next bar", Cmd::AddJumpMarker),
        PItem::new("Add time signature change...", Cmd::AddSignature).key("Shift+Alt+T"),
        PItem { children: key_items(s), ..PItem::new("Add key marker", Cmd::KeyMarkerMenu) },
        PItem::new("Place loop", Cmd::PlaceLoop).key("Shift+T"),
        PItem::new("Delete", Cmd::DeleteMarkers),
        PItem::new("Change to marker loop", Cmd::ToMarkerLoop),
    ]
}

/// Quantize song jumps ▸ (§7a): Off, Beats, Bars, 2, 4 or 8 bars.
fn jump_items(s: &State) -> Vec<PItem> {
    JUMP_UNITS.iter().enumerate().map(|(k, l)| PItem::new(*l, Cmd::JumpQuantize(k as u8)).mark(Mark::Radio(s.playlist.jump_quantize == k as u8))).collect()
}

const JUMP_UNITS: [&str; 6] = ["Off", "Beats", "Bars", "2 bars", "4 bars", "8 bars"];

/// The unit a song position move waits for while the song plays (Quantize song jumps), in ticks; `None` = Off. Bars
/// are the project's (time signature markers do not change them).
pub(crate) fn jump_unit(s: &State) -> Option<u32> {
    let bar = s.project.bar_ticks();
    match s.playlist.jump_quantize {
        1 => Some(u32::from(s.project.ppq.max(1))),
        2 => Some(bar),
        3 => Some(bar * 2),
        4 => Some(bar * 4),
        5 => Some(bar * 8),
        _ => None,
    }
}

/// Add key marker ▸ (§7a), FL's two columns: "Root note" with C … B (radio), then "Scale" with Default, Black notes
/// and the scale list; the scale last added is checked.
pub(crate) fn key_items(s: &State) -> Vec<PItem> {
    let pl = &s.playlist;
    let mut items = vec![PItem::head("Root note")];
    items.extend(os_model::NOTE_NAMES.iter().enumerate().map(|(k, n)| PItem::new(*n, Cmd::KeyRoot(k as u8)).mark(Mark::Radio(pl.key_root == k as u8))));
    items.extend([PItem::col(), PItem::head("Scale")]);
    let check = |k: i32| Mark::Check(pl.key_scale == k);
    items.extend([PItem::new("Default", Cmd::AddKeyMarker(-1)).mark(check(-1)), PItem::new("Black notes", Cmd::AddKeyMarker(-2)).mark(check(-2)), PItem::sep()]);
    items.extend(os_model::SCALES.iter().enumerate().map(|(k, (n, _))| PItem::new(*n, Cmd::AddKeyMarker(k as i32)).mark(check(k as i32))));
    items
}

/// Add one every ▸ (§7a): every bar, 2, 4 or 8 bars.
fn every_items() -> Vec<PItem> {
    [(1, "Bar"), (2, "2 bars"), (4, "4 bars"), (8, "8 bars")].into_iter().map(|(n, l)| PItem::new(l, Cmd::MarkerEvery(n))).collect()
}

/// The magnet's Snap menu and the ▸ menu's Snap submenu (§4): Main, Line, Cell, (none) to Bar; Events and Markers
/// catch clip edges and timeline markers.
fn snap_items(s: &State) -> Vec<PItem> {
    let now = s.playlist.snap;
    let radio = |p: EditorSnap| PItem::new(p.label(), Cmd::Snap(p)).mark(Mark::Radio(now == p));
    let mut items = vec![radio(EditorSnap::Main), PItem::sep(), radio(EditorSnap::Grid(Snap::Line)), radio(EditorSnap::Grid(Snap::Cell)), PItem::sep()];
    items.extend(Snap::MENU.iter().filter(|sn| !matches!(sn, Snap::Line | Snap::Cell)).map(|&sn| radio(EditorSnap::Grid(sn))));
    items.extend([PItem::sep(), radio(EditorSnap::Events), radio(EditorSnap::Markers)]);
    crate::detailed_grid::Control::Playlist.append(s,&mut items);
    items.extend([PItem::sep(), PItem::new(ABSOLUTE_TRIM_LABEL, Cmd::AbsoluteTrimSnap)
        .mark(Mark::Check(crate::workspace_visibility::shown(ABSOLUTE_TRIM_SNAP)))]);
    items
}

pub fn snap_menu(s: &State, x: f32, y: f32) -> Popup {
    Popup { x, y, items: snap_items(s), sub: None, scroll: [0; 2], cascade: Vec::new() }
}

pub(crate) const PROJECT_NAME_VISIBILITY: &str = "visible_playlist-project-name";

pub(crate) const CLIP_ROUTE_DRAG_VISIBILITY: &str = "visible_playlist-clip-route-drag";

pub(crate) fn clip_route_row(s: &State, clip: usize) -> Option<usize> {
    let ClipSource::Channel(channel) = clips(s).get(clip)?.source else { return None };
    s.project.channels.iter().position(|c| c.index == channel)
}

pub fn clip_menu(s: &State, i: usize, x: f32, y: f32) -> Popup {
    if clips(s).get(i).is_some_and(|clip| compound::is_collapsed(s, clip))
        && let Some(popup) = compound::block_menu(s, i, x, y) { return popup; }
    use crate::menu_layout::Menu;
    let (menu, items): (Menu, _) = default_clip_menu(s, i);
    menu.popup(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() })
}

/// The menu of clip `i` before the profile's own arrangement of it.
pub(crate) fn default_clip_menu(s: &State, i: usize) -> (crate::menu_layout::Menu, Vec<PItem>) {
    use crate::menu_layout::Menu;
    let c = clips(s)[i].clone();
    let kind = source_kind(s, c.source);
    let menu = match kind {
        PickKind::Audio => Menu::AudioClip,
        PickKind::Pattern => Menu::PatternClip,
        PickKind::Automation => Menu::AutomationClip,
    };
    let align = kind == PickKind::Audio
        && crate::workspace_visibility::shown("visible_playlist-vocal-align")
        && crate::vocal_align::available(s, i);
    let comp = kind == PickKind::Audio && crate::comping::parent(s, c.track).is_some();
    let mut items = clip_menu_items(kind, i, c.muted, align, comp, s.project.playlist_loop.is_some(), s.playlist.stretch);
    if kind == PickKind::Audio {
        items.push(PItem::new("Reverse", Cmd::ClipReverse(i)).key("9").mark(Mark::Check(c.reversed())));
        if c.pitch_cents() != 0 {
            items.push(PItem::new("Reset pitch", Cmd::ClipResetPitch(i)));
        }
        items.extend(crate::clip_chop::menu_items(&s.session, i));
        items.push(crate::auto_targets::automate_item(i));
    }
    let menu_locked = c.position_locked;
    for item in &mut items {
        if item.cmd == Cmd::ClipPositionLock(i) {
            item.mark = Mark::Check(menu_locked);
        }
        if menu_locked && item.cmd == Cmd::ClipDelete(i) {
            item.enabled = false;
        }
    }
    if kind == PickKind::Audio {
        items.extend(clip_pitch::item(s, i));
        if let Some(styles) = items.iter_mut().find(|item| item.label == crate::clip_styles::MENU) {
            *styles = crate::clip_styles::menu(s, i);
        }
        if let Some(processing) = items.iter_mut().find(|item| item.label == "Audio processing") {
            processing.children.extend(range_gain::item(s, Some(i)));
            if crate::mix_assistant::auto_vocal_available(s, i) {
                processing.children.push(PItem::new("Auto Vocal…", Cmd::AutoVocal(i)));
            }
        }
        let selected = s.playlist.sel.iter().filter(|&&index| clips(s).get(index)
            .is_some_and(|clip| source_kind(s, clip.source) == PickKind::Audio)).count();
        if s.playlist.sel.contains(&i) && selected >= 2 && crate::workspace_visibility::shown(transients::DISTRIBUTE_VISIBILITY) {
            items.push(PItem::new("Move slices to separate tracks", Cmd::DistributeSlices(i)));
        }
    }
    if c.compound.is_some() { items.extend(compound::menu(s)); }
    if kind == PickKind::Audio
        && crate::workspace_visibility::shown(crate::vocal_align::PITCH_VISIBILITY)
        && crate::vocal_align::available(s, i)
    {
        items.push(PItem::new("Tune to this reference vocal…", Cmd::TuneToReference(i)));
    }
    if kind == PickKind::Automation
        && let ClipSource::Channel(ch) = c.source
        && s.project.automation(ch).is_some()
    {
        let overlaid = automation_is_overlaid(s, &c);
        if overlaid {
            items.insert(1, PItem::new("Move to its own track", Cmd::ClipMoveOwnTrack(i)));
        } else if c.independent_automation || automation_attach_row(s, &c).is_some_and(|r| r != c.track) {
            items.insert(1, PItem::new("Attach to clip track", Cmd::ClipAttachToTrack(i)));
        }
    }
    if kind != PickKind::Audio && s.playlist.sel.len() >= 2 && s.playlist.sel.contains(&i)
        && crate::workspace_visibility::shown(merge::VISIBILITY)
    {
        items.insert(1, if kind == PickKind::Automation {
            PItem::new("Merge automation clips", Cmd::MergeAutomation).key("Ctrl+Alt+G")
        } else {
            PItem::new("Merge pattern clips", Cmd::MergeClips(false)).key("Ctrl+G")
        });
    }
    if crate::workspace_visibility::shown(crate::arranger::VISIBLE) {
        if crate::arranger::linked_clip(s, &c) {
            items.insert(0, PItem::new("Edit in ML Arranger", Cmd::EditArranger(i)));
        }
        if kind != PickKind::Automation && !c.muted {
            let mut players: Vec<_> = [
                ("Add drummer", 1), ("Add bass player", 2), ("Add keys player", 4),
                ("Add synth player", 8), ("Add guitar player", 16),
            ].into_iter().map(|(label, mask)| PItem::new(label, Cmd::ArrangerFromClip(i, mask))).collect();
            if crate::arranger::band::visible() && crate::workspace_visibility::shown(crate::arranger::QUICK_VISIBLE) {
                players.push(PItem::new("Add rhythm section", Cmd::ArrangerFromClip(i, 3)));
                players.push(PItem::new("Add full band", Cmd::ArrangerFromClip(i, 31)));
                players.push(PItem::new("Add custom band…", Cmd::ArrangerBand(i, None)));
                let saved: Vec<_> = crate::arranger::band::names().into_iter()
                    .map(|(slot,name)| PItem::new(name, Cmd::ArrangerBand(i, Some(slot)))).collect();
                if !saved.is_empty() { players.push(PItem::sub("My bands", saved)); }
            }
            items.push(PItem::sub("ML Arranger", players));
        }
    }
    if crate::attached_mixer::active(s)&&kind==PickKind::Pattern{items.push(PItem::new("Use this track's instrument",Cmd::TrackLink(crate::playlist_links::Command::Retarget(i))).dim(crate::playlist_links::mode(s,c.track)!=os_model::PlaylistTrackMode::Instrument));}
    (menu, items)
}

fn clip_position_lock_item(index: usize, locked: bool) -> Option<PItem> {
    crate::workspace_visibility::shown(CLIP_LOCK_VISIBILITY).then(|| {
        PItem::new("Lock clip position", Cmd::ClipPositionLock(index)).mark(Mark::Check(locked))
    })
}

pub(crate) fn clip_menu_items(
    kind: PickKind, i: usize, muted: bool, align: bool, comp: bool, range: bool, stretch: bool,
) -> Vec<PItem> {
    if kind == PickKind::Audio {
        use crate::loop_fit::Fit;
        let mut time = vec![
            PItem::new("Detect tempo and key", Cmd::FitLoop(i, Fit::Detect)),
            PItem::new("Make it fit", Cmd::FitLoop(i, Fit::Auto)),

            PItem::sep(),
            PItem::new("Half length (double time)", Cmd::FitLoop(i, Fit::Half)),
            PItem::new("Double length (half time)", Cmd::FitLoop(i, Fit::Double)),
            PItem::sub("Fit to bars", [(1, "Fit to 1 bar(s)"), (2, "Fit to 2 bar(s)"), (4, "Fit to 4 bar(s)"), (8, "Fit to 8 bar(s)"), (16, "Fit to 16 bar(s)")].into_iter()
                .map(|(n, label)| PItem::new(label, Cmd::FitLoop(i, Fit::Bars(n)))).collect()),
            PItem::new("Reset to original duration", Cmd::FitLoop(i, Fit::Reset)),
            PItem::sep(),
            PItem::new("Stretch clip edges", Cmd::FitLoop(i, Fit::Edges)).mark(Mark::Radio(stretch)),
            PItem::new("Trim clip edges", Cmd::FitLoop(i, Fit::Trim)).mark(Mark::Radio(!stretch)),
        ];
        if crate::workspace_visibility::shown("visible_playlist-warp") {
            time.push(PItem::new("Edit audio timing", Cmd::Warp(i)));
        }
        if crate::workspace_visibility::shown(transients::SLICE_VISIBILITY) {
            time.push(PItem::new("Slice at transients…", Cmd::TransientSlice(i)));
        }
        time.push(PItem::new(crate::mouth::LABEL, Cmd::Beatbox(i)));
        // Keep quick fit at the top and use the submenu for detailed timing edits.
        let quick_fit = time.remove(1);
        let mut items = vec![
            PItem::head("Audio clip"),
            PItem::new("Send to mixer track...", Cmd::ClipRoute(i)).key(
                if crate::workspace_visibility::shown(CLIP_ROUTE_DRAG_VISIBILITY) { "Drag to Mixer" } else { "" }
            ),
            PItem::new("Preview", Cmd::ClipPreview(i)),
            PItem::new("Muted", Cmd::ClipMute(i)).mark(Mark::Check(muted)),
            PItem::new("Rename...", Cmd::ClipRename(i)),
            PItem::new("Make Unique", Cmd::ClipUnique(i)).key("Shift+Ctrl+C"),
            PItem::new("Make unique as sample", Cmd::ClipUniqueSample(i)),
            PItem::sep(),
            PItem::new("Clip effects...", Cmd::ClipEffects(i)),
            PItem::sub(crate::clip_styles::MENU, crate::clip_styles::items(i)),
            quick_fit,
        ];
        if crate::workspace_visibility::shown(crate::stem_separation::VISIBILITY) {
            items.push(PItem::new("Stem separation...", Cmd::SeparateStems(i)));
        }
        if crate::workspace_visibility::shown("visible_playlist-custom-swatches") {
            items.insert(4, PItem::new("Change color...", Cmd::ClipColor(i)));
        }
        if crate::workspace_visibility::shown(crate::scoring::CHORDS) {
            items.insert(2, PItem::new("Extract Chords", Cmd::Scoring(crate::scoring::Command::Extract(i))));
        }
        if crate::workspace_visibility::shown(crate::mix_prep::VISIBILITY) {
            items.push(PItem::new("Prepare stems…", Cmd::MixPrep(i)));
        }
        if crate::workspace_visibility::shown(tesla::repair::VISIBILITY) {
            items.push(PItem::new("Repair...", Cmd::CleanupAudio(i)));
        }
        if align {
            items.push(PItem::new("Vocal Align to this clip…", Cmd::VocalAlign(i)));
        }
        items.extend([
            PItem::sub("Time / stretching", time),
            PItem::sub("Audio processing", {let mut items=vec![
                PItem::new("Strip silence...", Cmd::StripSilence(i)),
                PItem::sub("Normalize audio clips", crate::clip_normalize::Mode::ALL.into_iter()
                    .map(|mode| PItem::new(mode.label(), Cmd::Normalize(i, mode))).collect()),
                PItem::new("Edit with ARA...", Cmd::AraMenu(i)),
                PItem::new("Show channel settings", Cmd::ClipChannel(i)),
                PItem::sep(),
                PItem::new("Pitch one semitone down", Cmd::ClipPitch(i, -1)),
                PItem::new("Pitch one semitone up", Cmd::ClipPitch(i, 1)),
                PItem::sep(),
                PItem::new("Fill gaps with this clip", Cmd::FillGaps(i)),
            ];
            if crate::workspace_visibility::shown(send_to_chop::VISIBILITY) {
                items.push(PItem::new(send_to_chop::LABEL, Cmd::SendToChop(i)));
            }
            if crate::workspace_visibility::shown(crate::signal_tools::AFTER) {
                items.push(PItem::new("Show processed waveform", Cmd::ClipSignal(i,crate::signal_tools::Mode::After)));
                items.push(PItem::new("Show original waveform", Cmd::ClipSignal(i,crate::signal_tools::Mode::Before)));
            }
            if crate::workspace_visibility::shown(crate::signal_tools::DELTA) {
                items.push(PItem::new("Bounce FX delta only",Cmd::ClipSignal(i,crate::signal_tools::Mode::Delta)));
            }
            if crate::workspace_visibility::shown(crate::midi_extraction::VISIBILITY) {
                items.push(PItem::new("Extract MIDI...", Cmd::ExtractMidi(i)));
            }
            items}),
            PItem::sub("Select & organize", {
                let mut organize = vec![
                    PItem::new("Loop this clip", Cmd::LoopClip(i)),
                    PItem::new("Select all similar clips", Cmd::ClipSelectSimilar(i)),
                ];
                organize.push(PItem::new("Random color", Cmd::ClipRandomColor(i)));
                organize
            }),
        ]);
        if comp {
            let selected = PItem::new("Use selected time range in comp", Cmd::CompUse(i, true));
            let mut comping_items = vec![
                PItem::new("Use entire take in comp", Cmd::CompUse(i, false)),
                if range { selected } else { selected.off() },
                PItem::sep(),
            ];
            for ms in crate::comping::CROSSFADE_CHOICES_MS {
                let label = if ms == 0 { "Crossfade: off".to_string() } else { format!("Crossfade: {ms} ms") };
                comping_items.push(PItem::new(label, Cmd::CompCrossfade(ms))
                    .mark(Mark::Radio(crate::comping::crossfade_ms() == ms)));
            }
            items.push(PItem::sub("Comping", comping_items));
        }
        items.splice(4..4, clip_position_lock_item(i, false));
        items.insert(2, PItem::sub("Mixer routing", crate::send_to_mixer::items(crate::send_to_mixer::Of::Clip(i))));
        items.extend([PItem::sep(), PItem::new("Delete", Cmd::ClipDelete(i))]);
        return items;
    }
    let mut items=vec![
        PItem::head(match kind {PickKind::Pattern=>"Pattern clip",PickKind::Audio=>"Audio clip",PickKind::Automation=>"Automation clip"}),
        PItem::new("Preview",Cmd::ClipPreview(i)),
        PItem::new("Muted",Cmd::ClipMute(i)).mark(Mark::Check(muted)),
        PItem::new("Rename...",Cmd::ClipRename(i)),
        PItem::new("Random color",Cmd::ClipRandomColor(i)),
        PItem::sep(),
    ];
    match kind {
        PickKind::Pattern => {
            if crate::workspace_visibility::shown(crate::scoring::CHORDS) {
                items.insert(1, PItem::new("Extract Chords", Cmd::Scoring(crate::scoring::Command::Extract(i))));
            }
            items.push(PItem::new("Edit selected MIDI clips together",Cmd::ClipSession(i)));
            items.push(PItem::new("Edit pattern",Cmd::ClipEditSource(i)));
            if crate::workspace_visibility::shown("visible_pattern-midi-file") {
                let gesture = if cfg!(target_os = "macos") {
                    "Cmd+Option+drag"
                } else if cfg!(windows) {
                    "Ctrl+Alt+drag"
                } else {
                    ""
                };
                items.push(PItem::new("Export pattern as MIDI...", Cmd::PatternMidiFile(i)).key(gesture));
            }
            items.push(PItem::new("Reset pattern stretch",Cmd::ResetPatternStretch(i)));
        }
        _ => {}
    }
    if crate::workspace_visibility::shown("visible_playlist-custom-swatches") {
        items.insert(4, PItem::new("Change color...", Cmd::ClipColor(i)));
    }
    if kind == PickKind::Pattern {items.push(PItem::new("Make Unique",Cmd::ClipUnique(i)));}
    items.push(PItem::new("Loop this clip", Cmd::LoopClip(i)));
    items.push(PItem::new("Select all similar clips",Cmd::ClipSelectSimilar(i)));
    items.push(PItem::sep());
    items.splice(3..3, clip_position_lock_item(i, false));
    items.push(PItem::new("Delete",Cmd::ClipDelete(i)));
    items
}

/// The commands of a picker item's menu (§10a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickCmd {
    Preview,
    SelectInPlaylist,
    Group,
    Rename,
    ChangeColor,
    RandomColor,
    LoadSample,
    EditSample,
    CutItself,
    Clone,
    Delete,
}

/// Right-click on an audio or automation clip in the picker (§10a): its channel's menu, as FL shows it there.
pub fn pick_menu(s: &State, ch: u16, x: f32, y: f32) -> Popup {
    let audio = source_kind(s, ClipSource::Channel(ch)) == PickKind::Audio;
    let it = |label: &'static str, c: PickCmd| PItem::new(label, Cmd::Pick(c, ch));
    let mut items = Vec::new();
    if audio {
        items.push(it("Preview", PickCmd::Preview));
    }
    items.extend([
        it("Select in arranger", PickCmd::SelectInPlaylist),
        it("Group selected...", PickCmd::Group),
        PItem::sep(),
        it("Rename, color and icon...", PickCmd::Rename),
        it("Change color...", PickCmd::ChangeColor),
        it("Random color", PickCmd::RandomColor),
        match s.project.channels.iter().position(|c| c.index == ch) {
            Some(row) => crate::channel_icons::menu(s, crate::channel_icons::Target::Channel(row)),
            None => PItem::not_yet("Change icon..."),
        },
        PItem::sep(),
    ]);
    if audio {
        // Greyed while the channel has no sample to open.
        let edit = it("Edit sample...", PickCmd::EditSample);
        let has = s.project.channel(ch).is_some_and(|c| c.sample_path.as_deref().is_some_and(|p| !p.is_empty()));
        items.extend([it("Load sample...", PickCmd::LoadSample), if has { edit } else { edit.off() }]);
    }
    // Ticked while the channel's cut and cut by are one group, as on the rack's channel menu (ui/channel-rack.md §18).
    let cuts = s.project.channel(ch).is_some_and(|c| crate::rack::cuts_itself(&c.misc));
    items.extend([it("Chokes itself", PickCmd::CutItself).mark(Mark::Check(cuts)), PItem::sep(), it("Clone", PickCmd::Clone)]);
    if !audio {
        items.push(it("Clone with links", PickCmd::Clone));
    }
    items.push(it("Delete...", PickCmd::Delete));
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Runs a picker item's command on the channel with index `ch` (§10a).
fn pick(app: &mut App, c: PickCmd, ch: u16) -> Option<String> {
    let row = app.state.project.channels.iter().position(|x| x.index == ch)?;
    let src = ClipSource::Channel(ch);
    let at = crate::patterns::box_at_mouse(app.mouse);
    let s = &mut app.state;
    match c {
        PickCmd::Preview => {
            // The source as one clip of its own length (the fitted length, else that of a clip of it).
            let fit = audio_fits(s).and_then(|f| f.channels.get(&ch).copied().flatten()).map(|(t, _)| t.round().max(1.0) as u32);
            let len = fit.or_else(|| clips(s).iter().find(|c| c.source == src).map(|c| c.length))?;
            app.preview_clip(&Clip::new(0, len, 0, src));
        }
        PickCmd::SelectInPlaylist => s.playlist.sel = clips(s).iter().enumerate().filter(|(_, c)| c.source == src).map(|(i, _)| i).collect(),
        PickCmd::Group => crate::rack::open_box(s, crate::rack::RBox::GroupSel, at),
        PickCmd::Rename => crate::rack::open_box(s, crate::rack::RBox::Channel(row), at),
        PickCmd::ChangeColor => {
            crate::rack::open_box(s, crate::rack::RBox::Channel(row), at);
            if let Some(b) = s.pat_ui.name_box.as_mut() {
                b.palette = true; b.live_color = true;
            }
        }
        PickCmd::RandomColor => {
            crate::rack::random_color(s, row, u64::from(ch));
            s.piano.dirty = true;
        }
        PickCmd::LoadSample => return crate::rack::run(app, crate::rack::RCmd::LoadSample(row)),
        PickCmd::EditSample => return edit_sample(app, row),
        // Through the rack's command, so it is one undo step there too.
        PickCmd::CutItself => return crate::rack::run(app, crate::rack::RCmd::CutItself(row)),
        PickCmd::Clone => crate::rack::clone_rows(app, &[row]),
        PickCmd::Delete => crate::rack::ask_delete(s, vec![row]),
    }
    None
}

/// Edit sample... of a picker item (Lemon Studio's design; the original opens its audio editor): rack row `row`'s
/// sample goes into Tesla on the master track, its first Tesla when that holds no sample, else a new one in the first
/// free slot, as Open capture in audio editor puts the retro audio capture there (spec: plugins/tesla/README.md
/// "Recording into Tesla from AQUILA"). Tesla keeps the file's path; the channel keeps its sample as it was.
fn edit_sample(app: &mut App, row: usize) -> Option<String> {
    let path = app.state.project.channels.get(row)?.sample_path.clone().filter(|p| !p.is_empty())?;
    let file = std::path::PathBuf::from(crate::plugins::resolve_sample(&path));
    let name = file.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    // A WAV keeps its own sample format; other files are decoded as the engine plays them.
    let sample = match std::fs::read(&file).map_err(|e| e.to_string()).and_then(|b| tesla::wav::read(&b)) {
        Ok(s) => s,
        Err(_) => match os_engine::sample::load(&file) {
            Ok(s) => tesla::sample::Sample::from_channels(s.rate, vec![s.left, s.right], tesla::sample::Format::Float32),
            Err(e) => return Some(format!("{name} could not be read: {e}")),
        },
    };
    let text = file.to_string_lossy().into_owned();
    if app.tesla_for_recording(0, |s| {
        s.sample = sample;
        s.path = text;
    }) {
        Some(format!("{name} is in the audio editor"))
    } else {
        app.state.message.take()
    }
}

/// "Edit automation clip..." of a parameter menu (spec: plugins/plugin-parameters.md §5.2, a Lemon Studio choice): the
/// playlist comes to the front with automation clip channel `ch` as the current clip source, its clips in the shown
/// arrangement selected, and the first of them in view (its start at the left edge, its track at the top). Whether the
/// arrangement has one.
pub fn reveal_source(s: &mut State, ch: u16) -> bool {
    let src = ClipSource::Channel(ch);
    s.playlist.source = Some(src);
    s.playlist.picker = PickKind::Automation;
    s.playlist.sel = clips(s).iter().enumerate().filter(|(_, c)| c.source == src).map(|(i, _)| i).collect();
    s.raise(crate::app::Win::Playlist);
    let Some(first) = clips(s).iter().filter(|c| c.source == src).min_by_key(|c| (c.position, c.track)).cloned() else { return false };
    s.playlist_scroll.0 = first.position as f32 / ref_bar(s) as f32 * s.playlist_bar_w;
    s.playlist_scroll.1 = Rows::new(s).top(first.track);
    true
}

pub fn point_menu(s: &State, ch: u16, i: usize, x: f32, y: f32) -> Popup {
    let a = s.project.automation(ch);
    let n = a.map_or(0, |a| a.points.len());
    let mode = a.and_then(|a| a.points.get(i)).map(|p| p.mode);
    let language = crate::prefs::language::Language::current();
    let title = PItem::head(format!("{} {}/{}", language.text("Point"), i + 1, n));
    let mut items = vec![title, PItem::new("Delete", Cmd::PointDelete(ch, i))];
    items.push(PItem::head("Mode"));
    for m in AutoMode::MENU {
        items.push(PItem::new(m.name(), Cmd::PointMode(ch, i, m)).mark(Mark::Radio(mode == Some(m))));
    }
    items.push(PItem::sep());
    items.push(PItem::new("Copy value", Cmd::PointCopy(ch, i)));
    items.push(match crate::playlist_controls::original(s, ch) {
        Some(v) => PItem::new(format!("{} ({:.1}%)", language.text("Return to original value"), v * 100.0), Cmd::PointOriginal(ch, i)),
        None => PItem::new("Return to original value", Cmd::Nothing).off(),
    });
    items.push(if s.value_clip.is_some() { PItem::new(paste_label(s), Cmd::PointPaste(ch, i)) } else { PItem::new("Paste value", Cmd::Nothing).off() });
    items.push(PItem::new("Enter value...", Cmd::PointValue(ch, i)));
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// "Paste value" with the copied value as a percentage, as FL writes it ("Paste value (23%)").
pub fn paste_label(s: &State) -> String {
    match s.value_clip {
        Some(v) => format!("Paste value ({}%)", (v * 100.0).round()),
        None => "Paste value".to_string(),
    }
}

pub const TRACK_ADD_INSTRUMENT_VISIBILITY: &str = "visible_playlist-track-add-instrument";
pub const TRACK_CUSTOM_COLOR_VISIBILITY: &str = "visible_playlist-track-custom-color";

pub fn track_menu(s: &State, t: u16, x: f32, y: f32) -> Popup {
    crate::menu_layout::Menu::PlaylistTrack.popup(default_track_menu(s,t,x,y))
}

pub(crate) fn default_track_menu(s: &State, t: u16, x: f32, y: f32) -> Popup {
    use crate::track_render::Mode;
    let on = track_on(s, t);
    let mut colors: Vec<PItem> = [
        ("Default", None),
        ("Red", Some(Rgb::new(0xa0, 0x40, 0x40))),
        ("Orange", Some(Rgb::new(0xb0, 0x6c, 0x34))),
        ("Green", Some(Rgb::new(0x5a, 0x8c, 0x4a))),
        ("Teal", Some(Rgb::new(0x3c, 0x7c, 0x78))),
        ("Blue", Some(Rgb::new(0x48, 0x6c, 0xa4))),
        ("Purple", Some(Rgb::new(0x80, 0x52, 0x84))),
    ]
    .into_iter()
    .map(|(n, c)| PItem::new(n, Cmd::TrackColor(t, c)))
    .collect();
    if crate::workspace_visibility::shown(TRACK_CUSTOM_COLOR_VISIBILITY) {
        colors.push(PItem::new("Custom color...", Cmd::TrackCustomColor(t)));
    }
    let track = track_info(s, t);
    let multiple = folder_members(s, t).len() > 1;
    let frozen = track.is_some_and(|track| track.frozen.is_some());
    let mut items = vec![PItem::head("Track")];
    if crate::workspace_visibility::shown(TRACK_ADD_INSTRUMENT_VISIBILITY) {
        use crate::plugin_menu::{PlugCmd, Target};
        let unavailable = !crate::playlist_tracks::writable(s, t) || s.rec.recording();
        items.push(PItem::sub("Add instrument", crate::plugin_menu::playlist_instruments(s, t)).dim(unavailable));
        items.push(PItem::new("Add instrument (Plugin Picker)...", Cmd::Plugin(PlugCmd::Picker(Target::PlaylistInstrument(t))))
            .dim(unavailable));
    }
    items.extend([
        PItem::new("Rename...", Cmd::TrackRename(t)),
        PItem::new("Insert track above", Cmd::TrackInsert(t)),
        PItem::sub("Track mode", crate::track_links::mode_items(s, t, |m| Cmd::TrackMode(t, m))),
        PItem::sub("Mixer routing", crate::send_to_mixer::items(crate::send_to_mixer::Of::Track(t))),
    ]);
    if let Some(n) = crate::better::strip(s, t) {
        items.push(PItem::new(crate::better::LABEL, Cmd::Mixer(crate::mixer::MCmd::Better(n))));
        if n != 0 { items.push(PItem::new(crate::mix_lens::LABEL, Cmd::Mixer(crate::mixer::MCmd::Clash(n)))); }
    }
    items.extend([
        PItem::sep(),
        PItem::new("Mute", Cmd::TrackMute(t)).mark(Mark::Check(!on)),
        PItem::new(if multiple { "Solo selected tracks" } else { "Solo" }, Cmd::TrackSolo(t))
            .mark(Mark::Check(s.playlist.solo.as_ref().is_some_and(|x| x.0 == t))),
    ]);
    if crate::workspace_visibility::shown(crate::rename::AUTO_NAME_VISIBLE) {
        items.insert(1, PItem::new("Auto name from contents", Cmd::TrackAutoName(t)));
    }
    if crate::workspace_visibility::shown(crate::arranger::VISIBLE) {
        items.push(PItem::sub("ML Arranger", [
            ("Add players", 7), ("Add drummer", 1), ("Add bass player", 2),
            ("Add keys player", 4), ("Add synth player", 8), ("Add guitar player", 16),
        ].into_iter().map(|(label, mask)| PItem::new(label, Cmd::Arranger(t, mask))).collect()));
    }
    if crate::attached_mixer::active(s) {
        items.push(PItem::sub("Track type and routing", crate::playlist_links::menu(s, t)));
    }

    let mut clip_edits = vec![
        PItem::new("Create take lanes / comp", Cmd::CompTrack(t)),
        if frozen {
            PItem::new("Unfreeze track (resume editing)", Cmd::UnfreezeTrack(t))
        } else {
            PItem::new(Mode::Freeze.label(), Cmd::RenderTrack(t, Mode::Freeze))
        },
        PItem::sep(),
        PItem::new("Mute all clips", Cmd::TrackMuteClips(t, true)),
        PItem::new("Unmute all clips", Cmd::TrackMuteClips(t, false)),
    ];
    if track.is_some_and(|track| track.comp.is_some() && !track.grouped) {
        clip_edits.push(PItem::new("Unpack take lanes to tracks", Cmd::CompUnpack(t)));
        if crate::workspace_visibility::shown(crate::track_render::VISIBILITY) {
            clip_edits.push(PItem::new("Flatten comp to new track", Cmd::RenderTrack(t, Mode::BounceNew { with_fx: true })));
        }
    }
    if crate::workspace_visibility::shown(crate::track_render::VISIBILITY) {
        let replace_unavailable = track.is_some_and(|track| track.locked || frozen);
        items.push(PItem::sub("Bounce", [
            Mode::BounceNew { with_fx: false },
            Mode::BounceNew { with_fx: true },
            Mode::BounceReplace { with_fx: true },
            Mode::BounceReplace { with_fx: false },
        ].into_iter().map(|mode| PItem::new(mode.label(), Cmd::RenderTrack(t, mode))
            .dim(matches!(mode, Mode::BounceReplace { .. }) && replace_unavailable)).collect()));
    }

    let collapsed = track_info(s, group_track(s, t).unwrap_or(t)).is_some_and(|track| track.collapsed);
    let mut organize = vec![PItem::new("Create folder", Cmd::CreateFolder(t))];
    if track.is_some_and(|track| track.folder) {
        organize.push(PItem::new("Dissolve folder (keep tracks)", Cmd::DissolveFolder(t)));
    }
    organize.extend([
        PItem::new("Collapse group", Cmd::GroupCollapse(t)).mark(Mark::Check(collapsed)),
        PItem::sep(),
        PItem::new("Move up", Cmd::TrackUp(t)),
        PItem::new("Move down", Cmd::TrackDown(t)),
        PItem::new("Clone...", Cmd::CloneTrack(t)),
        PItem::new("Merge pattern clips", Cmd::MergeTrack(t)),
        PItem::sep(),
        PItem::sub("Performance settings", perf_items(s, t)),
    ]);

    if crate::workspace_visibility::shown(crate::midi_extraction::VISIBILITY) {
        if let Some(clip) = crate::midi_extraction::first_audio_clip(s, t) {
            items.push(PItem::new("Extract MIDI...", Cmd::ExtractMidi(clip)));
        }
        if let Some(mode) = crate::midi_extraction::audition_mode(s, t) {
            use crate::midi_extraction::Audition;
            items.push(PItem::sub("Stem / MIDI", vec![
                PItem::new("Stem", Cmd::StemMidiMode(t, Audition::Stem)).mark(Mark::Radio(mode == Audition::Stem)),
                PItem::new("MIDI", Cmd::StemMidiMode(t, Audition::Midi)).mark(Mark::Radio(mode == Audition::Midi)),
                PItem::new("Both", Cmd::StemMidiMode(t, Audition::Both)).mark(Mark::Radio(mode == Audition::Both)),
            ]));
        }
    }
    items.extend([
        PItem::sub("Clips and takes", clip_edits),
        PItem::sub("Export", vec![
            PItem::new("Export stems...", Cmd::ExportStems),
            PItem::new("Export minus this track...", Cmd::ExportMinusTrack(t)),
        ]),
        PItem::sub("Organize", organize),
        PItem::sub("Appearance", vec![
            PItem::sub("Color", colors),
            PItem::sub("This track height", [
                ("Use default height", None), ("Compact", Some(32)), ("Normal", Some(48)),
                ("Tall", Some(100)), ("Extra tall", Some(180)),
            ].into_iter().map(|(label, height)| PItem::new(label, Cmd::TrackHeight(t, height))).collect()),
            PItem::sub("Playlist row height (all tracks)", [
                ("Compact", 32u16), ("Normal", ROW_H as u16), ("Tall", 80), ("Extra tall", 120),
            ].into_iter().map(|(label, height)| PItem::new(label, Cmd::AllRowHeight(t, height))
                .mark(Mark::Radio(s.playlist.row_h == f32::from(height)))).collect()),
        ]),
        PItem::sep(),
        PItem::sub("Delete", vec![
            PItem::new(if multiple { "Delete selected tracks" } else { "Delete track" }, Cmd::TrackDelete(t)),
            PItem::new("Delete all Playlist tracks...", Cmd::TrackDeleteAll),
        ]),
    ]);
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// A track's Performance settings ▸ (spec: ui/performance-mode.md §4): Press, Motion, Trigger sync with Queue and
/// Tolerant, Position sync, a column each.
fn perf_items(s: &State, t: u16) -> Vec<PItem> {
    use os_model::PerfSettings as P;
    let p = track_info(s, t).map(|x| x.perf).unwrap_or_default();
    let list = |head: &'static str, which: u8, labels: &[&'static str], on: u8, col: bool| {
        let mut v = vec![PItem { col, ..PItem::head(head) }];
        v.extend(labels.iter().enumerate().map(|(k, l)| PItem::new(*l, Cmd::PerfSet(t, which, k as u8)).mark(Mark::Radio(on == k as u8))));
        v
    };
    let mut items = list("Press", 0, &P::PRESSES, p.press, false);
    items.extend(list("Motion", 1, &P::MOTIONS, p.motion, true));
    items.extend(list("Trigger sync", 2, &P::SYNCS, p.trigger_sync, true));
    items.push(PItem::new("Queue", Cmd::PerfSet(t, 4, u8::from(!p.queue))).mark(Mark::Check(p.queue)));
    items.push(PItem::new("Tolerant", Cmd::PerfSet(t, 5, u8::from(!p.tolerant))).mark(Mark::Check(p.tolerant)));
    items.extend(list("Position sync", 3, &P::SYNCS, p.position_sync, true));
    items
}

/// The actions a time marker can take, as its menu lists them (§7a), with their kinds (spec: flp/events/playlist.md
/// "Marker kinds").
pub const MARKER_ACTIONS: [(&str, u8); 9] = [
    ("None", TimeMarker::PLAIN),
    ("Start", TimeMarker::START),
    ("Loop", TimeMarker::LOOP),
    ("Marker loop", TimeMarker::MARKER_LOOP),
    ("Marker skip", TimeMarker::SKIP),
    ("Marker pause", TimeMarker::PAUSE),
    ("Time signature", TimeMarker::SIGNATURE),
    ("Start recording", TimeMarker::PUNCH_IN),
    ("Stop recording", TimeMarker::PUNCH_OUT),
];

/// The marker row's own items (§7a), acting at `tick`: away from the markers they are its whole menu.
fn lane_items(tick: u32) -> Vec<PItem> {
    vec![
        PItem::new("Add marker...", Cmd::MarkerAddAt(tick)),
        PItem::new("Add time signature...", Cmd::MarkerSigAt(tick)),
        PItem::new("Place loop", Cmd::PlaceLoopAt(tick)),
    ]
}

pub fn lane_menu(tick: u32, x: f32, y: f32) -> Popup {
    Popup { x, y, items: lane_items(tick), sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Marker `i`'s menu (§7a): the row's items at `tick`, a header "<name> at <bar>:<step>:<tick>", Delete, Rename...,
/// Move content left / right, then its action.
pub fn marker_menu(s: &State, i: usize, tick: u32, x: f32, y: f32) -> Popup {
    let Some(m) = markers(s).get(i) else { return lane_menu(tick, x, y) };
    let (b, st, t) = crate::views::toolbar::bst_ticks(crate::scoring::marker_x(s, m) * 96.0 / f64::from(ppq(s)));
    let mut items = lane_items(tick);
    items.extend([
        PItem { head: true, ..PItem::new(format!("{} at {b}:{st:02}:{t:02}", m.name), Cmd::Nothing) },
        PItem::new("Delete", Cmd::DeleteMarker(i)),
        PItem::new("Rename...", Cmd::RenameMarker(i)),
        PItem::sub("Color", [("Default",None),("Blue",Some(0x7298b1)),("Green",Some(0x7d9b72)),("Gold",Some(0xb79e62)),("Rose",Some(0xad7881)),("Violet",Some(0x9684b3))].into_iter().map(|(name,color)|PItem::new(name,Cmd::MarkerColor(i,color)).mark(Mark::Radio(m.color==color))).collect()),
        PItem::sep(),
        PItem::new("Move content left", Cmd::MoveContent(i, false)),
        PItem::new("Move content right", Cmd::MoveContent(i, true)),
        PItem::head("Action"),
    ]);
    if m.kind == TimeMarker::PLAIN && crate::workspace_visibility::shown(crate::scoring::MARKERS) {
        use crate::scoring::Command;
        if m.linear_us.is_some() { items.insert(items.len() - 1, PItem::new("Set cue time in seconds...", Cmd::Scoring(Command::EditMarkerSeconds(i)))); }
        items.insert(items.len() - 1, PItem::sub("Marker timebase", vec![
            PItem::new("Musical (bars and beats)", Cmd::Scoring(Command::MarkerBase(i, false))).mark(Mark::Radio(m.linear_us.is_none())),
            PItem::new("Linear (seconds)", Cmd::Scoring(Command::MarkerBase(i, true))).mark(Mark::Radio(m.linear_us.is_some())),
        ]));
    }
    items.extend(MARKER_ACTIONS.iter().map(|&(l, k)| PItem::new(l, Cmd::MarkerAction(i, k)).mark(Mark::Radio(m.kind == k))));
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// The short right-click menu of the toolbar's and the mixer's knobs and faders: "Reset" for a knob or fader,
/// "Create automation clip" (§8) and the initial value's items (`crate::init::items`) when the control can be automated,
/// "Enter value..." when it takes one (spec: ui/type-in-value.md §8).
pub fn knob_menu(s: &State, auto: Option<(u32, String, f64)>, typein: Option<crate::typein::Target>, x: f32, y: f32) -> Popup {
    // Reset first, as on the rack's and the mixer's knobs (spec: ui/mixer.md §6.3, ui/channel-rack.md §19).
    let reset = match typein {
        Some(crate::typein::Target::Knob(k)) => Some(crate::knobs::Control::Knob(k)),
        Some(crate::typein::Target::Fader(t)) => Some(crate::knobs::Control::Fader(t)),
        _ => None,
    };
    let mut items: Vec<PItem> = reset.map(|c| PItem::new("Reset", Cmd::Reset(c))).into_iter().collect();
    if let Some(crate::typein::Target::Knob(crate::knobs::KnobId::Send(from, to))) = typein { items.push(crate::mixer::pre_send_item(s, from, to)); }
    let events = crate::events::menu_item(auto.as_ref(), None);
    if let Some((tgt, name, value)) = auto {
        items.push(crate::peak_link::menu(s,tgt,value));
        let [init, delete] = crate::init::items(s, Some((tgt, value)));
        items.extend([
            PItem::head("Automation"),
            PItem::new("Create automation clip", Cmd::CreateAutomation(tgt, name, value)),
            init,
            delete,
            events,
        ]);
    }
    if typein.is_some() {
        items.extend(crate::remote::menu_items(typein));
    }
    if let Some(t) = typein {
        items.push(PItem::head("Value"));
        let mixer_control = match t {
            crate::typein::Target::Fader(_) => true,
            crate::typein::Target::Knob(knob) => knob.mixer_control(),
            _ => false,
        };
        if mixer_control && crate::workspace_visibility::shown(VALUE_CLIPBOARD_VISIBILITY) {
            items.push(PItem::new("Copy value", Cmd::CopyValue(t)));
            let paste = PItem::new(paste_label(s), Cmd::PasteValue(t));
            items.push(if s.value_clip.is_some() { paste } else { paste.off() });
        }
        items.push(PItem::new("Enter value...", Cmd::TypeIn(t)));
    }
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

// ---------------------------------------------------------------------------------------------------------
// Mouse

/// Drags inside the playlist.
#[derive(Debug, Clone)]
pub enum PlDrag {
    Region(regions::Gesture),
    Track { row:u16, y0:f32, started:bool },
    HeaderRange { anchor: u16, base: Vec<u16>, contents: bool },
    Comp { clip: usize, x0: f32, start: u32 },
    /// `fresh` = the clip was just placed (its undo step stays even without a move).
    Move { x0: f32, y0: f32, scroll_x: f32, track0: u16, orig: Vec<(usize, Clip)>, fresh: bool, copy_on_move: bool, alt_copy: bool },
    ResizeL { x0: f32, scroll_x: f32, orig: Vec<(usize, Clip)> },
    ResizeR { x0: f32, scroll_x: f32, orig: Vec<(usize, Clip)> },
    Slip { x0: f32, i: usize, orig: Clip },
    SweepErase{x:f32,y:f32, recorded:bool},
    Mute { on: bool },
    Paint { template: Clip, visited: [i64; 2] },
    CompoundPaint(compound::Stroke),
    Marquee { x0: f32, y0: f32, base: Vec<usize>, keep_outside: bool },
    Slice { y0: f32 },
    /// Right button held on empty grid: a horizontal drag turns into a slice (§3).
    RightPending { x0: f32, y0: f32 },
    ZoomBox { x0: f32, y0: f32 },
    Playback,
    ClipPreview(std::sync::Arc<crate::transport::ClipPreviewTicket>),
    SongPos,
    /// A slot held with the mouse in performance mode (Press Hold & stop, Hold & motion).
    Perform,
    TimeSel {
        range: crate::timeline_range::RangeDrag,
        resizing: bool,
        /// A right press in a loop becomes a menu only if released without dragging.
        context: Option<(f32, f32)>,
    },
    Marker { i: usize, dt: i64, t0: u32 },
    PointSelect { clip: usize, x0: f32, y0: f32 },
    PointPaint { clip: usize, x0: f32, y0: f32 },
    Point { ch: u16, clip: usize, i: usize, x0: f32, y0: f32, beat0: f64, v0: f64, lock: Option<bool> },
    Tension { ch: u16, i: usize, y0: f32, t0: f32 },
    /// An audio clip's fade-in (`out` false) or fade-out handle (§9a).
    Fade { clip: usize, out: bool, targets: Vec<usize> },
    FadeTension { clip: usize, out: bool, y0: f32, t0: f32, targets: Vec<usize> },
    /// An audio clip's gain handle: dB from where the drag started.
    Gain { clip: usize, y0: f32, starting_db: Vec<(usize, f32)> },
    /// A crossfade's handle (§9a): later clip `b`, earlier clip `a`, `b`'s gain at the middle when the drag started.
    Crossfade { a: usize, b: usize, y0: f32, m0: f64 },
}

/// The handles an audio clip shows while the mouse is over it (§9a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    FadeIn,
    FadeOut,
    TensionIn,
    TensionOut,
    Gain,
    /// The handle in the middle of a crossfade (on the later clip).
    Crossfade,
}

/// Tension per logical pixel of a tension-handle drag, and dB per pixel of a gain drag (§9a, OS: FL's per-pixel
/// steps at 150 %).
const TENSION_PER_PX: f32 = 0.28;
const DB_PER_PX: f32 = 0.15;
/// Logical pixels of a crossfade-handle drag per unit of the later clip's gain at the middle (§9a, OS: 1/120 per
/// pixel).
const XFADE_PX: f64 = 120.0;

/// An audio clip (not a collapsed group's strip): the clips with fades and gain.
pub fn is_audio_clip(s: &State, g: &PGeom, c: &Clip) -> bool {
    source_kind(s, c.source) == PickKind::Audio && matches!(c.source, ClipSource::Channel(_)) && !g.rows.strip(c.track)
}

pub(crate) const PATTERN_FADES: &str = "visible_playlist-pattern-fades";
pub(crate) const AUDIO_GAIN_READOUT: &str = "visible_playlist-audio-gain-readout";

#[derive(Clone, Copy)]
pub(crate) enum ClipAdjustment {
    Fade { clip: usize, out: bool },
    Gain(usize),
}

pub(crate) fn clip_has_fade_handles(s: &State, g: &PGeom, c: &Clip) -> bool {
    is_audio_clip(s, g, c)
        || (matches!(c.source, ClipSource::Pattern(_))
            && !g.rows.strip(c.track)
            && crate::workspace_visibility::shown(PATTERN_FADES))
}

/// Pixels of `ms` milliseconds of a clip's fades from tick `from` on, or before it when negative: the song's time at the
/// tempo it has there, as the engine plays them (spec: audio/audio-clips.md "Fades and clip gain"), whatever the
/// channel's pitch or stretch.
pub fn ms_px(s: &State, g: &PGeom, from: u32, ms: f32) -> f32 {
    let ticks = tempo_points(s).map_or_else(|| f64::from(ms) / fade_ms_per_tick(s), |map| map.ticks_in(from, f64::from(ms) / 1000.0));
    ticks as f32 * g.ppt
}

/// Milliseconds of a fade per tick at the song's own tempo.
pub fn fade_ms_per_tick(s: &State) -> f64 {
    secs_per_tick(s) * 1000.0
}

/// Where an audio clip's fades end on screen: (fade-in end x, fade-out start x). The fades the record holds, bits or
/// not: automatic crossfades keep them in step with the clips (`follow_crossfades`), and with the switch off every
/// stored fade plays.
pub fn fade_xs(s: &State, g: &PGeom, c: &Clip) -> (f32, f32) {
    let body = g.body(c);
    let fin = c.stored_fade_in().map_or(0.0, |f| ms_px(s, g, c.position, f.0)).min(body.w);
    let fout = c.stored_fade_out().map_or(0.0, |f| -ms_px(s, g, c.end(), -f.0)).min(body.w);
    (snap(f64::from(body.x) + f64::from(fin)), snap(f64::from(body.right()) - f64::from(fout)))
}

/// Visible fade grips stay inside the clip and separate when their endpoints meet.
/// Curves keep their exact endpoints; painting and hit testing share these grips.
pub fn fade_handles(s: &State, g: &PGeom, c: &Clip) -> (Rect, Rect) {
    let body = g.body(c);
    let (fin, fout) = fade_xs(s, g, c);
    let size = 6.0_f32.min((body.w / 2.0).max(0.0));
    let half = size / 2.0;
    let lo = body.x + half;
    let hi = (body.right() - half).max(lo);
    let mut a = (fin + half).clamp(lo, hi);
    let mut b = (fout - half).clamp(lo, hi);
    let gap = (size + 2.0).min((hi - lo).max(0.0));
    if (a - b).abs() < gap {
        let center = ((a + b) / 2.0).clamp(lo + gap / 2.0, hi - gap / 2.0);
        a = center - gap / 2.0;
        b = center + gap / 2.0;
    }
    (Rect::new(a - half, body.y, size, size), Rect::new(b - half, body.y, size, size))
}

/// Whether a clip's fade-in (`out` false) or fade-out belongs to the automatic crossfades: the switch is on and the
/// edge's bit is clear. Its length follows the overlaps, and a fade-out's tension too (spec: audio/audio-clips.md
/// "Automatic crossfades"), so it has no tension handle of its own.
pub fn managed(s: &State, c: &Clip, out: bool) -> bool {
    os_model::crossfade::on(&s.project) && !if out { c.fade_out_set() } else { c.fade_in_set() }
}

/// A crossfade as drawn (§9a): later clip `b`'s fade-in and earlier clip `a`'s fade-out across their overlap, from `x0`
/// to `x1` on `b`'s body, and the two tensions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xfade {
    pub a: usize,
    pub b: usize,
    pub x0: f32,
    pub x1: f32,
    pub t_in: f32,
    pub t_out: f32,
}

/// The crossfade audio clip `b` makes with an earlier clip, when there is one to draw: the switch is on, both edges
/// belong to it and each is the other's longest overlap (`os_model::crossfade::partner_before`), neither clip is muted.
pub fn crossfade(s: &State, g: &PGeom, b: usize) -> Option<Xfade> {
    let all = clips(s);
    let c = all.get(b).filter(|c| !c.muted && is_audio_clip(s, g, c))?;
    let a = os_model::crossfade::partner_before(&s.project, all, b).filter(|&a| !all[a].muted)?;
    let (_, t_in) = c.stored_fade_in()?;
    let t_out = all[a].fade_out_tension();
    Some(Xfade { a, b, x0: g.body(c).x, x1: fade_xs(s, g, c).0, t_in, t_out })
}

/// The crossfade handle (§9a), drawn and grabbed alike: its x at the overlap's middle, the y of the later clip's gain
/// there (the big circle) and of the earlier clip's (the small ring), on `b`'s body.
pub fn xfade_handle(g: &PGeom, b: &Clip, x: &Xfade) -> (f32, f32, f32) {
    let body = g.body(b);
    let y = |v: f64| body.bottom() - v as f32 * body.h;
    ((x.x0 + x.x1) / 2.0, y(os_model::fade_curve(0.5, f64::from(x.t_in))), y(os_model::fade_curve(0.5, f64::from(x.t_out))))
}

/// Radius of the crossfade handle's big circle, and how far from its middle a press grabs it.
pub const XFADE_R: f32 = 4.5;
const XFADE_GRAB: f32 = 6.0;

/// The middle of a fade curve drawn across `body` from `x0` to `x1` (the same height for a fade-in and a fade-out).
pub fn fade_mid(body: Rect, x0: f32, x1: f32, tension: f32, _out: bool) -> (f32, f32) {
    let v = os_model::fade_curve(0.5, f64::from(tension)) as f32;
    ((x0 + x1) / 2.0, body.bottom() - v * body.h)
}

/// The painted gain handle stays centered in the visible part of the clip.
pub fn gain_handle(g: &PGeom, clip: &Clip) -> Option<Rect> {
    let clip = g.clip_rect(clip);
    let visible = clip.intersect(&g.viewport);
    let bottom = clip.bottom() - 1.0;
    let (width, height) = if g.smooth && visible.w >= 32.0 && clip.h >= 16.0 {
        (22.0, 9.0)
    } else {
        (10.0, 5.0)
    };
    (visible.w >= 12.0 && clip.h >= 8.0 && bottom - height >= visible.y && bottom <= visible.bottom())
        .then(|| Rect::new(visible.cx() - width * 0.5, bottom - height, width, height))
}

/// Keep the drag readout under the visible part of the clip and inside the Playlist.
pub(crate) fn clip_gain_readout_bounds(s: &State, g: &PGeom, clip: &Clip) -> Option<Rect> {
    if clip.muted || !s.playlist.controls.fades || !clip_has_fade_handles(s, g, clip)
        || (source_kind(s, clip.source) == PickKind::Audio
            && !crate::workspace_visibility::shown(AUDIO_GAIN_READOUT))
    {
        return None;
    }
    let viewport = g.viewport.intersect(&g.grid).inset(2.0);
    let bounds = g.clip_rect(clip);
    let visible = bounds.intersect(&viewport);
    let (width, height) = (100.0, 18.0);
    if visible.is_empty() || viewport.w < width || viewport.h < height {
        return None;
    }
    let x = (visible.cx() - width * 0.5).clamp(viewport.x, viewport.right() - width);
    let below = bounds.bottom() + 3.0;
    let y = if below + height <= viewport.bottom() { below } else { bounds.bottom() - height - 3.0 };
    Some(Rect::new(x, y.clamp(viewport.y, viewport.bottom() - height), width, height))
}

/// A song extending past the view gets a grip along its visible lower edge.
pub fn gain_edge(g: &PGeom, clip: &Clip, handle: Rect) -> Option<Rect> {
    let full = g.clip_rect(clip);
    let visible = full.intersect(&g.viewport);
    if full.w <= visible.w + 1.0 || visible.h < 16.0 { return None; }
    let left = visible.x.max(full.x + EDGE + 2.0);
    let right = visible.right().min(full.right() - EDGE - 2.0);
    (right > left).then(|| Rect::new(left, handle.bottom() - 7.0, right - left, 7.0))
}

/// The handle of audio clip `i` under (x, y), if any (§9a).
pub fn handle_at(s: &State, g: &PGeom, i: usize, x: f32, y: f32) -> Option<Handle> {
    if !s.playlist.controls.fades { return None; }
    let c = clips(s).get(i)?;
    if !clip_has_fade_handles(s, g, c) || c.muted || !matches!(s.playlist.tool, PlTool::Draw | PlTool::Paint | PlTool::Select) {
        return None;
    }
    let gain = gain_handle(g, c);
    // The gain handle is painted over the other controls, including on short rows.
    if gain.is_some_and(|r| r.contains(x, y)) {
        return Some(Handle::Gain);
    }
    let body = g.body(c);
    let (fx_in, fx_out) = fade_xs(s, g, c);
    let near = |hx: f32, hy: f32, r: f32| (x - hx).abs() <= r && (y - hy).abs() <= r;
    // A crossfade's handle, on the later clip (§9a).
    if let Some(xf) = crossfade(s, g, i).filter(|xf| xf.x1 - xf.x0 > 10.0) {
        let (hx, hy, _) = xfade_handle(g, c, &xf);
        if near(hx, hy, XFADE_GRAB) {
            return Some(Handle::Crossfade);
        }
    }
    if let Some((_, t)) = c.stored_fade_in().filter(|_| !managed(s, c, false)) {
        let (mx, my) = fade_mid(body, body.x, fx_in, t, false);
        if fx_in - body.x > 10.0 && near(mx, my, 5.0) {
            return Some(Handle::TensionIn);
        }
    }
    if let Some((_, t)) = c.stored_fade_out().filter(|_| !managed(s, c, true)) {
        let (mx, my) = fade_mid(body, fx_out, body.right(), t, true);
        if body.right() - fx_out > 10.0 && near(mx, my, 5.0) {
            return Some(Handle::TensionOut);
        }
    }
    let (fade_in, fade_out) = fade_handles(s, g, c);
    let in_hit = fade_in.outset(2.0).contains(x, y);
    let out_hit = fade_out.outset(2.0).contains(x, y);
    if in_hit || out_hit {
        return Some(if in_hit && (!out_hit || (x - fade_in.cx()).abs() <= (x - fade_out.cx()).abs()) {
            Handle::FadeIn
        } else {
            Handle::FadeOut
        });
    }
    if gain.is_some_and(|r| near(r.cx(), r.bottom() - 2.0, 6.0)
        || (s.ml_smooth && gain_edge(g, c, r).is_some_and(|edge| edge.contains(x, y)))) {
        return Some(Handle::Gain);
    }
    None
}

/// Hint text of a clip handle.
pub fn handle_hint(c: &Clip, h: Handle) -> String {
    let language = crate::prefs::language::Language::current();
    let (label, value) = match h {
        Handle::FadeIn => ("Fade in", format!("{:.0} ms", c.stored_fade_in().map_or(0.0, |f| f.0))),
        Handle::FadeOut => ("Fade out", format!("{:.0} ms", c.stored_fade_out().map_or(0.0, |f| f.0))),
        Handle::TensionIn => ("Fade in tension", format!("{:+.2}", c.fade_in_tension())),
        Handle::TensionOut => ("Fade out tension", format!("{:+.2}", c.fade_out_tension())),
        Handle::Gain => ("Clip gain", format!("{:+.1} dB", 20.0 * c.gain().log10())),
        Handle::Crossfade => ("Crossfade tension", format!("{:+.2}", c.fade_in_tension())),
    };
    format!("{}: {value}", language.text(label))
}

/// Edge of a clip under x: -1 left, 1 right, 0 body.
pub(crate) fn edge(r: Rect, x: f32) -> i32 {
    let z = EDGE.min(r.w / 4.0);
    if x <= r.x + z {
        -1
    } else if x >= r.right() - z {
        1
    } else {
        0
    }
}

pub(crate) fn clip_menu_hit(rect: Rect, kind: PickKind, x: f32, y: f32) -> bool {
    // Overlaid and standalone automation clips draw no title-bar menu button, so the full title bar drags the clip;
    // right-click opens their menu.
    if kind == PickKind::Automation {
        return false;
    }
    // Audio and pattern clips share the menu target beside the trim and fade handles.
    rect.w > 20.0 && Rect::new(rect.x, rect.y, 24.0_f32.min(rect.w), TITLE_H.min(rect.h)).contains(x, y)
}

pub(crate) fn bindable_clip_handle(s: &State, g: &PGeom, index: usize, x: f32, y: f32) -> bool {
    handle_at(s, g, index, x, y).is_some()
        || matches!(s.playlist.tool, PlTool::Draw | PlTool::Paint | PlTool::Select)
            && clips(s).get(index).is_some_and(|clip| edge(g.clip_rect(clip), x) != 0)
}

pub(crate) const REVEAL_PATTERN_POSITION: &str = "enabled_piano-reveal-clicked-pattern-position";

/// Mouse press on the grid. `right` = the right button.
pub(crate) const CLIP_PREVIEW_VISIBILITY: &str = "visible_playlist-clip-preview";

pub(crate) fn press_clip_preview(app: &mut App, grid: Rect, right: bool) -> bool {
    let s = &app.state;
    let shortcut = right && app.lalt;
    let tool = !right && !app.ralt && s.playlist.tool == PlTool::Playback;
    if !(shortcut || tool) || app.ctrl || app.shift || !crate::workspace_visibility::shown(CLIP_PREVIEW_VISIBILITY) {
        return false;
    }
    let (x, y) = app.mouse;
    let g = PGeom::new(s, grid);
    if !grid.contains(x, y) || y >= g.y_of(TRACKS) {
        return false;
    }
    let Some(i) = clip_at(s, &g, x, y) else { return false };
    let mut clip = clips(s)[i].clone();
    let kind = source_kind(s, clip.source);
    if kind == PickKind::Automation || clip.length == 0 {
        return true;
    }
    let tick = (g.tick_at(x).max(0.0) as u32).clamp(clip.position, clip.end().saturating_sub(1).max(clip.position));
    clip.muted = false;
    let mut project = crate::rack::play_project(s);
    project.playlist_loop = None;
    let Some(arrangement) = project.arrangement_mut() else { return true };
    if let Some(track) = arrangement.tracks.get_mut(usize::from(clip.track)) {
        track.enabled = true;
    }
    arrangement.clips = vec![clip];
    let ticket = app.transport.hold_playlist_preview(project, tick, kind == PickKind::Pattern);
    app.drag = Some(Drag::Pl(PlDrag::ClipPreview(ticket)));
    app.invalidate();
    true
}

pub fn press_grid(app: &mut App, grid: Rect, right: bool) {
    if press_clip_preview(app, grid, right) { return; }
    if app.state.playlist_motion.borrow().active() {
        app.state.playlist_motion.borrow_mut().clear();
        app.damage_win(crate::app::Win::Playlist);
    }
    let (x, y) = app.mouse;
    app.state.playlist.rename_focus = RenameFocus::Clips;
    app.state.playlist.picker_ui.focused = false;
    let placement_edge = if right { None } else { app.playlist_placement_edge(x) };
    let s = &mut app.state;
    s.playlist.popup = None;
    let g = PGeom::new(s, grid);
    if (g.rows.count < TRACKS || crate::attached_mixer::mirror_structure(s)) && y >= g.y_of(TRACKS) {
        // Under the last track.
        if right { crate::context::arrangement(app, None); return; }
        // What is drawn there brings the next track with it: a new song has none, and the pencil and the brush did
        // nothing anywhere in it.
        if !matches!(s.playlist.tool, PlTool::Draw | PlTool::Paint) || app.ctrl || app.shift || app.ralt || app.rshift { return; }
        if crate::attached_mixer::mirror_structure(s) {
            // One step with the track that it brings.
            let before = s.history.begin_sequence();
            if let Some(row) = crate::attached_mixer::row_below(s) { press_track(app, grid, right, row, placement_edge); }
            return crate::history::end_sequence(&mut app.state, before, "Arranger fill paint clip");
        }
    }
    let track = g.track_at(y);
    press_track(app, grid, right, track, placement_edge);
}

/// `press_grid` on `track`.
fn press_track(app: &mut App, grid: Rect, right: bool, track: u16, placement_edge: Option<PlacementEdge>) {
    let (x, y) = app.mouse;
    let s = &mut app.state;
    let g = PGeom::new(s, grid);
    crate::attached_mixer::select_lane(s,track);
    if crate::attached_mixer::active(s) { s.playlist.track = track; }
    let tick = g.tick_at(x).max(0.0);
    let hit = clip_at(s, &g, x, y);
    let tool = s.playlist.tool;
    if !right && app.ralt && !app.shift && crate::workspace_visibility::shown("visible_playlist-alt-click-mute") {
        if let Some(i) = hit {
            snapshot_as(s, "Mute Playlist clip");
            let on = !clips(s)[i].muted;
            mute_at(app, grid, on);
        }
        return;
    }
    #[cfg(any(windows, target_os="macos"))]
    if !right && app.ctrl && app.alt && !app.shift && crate::workspace_visibility::shown("visible_pattern-midi-file")
        && let Some(ClipSource::Pattern(number)) = hit.map(|i| clips(s)[i].source) {
        app.drag = Some(Drag::PatternMidi { number, origin: (x,y) });
        app.invalidate();
        return;
    }
    if !right && (app.ctrl || (tool == PlTool::Select && app.shift && hit.is_none())) {
        let base = s.playlist.sel.clone();
        let hits = hit.map_or_else(Vec::new, |i| with_groups(s, vec![i]));
        let keep_outside = app.shift || (app.ctrl && hit.is_some() && active_consolidation_range(s).is_some());
        s.playlist.sel = if !keep_outside { hits.clone() } else {
            crate::playlist_tools::selection_hits(&base, &hits,true)
        };
        s.playlist.selected_points = None;
        s.playlist.last_clip = None;
        app.drag = Some(Drag::Pl(PlDrag::Marquee { x0:x, y0:y+s.playlist_scroll.1, base, keep_outside }));
        app.invalidate();
        return;
    }

    if right && hit.is_none() && matches!(tool,PlTool::Draw|PlTool::Paint) {
        s.playlist.sel.clear();s.playlist.header_selection.clear();s.playlist.header_anchor=None;
        // In the Studio skin the right button only opens a menu there.
        if !s.studio && !range_contains_x(s, grid, x) {
            s.project.playlist_loop = None;
        }
        s.playlist.overlay=None;s.playlist.last_header=None;
        s.playlist.last_clip=None;
    }
    let alt = app.alt;

    if let Some(i) = hit.filter(|&i| compound::is_collapsed(s, &clips(s)[i])) {
        if right && matches!(tool, PlTool::Draw | PlTool::Paint | PlTool::Select) {
            s.playlist.popup = compound::block_menu(s, i, x, y);
            app.invalidate();
            return;
        }
        if !right && matches!(tool, PlTool::Draw | PlTool::Paint) {
            let now = std::time::Instant::now();
            let double = !app.shift && s.playlist.last_clip.is_some_and(|(index, when)| index == i && now.duration_since(when).as_millis() < 450);
            s.playlist.last_clip = (!double).then_some((i, now));
            if double {
                let message = compound::run(app, compound::Command::Edit(i));
                app.state.message = message;
                return;
            }
            let mut selected = with_groups(s, if s.playlist.sel.contains(&i) { s.playlist.sel.clone() } else { vec![i] });
            selected.retain(|&index| index != i);
            selected.insert(0, i);
            if indices_position_locked(s, &selected) {
                s.message = Some(CLIP_LOCK_MESSAGE.into());
                app.invalidate();
                return;
            }
            let orig = selected.iter().filter_map(|&index| clips(s).get(index).cloned().map(|clip| (index, clip))).collect::<Vec<_>>();
            if orig.iter().any(|(_, clip)| track_info(s, clip.track).is_some_and(|track| track.locked || track.frozen.is_some())) {
                s.message = Some("Unlock or unfreeze the compound clip before moving it.".into());
                return;
            }
            snapshot_placement(s, "Move compound clip", orig.iter().map(|(_, clip)| clip.source));
            close_compound_brush(s);
            s.playlist.sel = selected;
            let alt_copy = app.alt && !app.ctrl && !app.shift;
            let copy_on_move = app.shift || alt_copy;
            app.drag = Some(Drag::Pl(PlDrag::Move { x0: x, y0: y, scroll_x: g.scroll_x, track0: track, orig, fresh: false, copy_on_move, alt_copy }));
            app.invalidate();
            return;
        }
        if matches!(tool, PlTool::Slip | PlTool::Slice) {
            s.message = Some("Open the compound clip's contents to slice or slip its members.".into());
            return;
        }
    }

    if tool == PlTool::Comp {
        // Comp gestures own the entire take body, including its title and trim handles.
        // Never fall through to clip movement, deletion or source editing.
        if let Some(i)=hit.filter(|&i|crate::comping::parent(s,clips(s)[i].track).is_some()) {
            if right {s.playlist.popup=Some(clip_menu(s,i,x,y));}
            else {
                let start=snap_round(s,&g,tick,alt).clamp(clips(s)[i].position,clips(s)[i].end());
                app.drag=Some(Drag::Pl(PlDrag::Comp{clip:i,x0:x,start}));
            }
        }
        app.invalidate();return;
    }

    s.playlist.selected_points = None;
    let edit_menus = right && crate::workspace_visibility::shown(gain_menu::VISIBILITY);
    if right && let Some(ci) = hit {
        if matches!(tool, PlTool::Draw | PlTool::Paint | PlTool::Select)
            && let ClipSource::Channel(ch) = clips(s)[ci].source
            && let Some(i) = point_near(s, &g, ci, x, y)
        {
            // Shift swaps the point menu and quick-delete gestures.
            if edit_menus != app.shift {
                s.playlist.popup = Some(point_menu(s, ch, i, x, y));
            } else {
                snapshot_as(s, "Delete automation point");
                delete_point(s, ch, i);
            }
            app.invalidate();
            return;
        }
        if edit_menus && matches!(handle_at(s, &g, ci, x, y), Some(Handle::Gain)) {
            s.playlist.popup = Some(gain_menu::popup(s, ci, x, y));
            app.invalidate();
            return;
        }
    }
    if let Some(ci) = hit {
        let clip = clips(s)[ci].clone();
        if let ClipSource::Channel(ch) = clip.source
            && g.automation_overlay_row(&clip).is_some()
            && y >= g.body(&clip).y
            && g.body(&clip).outset(4.0).contains(x, y)
        {
            if !right && tool == PlTool::Select {
                app.drag = Some(Drag::Pl(PlDrag::PointSelect { clip: ci, x0: x, y0: y }));
                select_points(s, &g, ci, (x, y), (x, y));
                app.invalidate();
                return;
            }
            if !right
                && !app.ctrl
                && tool == PlTool::Paint
                && edge(g.clip_rect(&clip), x) == 0
                && point_near(s, &g, ci, x, y).is_none()
            {
                snapshot_as(s, "Paint automation points");
                add_point(s, ch, beat_at(s, &g, &clip, x), value_at_y(g.body(&clip), y));
                app.drag = Some(Drag::Pl(PlDrag::PointPaint { clip: ci, x0: x, y0: y }));
                app.invalidate();
                return;
            }
        }
    }

    if right && tool == PlTool::Paint && !s.studio
        && !hit.is_some_and(|i| {
            let c = &clips(s)[i];
            source_kind(s, c.source) == PickKind::Automation && g.body(c).contains(x, y)
        })
    {
        begin_erase_sweep(app, hit);
        return;
    }



    // Performance mode: a click on a clip in the zone launches it, a right click stops its track (spec:
    // ui/performance-mode.md §3).
    if let Some((ci, (t, _))) = hit.and_then(|ci| crate::perform::slot_of(s, ci).map(|slot| (ci, slot))) {
        let now = app.transport.playing().then(|| app.transport.tick().max(0.0) as u32);
        let s = &mut app.state;
        if right {
            crate::perform::stop(s, t, now, alt);
            s.message = Some(format!("{}: stopping", track_name(s, t)));
        } else if app.ctrl {
            // Ctrl+click: the clip's clip group, track group or column as a scene (§3a).
            let plus = s.playlist.perf_plus_scene;
            s.message = crate::perform::trigger_clip_scene(s, ci, now, alt, plus);
        } else {
            s.message = crate::perform::trigger(s, ci, now, alt, app.shift);
            if s.playlist.perform.held.is_some() {
                app.drag = Some(Drag::Pl(PlDrag::Perform));
            }
        }
        return app.invalidate();
    }

    // Audio clip handles: Alt+click resets one, a right click opens its menu (spec: ui/playlist-fades-gain.md §1, §2).
    if let Some((ci, h)) = hit.and_then(|ci| handle_at(s, &g, ci, x, y).map(|h| (ci, h))) {
        if right {
            s.playlist.popup = Some(crate::clip_handles::menu(s, ci, h, x, y));
            return;
        }
    }
    // The Studio skin's right button opens a menu where the others' deletes.
    if right && crate::context::arrangement(app, hit) { return; }
    let s = &mut app.state;
    // Audio clip handles: fades, fade tensions, gain (§9a).
    if let (Some(ci), false) = (hit, right) {
        if let Some(h) = handle_at(s, &g, ci, x, y) {
            snapshot(s);
            let c = clips(s)[ci].clone();
            let targets = if s.playlist.sel.contains(&ci) {
                s.playlist.sel.iter().copied()
                    .filter(|&i| clips(s).get(i).is_some_and(|clip| clip_has_fade_handles(s, &g, clip)))
                    .collect()
            } else { vec![ci] };
            if alt {
                if h==Handle::Crossfade {
                    let a=crossfade(s,&g,ci).map_or(ci,|xf|xf.a);
                    arr_mut(s).clips[ci].set_fade_in_tension(0.);
                    arr_mut(s).clips[a].set_fade_out_tension(0.);
                }else{
                    for i in targets {
                        let c=&mut arr_mut(s).clips[i];
                        match h {
                            Handle::FadeIn=>{c.set_fade_in(None);c.set_fade_in_tension(0.);},
                            Handle::FadeOut=>{c.set_fade_out(None);c.set_fade_out_tension(0.);},
                            Handle::TensionIn=>c.set_fade_in_tension(0.),
                            Handle::TensionOut=>c.set_fade_out_tension(0.),
                            Handle::Gain=>c.set_gain(1.),
                            Handle::Crossfade=>{},
                        }
                    }
                }
                s.piano.dirty=true;
                app.hint=Cow::Owned(handle_hint(&clips(s)[ci],h));
                app.invalidate();return;
            }
            app.drag = Some(Drag::Pl(match h {
                Handle::FadeIn => PlDrag::Fade { clip: ci, out: false, targets },
                Handle::FadeOut => PlDrag::Fade { clip: ci, out: true, targets },
                Handle::TensionIn => PlDrag::FadeTension { clip: ci, out: false, y0: y, t0: c.fade_in_tension(), targets },
                Handle::TensionOut => PlDrag::FadeTension { clip: ci, out: true, y0: y, t0: c.fade_out_tension(), targets },
                Handle::Gain => PlDrag::Gain {
                    clip: ci, y0: y,
                    starting_db: targets.into_iter().map(|i| (i, 20.0 * clips(s)[i].gain().log10())).collect(),
                },
                Handle::Crossfade => {
                    let a = crossfade(s, &g, ci).map_or(ci, |xf| xf.a);
                    PlDrag::Crossfade { a, b: ci, y0: y, m0: os_model::fade_curve(0.5, f64::from(c.fade_in_tension())) }
                }
            }));
            app.hint = Cow::Owned(handle_hint(&c, h));
            app.invalidate();
            return;
        }
    }

    if tool == PlTool::Select && !right && !((s.studio || app.shift || app.alt) && hit.is_some()) {
        s.playlist.sel = hit.map_or_else(Vec::new, |i| with_groups(s, vec![i]));
        if let Some(i) = hit {
            let clip = clips(s)[i].clone();
            s.playlist.source = Some(clip.source);
            s.playlist.picker = source_kind(s, clip.source);
            if let ClipSource::Pattern(n) = clip.source {
                s.pattern = n;
            }
            set_brush(s, clip);
        }
        app.drag = Some(Drag::Pl(PlDrag::Marquee { x0:x, y0:y+s.playlist_scroll.1, base:Vec::new(), keep_outside:false }));
        app.invalidate();
        return;
    }

    // Automation points: drag, add, menu (Draw / Paint / Select tools) (§8).
    if let Some(ci) = hit {
        let c = clips(s)[ci].clone();
        let rect = g.clip_rect(&c);
        let resizing = !placement_locked(s, &c) && matches!(tool, PlTool::Draw | PlTool::Paint | PlTool::Select) && edge(rect, x) != 0;
        let menu = !right && !resizing && clip_menu_hit(rect, source_kind(s, c.source), x, y);
        if resizing || app.shift || menu { s.playlist.last_clip = None; }
        // Double-clicking an audio clip opens its channel's sampler and selects that channel in the rack (§9); a
        // pattern clip makes its pattern the current one and opens the piano roll (§2b, as FL does). Which modifier
        // opens what on an audio clip is General ▸ Input ▸ Manage shortcuts' (`crate::shortcuts::clip_double_click`):
        // the clip's own settings are in the Studio skin's inspector, without which it is the channel; with neither
        // row's modifier (a row set to "(disabled)"), the second click is a plain one.
        if !right && !resizing && !menu && !app.shift && matches!(tool, PlTool::Draw | PlTool::Paint | PlTool::Select) {
            let audio = audio_clip_row(s, &c);
            // An automation clip's channel opens its own window too.
            let auto = match c.source {
                ClipSource::Channel(ch) => s
                    .project
                    .channels
                    .iter()
                    .position(|k| k.index == ch && k.kind == ChannelKind::Automation),
                ClipSource::Pattern(_) => None,
            };
            if audio.is_some() || auto.is_some() || matches!(c.source, ClipSource::Pattern(_)) {
                let now = crate::anim::now();
                let double = s.playlist.last_clip.is_some_and(|(i, t)| i == ci && now.duration_since(t).as_millis() < 450);
                s.playlist.last_clip = (!double).then_some((ci, now));
                let opens = audio.map(|_| crate::shortcuts::clip_double_click(alt));
                if double && opens != Some(None) {
                    // The clips sharing its source flash (spec: ui/animations.md §4.7).
                    s.motion.get_mut().flash(source_key(c.source));
                    if audio.is_some() {
                        if opens == Some(Some(crate::shortcuts::ClipOpen::Properties)) && crate::dock::active(s) {
                            crate::prefs::set_check(&crate::inspector::OPEN, true);
                            crate::prefs::set_check(&crate::clip_props::OPEN, true);
                            s.playlist.sel = vec![ci];
                        } else if crate::prefs::choice(&crate::shortcuts::CLIP_CHANNEL) != "(disabled)" {
                            run(app, Cmd::ClipChannel(ci));
                        }
                    } else if let Some(row) = auto {
                        // Not a hosted plugin: its window is the channel window, opened now.
                        s.rack.select_only(row);
                        app.focus_channel(row);
                        app.open_channel_window(row);
                    } else {
                        let source_tick = window(s, &c).0 + clip_to_src(s, &c, f64::from(tick) - f64::from(c.position));
                        run(app, Cmd::ClipEditSource(ci));
                        if crate::workspace_visibility::shown(REVEAL_PATTERN_POSITION) {
                            // Put the clicked notes in view with up to one beat of context.
                            let ppq = f32::from(app.state.project.ppq.max(4));
                            let context = app.piano_grid.map_or(ppq, |grid| {
                                ppq.min(grid.w * 0.25 * ppq / app.state.piano.px_per_beat.max(1.))
                            });
                            app.state.piano.scroll_x = (source_tick as f32 - context).max(0.);
                        }
                    }
                    app.invalidate();
                    return;
                }
            }
        }
        let auto_clip = matches!(c.source, ClipSource::Channel(ch) if s.project.automation(ch).is_some());
        if auto_clip && matches!(tool, PlTool::Draw | PlTool::Paint | PlTool::Select) && !app.ctrl && g.body(&c).contains(x, y) {
            let ClipSource::Channel(ch) = c.source else { return };
            if let Some(i) = point_near(s, &g, ci, x, y) {
                snapshot(s);
                let p = s.project.automation(ch).map(|a| a.points[i]).unwrap_or(AutoPoint::new(0.0, 0.0));
                app.drag = Some(Drag::Pl(PlDrag::Point { ch, clip: ci, i, x0: x, y0: y, beat0: p.beat, v0: p.value, lock: None }));
                app.hint = Cow::Owned(value_text(s, ch, p.value));
                return;
            }
            if !right {
                if let Some(i) = handle_near(s, &g, ci, x, y) {
                    snapshot(s);
                    let t0 = s.project.automation(ch).map_or(0.0, |a| a.points[i].tension);
                    app.drag = Some(Drag::Pl(PlDrag::Tension { ch, i, y0: y, t0 }));
                    return;
                }
            }
            if edge(g.clip_rect(&c), x) == 0 && (g.automation_overlay_row(&c).is_some() || curve_dist(s, &g, ci, x, y).is_some_and(|d| d <= 6.0)) {
                // Left-click on the curve adds a point (owner); FL's right-click adds one too.
                snapshot(s);
                let beat = beat_at(s, &g, &c, x);
                let v = value_at_y(g.body(&c), y);
                if let Some(i) = add_point(s, ch, beat, v) {
                    if right { s.playlist.popup = Some(point_menu(s, ch, i, x, y)); }
                    else { app.drag = Some(Drag::Pl(PlDrag::Point { ch, clip: ci, i, x0: x, y0: y, beat0: beat, v0: v, lock: None })); }
                    app.hint = Cow::Owned(value_text(s, ch, v));
                }
                app.invalidate();
                return;
            }
        }
        if menu {
            s.playlist.popup = Some(clip_menu(s, ci, rect.x, rect.y + TITLE_H));
            return;
        }
    }

    if right {
        match tool {
            PlTool::Draw => {
                begin_erase_sweep(app, hit);
                return;
            }
            PlTool::Select => {}
            PlTool::Zoom => {
                zoom_toggle(app);
                return;
            }
            // The Slice tool's right button on empty grid still draws a slice line.
            PlTool::Slice if hit.is_none() => {
                app.drag = Some(Drag::Pl(PlDrag::RightPending { x0: x, y0: y }));
                return;
            }
            PlTool::Slice if crate::workspace_visibility::shown(SLICE_REMOVE_SHORTER) => {
                if let Some(i) = hit.filter(|&i| {
                    g.displayed_track(&clips(s)[i]).is_some_and(|row| {
                        !track_info(s, row).is_some_and(|track| track.locked || track.frozen.is_some())
                    })
                }) {
                    let cut = snap_round(s, &g, tick, alt);
                    slice_remove_shorter(s, i, cut);
                    app.invalidate();
                }
                return;
            }
            // Any other tool: the right button is the Delete tool while held (also starting on empty grid).
            _ => {
                begin_erase_sweep(app, hit);
                return;
            }
        }
    }

    match tool {
        PlTool::Comp => {},
        PlTool::Delete => begin_erase_sweep(app, hit),
        PlTool::Mute => {
            let Some(i) = hit else { return };
            snapshot(s);
            let on = !clips(s)[i].muted;
            app.drag = Some(Drag::Pl(PlDrag::Mute { on }));
            mute_at(app, grid, on);
        }
        PlTool::Slip => {
            let Some(i) = hit.filter(|&i| !placement_locked(s, &clips(s)[i])) else { return };
            snapshot(s);
            let orig = clips(s)[i].clone();
            app.drag = Some(Drag::Pl(PlDrag::Slip { x0: x, i, orig }));
        }
        PlTool::Slice => {
            app.drag = Some(Drag::Pl(PlDrag::Slice { y0: y }));
            let t = snap_round(s, &g, tick, alt);
            s.playlist.overlay = Some(Overlay::Slice { tick: t, t0: track, t1: track });
        }
        PlTool::Zoom => app.drag = Some(Drag::Pl(PlDrag::ZoomBox { x0: x, y0: y })),
        PlTool::Playback => {
            let t = snap_down(s, &g, tick, true);
            s.playlist.pos = t;
            app.drag = Some(Drag::Pl(PlDrag::Playback));
            app.play_song_from(t);
        }
        PlTool::Select if hit.is_none() => {
            s.playlist.sel.clear();
            app.drag = Some(Drag::Pl(PlDrag::Marquee { x0: x, y0: y+s.playlist_scroll.1, base: Vec::new(), keep_outside:false }));
        }
        PlTool::Draw | PlTool::Paint | PlTool::Select => match hit {
            // Right-Shift+drag on empty grid with Draw / Paint: a quick slice line, as the Slice tool (§3).
            None if app.rshift => {
                app.drag = Some(Drag::Pl(PlDrag::Slice { y0: y }));
                let t = snap_round(s, &g, tick, alt);
                s.playlist.overlay = Some(Overlay::Slice { tick: t, t0: track, t1: track });
            }
            // An instrument track takes no audio clips (§6c).
            None if !crate::track_links::fits(s, source_for(s, track), track) => {
                s.message = Some(crate::track_links::NOT_FOR_AUDIO.into());
            }
            None => {
                if matches!(tool, PlTool::Draw | PlTool::Paint) && let Some(id) = compound::brush(s) {
                    let start = snap_place(s, &g, tick, alt);
                    return compound::press(app, id, track, start);
                }
                // FL's name for placing the current source's clip (spec: ui/settings-choices.md "Undo history").
                if track_info(s, track).is_some_and(|t| t.frozen.is_some()) && source_kind(s, source(s)) != PickKind::Automation {
                    s.message = Some(FROZEN_EDIT_MESSAGE.into());
                    return;
                }
                if let Err(message) = crate::clip_effects::check_placements(s, [source(s)]) {
                    s.message = Some(message.into());
                    return;
                }
                snapshot_placement(s, "Arranger fill paint clip", [source(s)]);
                s.playlist.sel.clear();
                let start = snap_place(s, &g, tick, alt);
                let i = place_clip(s, track, start);
                s.playlist.remember_edge_placement(placement_edge, i);
                let c = clips(s)[i].clone();
                if tool == PlTool::Paint {
                    s.playlist.sel.push(i);
                    app.drag = Some(Drag::Pl(PlDrag::Paint { template: c, visited: [0; 2] }));
                } else {
                    app.placed_cursor_at=Some((x,y));
                    app.drag = Some(Drag::Pl(PlDrag::Move { x0: x, y0: y, scroll_x: g.scroll_x, track0: g.track_at(y), orig: vec![(i, c)], fresh: true, copy_on_move: false, alt_copy: false }));
                }
            }
            Some(i) => {
                close_compound_brush(s);
                let c = clips(s)[i].clone();
                let r = g.clip_rect(&c);
                let e = edge(r, x);
                // A grouped clip moves with its family. Capture the sources that can fork on release.
                let grouped = c.group() != 0;
                let was_selected = s.playlist.sel.contains(&i);
                let mut group = with_groups(s, if was_selected { s.playlist.sel.clone() } else { vec![i] });
                if indices_position_locked(s, &group) {
                    if !was_selected { s.playlist.sel = group; }
                    s.message = Some(CLIP_LOCK_MESSAGE.into());
                    app.invalidate();
                    return;
                }
                if e == 0 && crate::attached_mixer::active(s) {
                    let sources: Vec<_> = group.iter().map(|&j| clips(s)[j].source).collect();
                    snapshot_placement(s, "Playlist edit", sources);
                } else {
                    snapshot(s);
                }
                // Clicking a clip makes its source current (§3).
                crate::rack::focus_source(s,c.source);
                s.playlist.source = Some(c.source);
                if let ClipSource::Pattern(n) = c.source {
                    s.pattern = n;
                }
                s.playlist.picker = source_kind(s, c.source);
                set_brush(s, c.clone());
                if !was_selected {
                    s.playlist.sel = group.clone();
                }
                // The clicked clip first.
                group.retain(|&j| j != i);
                group.insert(0, i);
                let orig: Vec<(usize, Clip)> = group.iter().filter_map(|&j| clips(s).get(j).map(|c| (j, c.clone()))).collect();
                s.playlist.stretch_base = if s.playlist.stretch && e != 0 {
                    orig.iter()
                        .filter_map(|(_, c)| match c.source {
                            ClipSource::Channel(ch) if source_kind(s, c.source) == PickKind::Audio => {
                                // The whole sample's length in beats as the clip shows it (unknown until its waveform is
                                // in): its stretched length, and the channel's pitch where that applies (OS: the clip then
                                // stays under the mouse).
                                let x = channel_of(s, ch)?;
                                if clip_tempo(s, c.source).is_some() {
                                    return Some((ch, x.sound.stretch_multiplier()));
                                }
                                let secs = sample_secs(s, x);
                                let k = to_src(s, c.source, 1.0);
                                (secs > 0.0 && k > 0.0).then(|| (ch, secs * 1000.0 / k / f64::from(ppq(s))))
                            }
                            _ => None,
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let alt_copy = app.alt && !app.ctrl && !app.shift;
                let copy_on_move = app.shift || alt_copy;
                app.drag = Some(Drag::Pl(match e {
                    -1 => PlDrag::ResizeL { x0: x, scroll_x: g.scroll_x, orig },
                    1 => PlDrag::ResizeR { x0: x, scroll_x: g.scroll_x, orig },
                    _ => PlDrag::Move { x0: x, y0: y, scroll_x: g.scroll_x, track0: g.track_at(y), orig, fresh: false, copy_on_move, alt_copy },
                }));
                // Held without a move, the clips are cloned (Click-and-hold & special gesture functions).
                if e == 0 && !copy_on_move {
                    app.hold_start(crate::hold::Kind::Clips);
                }
            }
        },
    }
    app.invalidate();
}

/// Round a tick to the nearest snap line (Slice tool).
pub(crate) fn snap_round(s: &State, g: &PGeom, tick: f32, alt: bool) -> u32 {
    if alt {
        return tick.max(0.0).round() as u32;
    }
    g.snap_tick(grid_snap(s), f64::from(tick.max(0.0)), false)
}

fn begin_erase_sweep(app: &mut App, hit: Option<usize>) {
    let erasable = hit.filter(|&i| !placement_locked(&app.state, &clips(&app.state)[i]));
    if hit.is_some() && erasable.is_none() {
        app.state.message = Some(CLIP_LOCK_MESSAGE.into());
    }
    if let Some(i) = erasable {
        snapshot_as(&mut app.state, "Playlist erase clips");
        delete(&mut app.state, vec![i]);
    }
    let (x, y) = app.mouse;
    app.drag = Some(Drag::Pl(PlDrag::SweepErase { x, y, recorded: erasable.is_some() }));
    app.resize_cursor = false;
    app.invalidate();
}

fn mute_at(app: &mut App, grid: Rect, on: bool) {
    let (x, y) = app.mouse;
    let g = PGeom::new(&app.state, grid);
    if let Some(i) = clip_at(&app.state, &g, x, y) {
        let s = &mut app.state;
        for i in compound::linked_selection(s, vec![i]) {
            let Some(c) = arr_mut(s).clips.get_mut(i) else { continue };
            if c.muted != on {
                c.muted = on;
                s.piano.dirty = true;
            }
        }
        app.invalidate();
    }
}

pub(crate) fn paint_to(app: &mut App, g: &PGeom, template: &Clip, visited: [i64; 2], x_span: [f32; 2]) {
    let start = i64::from(template.position);
    let step = i64::from(template.length.max(1));
    let cell = |x| (i64::from(g.tick_at(x).max(0.0) as u32) - start).div_euclid(step);
    let first = cell(x_span[0]).min(0).max(-(start / step));
    let last = cell(x_span[1]).max(0).min((i64::from(u32::MAX) - start - step).div_euclid(step));
    if first > last {
        return;
    }

    let pattern = matches!(template.source, ClipSource::Pattern(_));
    if pattern && first >= visited[0] && last <= visited[1] {
        return;
    }
    let edge = app.playlist_placement_edge(app.mouse.0).or_else(|| app.playlist_placement_edge(x_span[1]));
    if pattern && let Some(Drag::Pl(PlDrag::Paint { visited: span, .. })) = app.drag.as_mut() {
        *span = [first.min(visited[0]), last.max(visited[1])];
    }
    let s = &mut app.state;
    if frozen_clip(s, template) {
        s.message = Some(FROZEN_EDIT_MESSAGE.into());
        return;
    }
    let initial_count = clips(s).len();
    let repaint_playlist = s.playlist_motion.borrow().active();
    let repaint_workspace = crate::attached_mixer::active(s) || !pattern;

    // Each existing clip blocks a run of brush cells. Scan the lane once, then
    // stamp the gaps in order, even when the pointer jumps over many cells.
    let mut occupied: Vec<_> = clips(s).iter().filter(|clip| clip.track == template.track).filter_map(|clip| {
        let left = i64::from(clip.position) - start;
        let right = left + i64::from(clip.length);
        let lo = left.div_euclid(step).max(first);
        let hi = (right - 1).div_euclid(step).min(last);
        (lo <= hi && (!pattern || lo < visited[0] || hi > visited[1])).then_some((lo, hi))
    }).collect();
    if pattern {
        occupied.push((visited[0].max(first), visited[1].min(last)));
    }
    occupied.sort_unstable();
    let mut next = first;
    let mut feedback_changed = false;
    'cells: for (blocked_start, blocked_end) in occupied.into_iter().chain([(last + 1, last)]) {
        for cell in next..blocked_start {
            if !pattern && let Err(message) = crate::clip_effects::check_placements(s, [template.source]) {
                feedback_changed = s.message.as_deref() != Some(message);
                s.message = Some(message.into());
                break 'cells;
            }
            let position = (start + cell * step) as u32;
            let clip = copy_placement(template, template.track, position);
            let index = if pattern {
                let index = clips(s).len();
                if index == initial_count {
                    reveal_track(s, clip.track);
                    crate::attached_mixer::pin_lane(s, clip.track);
                }
                // Pattern placements need no per-clip sample routing.
                arr_mut(s).clips.push(clip);
                index
            } else {
                push_placement(s, clip, true)
            };
            s.playlist.sel.push(index);
        }
        next = next.max(blocked_end + 1);
        if next > last {
            break;
        }
    }

    if pattern && clips(s).len() > initial_count {
        crate::attached_mixer::clear(s);
        s.piano.dirty = true;
        s.playlist.placed = true;
    }
    if clips(s).len() > initial_count {
        s.playlist.remember_edge_placement(edge, initial_count);
    }
    let placed = &clips(s)[initial_count..];
    if feedback_changed || (!placed.is_empty() && repaint_workspace) {
        app.invalidate();
    } else if !placed.is_empty() {
        if repaint_playlist {
            app.damage_win(crate::app::Win::Playlist);
            return;
        }
        let bounds = placed.iter()
            .map(|clip| g.clip_rect(clip).outset(6.0).intersect(&g.grid))
            .filter(|bounds| !bounds.is_empty())
            .reduce(|a, b| a.union(&b));
        if let Some(bounds) = bounds {
            app.damage_rect(bounds);
        }
        app.damage_rect(crate::views::playlist::overview_rect(&app.state, g.grid).outset(1.0));
    }
}

fn drag_marquee(app: &mut App, g: &PGeom, (x0, y0): (f32, f32), base: &[usize], keep_outside: bool) {
    let s = &mut app.state;
    let grid = g.grid;
    let (x, y) = app.mouse;
    let y0 = y0 - s.playlist_scroll.1;
    let before = match s.playlist.overlay {
        Some(Overlay::Marquee(rect)) => Some(rect),
        _ => None,
    };
    if before.is_none() && (x - x0).hypot(y - y0) < 3.0 {
        return;
    }
    let rect = Rect::span(x0.min(x), x0.max(x) + 1.0, y0.min(y), y0.max(y) + 1.0);
    let hits = clips(s).iter().enumerate().filter_map(|(i, clip)| {
        (!compound::is_collapsed(s, clip) && !g.clip_rect(clip).intersect(&rect).is_empty()).then_some(i)
    }).chain(compound::blocks(s, g).into_iter().filter(|block| !block.rect.intersect(&rect).is_empty()).map(|block| block.primary)).collect();
    let hits = with_groups(s, hits);
    let selected = if base.is_empty() {
        hits
    } else {
        crate::playlist_tools::selection_hits(base, &hits, keep_outside)
    };
    let mut rows = BTreeMap::<u16, Rect>::new();
    if s.playlist.sel != selected {
        let all = clips(s);
        let mut membership = vec![0_u8; all.len()];
        for &index in &s.playlist.sel {
            if let Some(bits) = membership.get_mut(index) {
                *bits = 1;
            }
        }
        for &index in &selected {
            if let Some(bits) = membership.get_mut(index) {
                *bits |= 2;
            }
        }
        for (index, clip) in all.iter().enumerate().filter(|(i, _)| matches!(membership[*i], 1 | 2)) {
            let mut bounds = g.clip_rect(clip).outset(6.0).intersect(&grid);
            if let Some(drawn) = crate::playlist_motion::damage_bounds(s, g, index, clip) {
                bounds = if bounds.is_empty() { drawn } else { bounds.union(&drawn) };
            }
            if !bounds.is_empty() {
                rows.entry(clip.track).and_modify(|row| *row = row.union(&bounds)).or_insert(bounds);
            }
        }
        s.playlist.sel = selected;
    }
    s.playlist.overlay = Some(Overlay::Marquee(rect));
    crate::playlist_tools::damage_marquee(app, before, rect, grid);
    for bounds in rows.into_values() {
        app.damage_rect(bounds);
    }
}

/// Mouse moved during a playlist drag.
pub fn drag_move(app: &mut App, d: PlDrag, grid: Rect) {
    // Drags that only move, resize or select things inside the playlist repaint just the playlist.
    let inside = matches!(
        d,
        PlDrag::Move { .. }
            | PlDrag::ResizeL { .. }
            | PlDrag::ResizeR { .. }
            | PlDrag::Slip { .. }
            | PlDrag::HeaderRange { contents: true, .. }
            | PlDrag::ZoomBox { .. }
            | PlDrag::TimeSel { .. }
            | PlDrag::Marker { .. }
            | PlDrag::Region(..)
            | PlDrag::PointSelect { .. }
            | PlDrag::PointPaint { .. }
            | PlDrag::Point { .. }
            | PlDrag::Tension { .. }
    );
    // Moving, resizing or slipping clips changes only those clips and the overview's miniature; an audio clip's fade,
    // tension or gain handle only that clip (and the hint bar). A stretch-mode resize changes every clip of the
    // stretched channels: the whole window.
    let stretching = !app.state.playlist.stretch_base.is_empty() && matches!(d, PlDrag::ResizeL { .. } | PlDrag::ResizeR { .. });
    let edited_curve = match d {
        PlDrag::Point { ch, .. } | PlDrag::Tension { ch, .. } => Some(ch),
        PlDrag::PointPaint { clip, .. } => clips(&app.state).get(clip).and_then(|clip| match clip.source {
            ClipSource::Channel(ch) => Some(ch), _ => None,
        }),
        _ => None,
    };
    let handle = edited_curve.is_some()
        || matches!(d, PlDrag::Fade { .. } | PlDrag::FadeTension { .. } | PlDrag::Gain { .. } | PlDrag::Crossfade { .. });
    let moved: Option<Vec<usize>> = match &d {
        _ if stretching => None,
        PlDrag::Move { orig, .. } | PlDrag::ResizeL { orig, .. } | PlDrag::ResizeR { orig, .. } => Some(orig.iter().map(|&(i, _)| i).collect()),
        PlDrag::Slip { i, .. } => Some(vec![*i]),
        PlDrag::Fade { targets, .. } | PlDrag::FadeTension { targets, .. } => Some(targets.clone()),
        PlDrag::Gain { starting_db, .. } => Some(starting_db.iter().map(|&(i, _)| i).collect()),
        PlDrag::Crossfade { a, b, .. } => Some(vec![*a, *b]),
        _ => edited_curve.map(|ch| clips(&app.state).iter().enumerate()
            .filter_map(|(i, clip)| (clip.source == ClipSource::Channel(ch)).then_some(i)).collect()),
    };
    let gain_readout = match d {
        PlDrag::Gain { clip, .. } => Some(clip),
        _ => None,
    };
    let rects = |s: &State, g: &PGeom, idx: &[usize]| -> Vec<Rect> {
        let mut damage = Vec::with_capacity(idx.len());
        for (i, clip) in idx.iter().filter_map(|&i| clips(s).get(i).map(|c| (i, c))) {
            damage.push(g.clip_rect(clip).outset(6.0).intersect(&grid));
            damage.extend(crate::playlist_motion::damage_bounds(s, g, i, clip));
        }
        if let Some(clip) = gain_readout.and_then(|i| clips(s).get(i))
            && let Some(bounds) = clip_gain_readout_bounds(s, g, clip)
        {
            damage.push(bounds.outset(2.0).intersect(&grid));
        }
        damage
    };
    let g = PGeom::new(&app.state, grid);
    let before = moved.as_deref().map(|idx| rects(&app.state, &g, idx));
    let (x, y) = app.mouse;
    let alt = app.alt;
    let shift = app.shift;
    let s = &mut app.state;
    let mut rows_changed = false;
    match d {
        PlDrag::HeaderRange { anchor, base, contents } => {
            let target = g.track_at(y.clamp(grid.y, grid.bottom() - 1.));
            select_header_range(s, anchor, target, base, contents);
            if contents {
                header_range_band(s, &g, anchor, target);
            }
        }
        PlDrag::Track {row,y0,started} => {
            if !started && (y-y0).abs()<5. {return;}
            let target=g.track_at(y.clamp(grid.y,grid.bottom()-1.));
            if crate::attached_mixer::active(s) {
                let source = crate::attached_mixer::lane_family(s, row);
                let dest = crate::attached_mixer::lane_family(s, target);
                let p = crate::attached_mixer::projection(s);
                s.playlist.drop_folder = attached_drop_folder(s, row, target);
                s.playlist.overlay = (s.playlist.drop_folder.is_none() && !source.contains(&target) && p.order[..p.lane_count].contains(&target)).then(|| {
                    let edge = if g.rows.rank(target) < g.rows.rank(row) { g.y_of(dest.start) }
                        else { g.y_of(dest.end - 1) + g.rows.height(dest.end - 1) };
                    Overlay::TrackInsertion(edge)
                });
            } else {
                let moving_child = group_track(s,row).is_some_and(|p|track_info(s,p).is_some_and(|r|r.folder))
                    && crate::comping::parent(s,row).is_none();
                let folder = if moving_child { track_info(s,target).filter(|r|r.folder).map(|_|target) }
                    else { folder_target(s,target) };
                s.playlist.drop_folder=folder.filter(|_|movable_members(s,&folder_members(s,row)) && target!=row);
                let root = group_track(s,target).unwrap_or(target);
                let mut end = root + 1;
                while end < TRACKS && track_info(s,end).is_some_and(|r|r.grouped) { end += 1; }
                let drop_after = moving_child && (crate::comping::parent(s,target).is_some() || is_group_track(s,target));
                s.playlist.overlay = (row != target && folder.is_none()).then(|| {
                    let edge = if moving_child {
                        if drop_after { g.y_of(end-1) + g.rows.height(end-1) }
                        else if target < row { g.y_of(target) } else { g.y_of(target) + g.rows.height(target) }
                    } else if target < row { g.y_of(root) } else { g.y_of(end-1) + g.rows.height(end-1) };
                    Overlay::TrackInsertion(edge)
                });
            }
            app.drag=Some(Drag::Pl(PlDrag::Track{row,y0,started:true}));
            if y<grid.y+16. || y>grid.bottom()-16. {
                let max=(Rows::new(s).top(TRACKS)-grid.h).max(0.);
                s.playlist_scroll.1=(s.playlist_scroll.1+if y<grid.y+16. {-s.playlist.row_h*0.4}else{s.playlist.row_h*0.4}).clamp(0.,max);
            }
        }
        PlDrag::Comp {clip,start,..} => {
            if let Some(c)=clips(s).get(clip) {
                let end=snap_round(s,&g,g.tick_at(x),alt).clamp(c.position,c.end());
                s.playlist.overlay=Some(Overlay::Comp{clip,a:start.min(end),b:start.max(end)});
            }
        }
        PlDrag::Move { x0, y0, scroll_x, track0, mut orig, copy_on_move, alt_copy, .. } => {
            let skip = moved.as_deref().unwrap_or_default();
            let delta = (x - x0 + g.scroll_x - scroll_x) / g.ppt;
            let free = alt && !alt_copy;
            let mut dt = orig.first().map_or(0, |(_, c)| snap_edge(s, &g, c.position, delta, free, skip));
            let min_pos = orig.iter().map(|(_, c)| i64::from(c.position)).min().unwrap_or(0);
            dt = dt.max(-min_pos);
            let dk = i32::from(g.rows.rank(g.track_at(y))) - i32::from(g.rows.rank(track0));
            let starting_row = |c: &Clip| i32::from(g.rows.rank(g.automation_overlay_row(c).unwrap_or(c.track)));
            let lo = orig.iter().map(|(_, c)| starting_row(c)).min().unwrap_or(0);
            let hi = orig.iter().map(|(_, c)| starting_row(c)).max().unwrap_or(0);
            let mut dk = dk.clamp(-lo, i32::from(TRACKS) - 1 - hi);
            let is_automation = |s: &State, clip: &Clip| {
                matches!(clip.source, ClipSource::Channel(ch) if s.project.automation(ch).is_some())
            };
            if dk != 0 && orig.iter().any(|(_, clip)| {
                let row = g.rows.row(starting_row(clip) + dk);
                if crate::attached_mixer::active(s) {
                    !attached_destination_editable(s, &g.rows, row)
                } else {
                    let frozen = track_info(s, row).is_some_and(|t| t.frozen.is_some());
                    (frozen && (source_kind(s, clip.source) != PickKind::Automation || compound::is_collapsed(s, clip)))
                        || (is_automation(s, clip) || compound::is_collapsed(s, clip))
                            && (g.rows.strip(row) || track_info(s, row).is_some_and(|t| t.locked))
                }
            }) {
                dk = 0;
            }
            if copy_on_move {
                // Wait for a deliberate drag to a different position before duplicating.
                if (dt == 0 && dk == 0) || (x - x0).abs().max((y - y0).abs()) < crate::hold::SLOP {
                    return;
                }
                orig = clone_clips(s, &orig);
                if orig.is_empty() { app.drag = None; return; }
                s.playlist.last_clip = None;
                s.playlist.sel = orig.iter().map(|(index, _)| *index).collect();
                app.drag = Some(Drag::Pl(PlDrag::Move {
                    x0, y0, scroll_x, track0, orig: orig.clone(), fresh: true, copy_on_move: false, alt_copy,
                }));
            }
            let independent: Vec<_> = orig.iter().map(|(_, clip)| {
                clip.independent_automation || (dk != 0 && is_automation(s, clip))
            }).collect();
            let mut changed = copy_on_move;
            let arr = arr_mut(s);
            for ((index, original), independent) in orig.iter().zip(independent) {
                if let Some(clip) = arr.clips.get_mut(*index) {
                    let position = (i64::from(original.position) + dt) as u32;
                    let track = if dk == 0 { original.track } else { g.rows.row(starting_row(original) + dk) };
                    let next = (position, track, independent);
                    if (clip.position, clip.track, clip.independent_automation) != next {
                        (clip.position, clip.track, clip.independent_automation) = next;
                        changed = true;
                    }
                }
            }
            if !changed {
                return;
            }
            rows_changed = copy_on_move || (!s.playlist.automation_owners.is_empty() && g.rows.top != Rows::new(s).top);
            s.piano.dirty = true;
        }
        PlDrag::ResizeR { x0, scroll_x, orig } => {
            let skip:Vec<_>=orig.iter().map(|&(i,_)|i).collect();
            let delta = (x - x0) + (g.scroll_x - scroll_x);
            let dt=orig.first().map_or(0,|(_,c)|snap_trim_edge(s,&g,c.end(),delta/g.ppt,alt,&skip));
            for (i, o) in &orig {
                let i = *i;
                let min = if alt {1} else if let Some(detail)=g.detail(grid_snap(s),g.meter_at(o.position).0) {
                    detail.next(o.position).saturating_sub(o.position).max(1)
                }else{g.snap_unit(grid_snap(s),o.position)} as i64;
                let len = (i64::from(o.length) + dt).max(min) as u32;
                if !stretch_clip(s, i, &o, o.position, len) {
                    resize_right(s, i, &o, len);
                }
            }
        }
        PlDrag::ResizeL { x0, scroll_x, orig } => {
            let skip:Vec<_>=orig.iter().map(|&(i,_)|i).collect();
            let delta = (x - x0) + (g.scroll_x - scroll_x);
            let dt=orig.first().map_or(0,|(_,c)|snap_trim_edge(s,&g,c.position,delta/g.ppt,alt,&skip));
            for (i, o) in &orig {
                let i = *i;
                let dt = dt.clamp(-i64::from(o.position), i64::from(o.length) - 1);
                let (pos, len) = ((i64::from(o.position) + dt) as u32, (i64::from(o.length) - dt) as u32);
                if !stretch_clip(s, i, &o, pos, len) {
                    resize_left(s, i, &o, dt);
                }
            }
        }
        PlDrag::Slip { x0, i, orig } => {
            let dt = snap_delta(s, &g, orig.position, (x - x0) / g.ppt, alt);
            slip(s, i, &orig, dt);
        }
        PlDrag::SweepErase{x:x0,y:y0,mut recorded}=>{
            let mut ids=Vec::new();
            for (i,c) in clips(s).iter().enumerate(){
                let r=g.clip_rect(c);
                let r=r.intersect(&grid);
                if r.w<=0. || r.h<=0. {continue;}
                let (mut lo,mut hi)=(0.0_f32,1.0_f32);
                for (a,d,min,max) in [(x0,x-x0,r.x,r.right()),(y0,y-y0,r.y,r.bottom())]{
                    if d==0. {if a<min || a>=max {lo=2.;}}else{
                        let (u,v)=((min-a)/d,(max-a)/d);
                        lo=lo.max(u.min(v));hi=hi.min(u.max(v));
                    }
                }
                if lo<=hi && !placement_locked(s, c) { ids.push(i); }
            }
            if !ids.is_empty() {
                if !recorded { snapshot_as(s, "Playlist erase clips"); recorded = true; }
                delete(s, ids);
                app.invalidate();
            }
            app.resize_cursor=false;app.drag=Some(Drag::Pl(PlDrag::SweepErase{x,y,recorded}));return;
        }
        PlDrag::Mute { on } => return mute_at(app, grid, on),
        PlDrag::Paint { template, visited } => return paint_to(app, &g, &template, visited, [x; 2]),
        PlDrag::CompoundPaint(stroke) => return compound::sweep(app, &g, stroke),
        PlDrag::Marquee { x0, y0, base, keep_outside } =>
            return drag_marquee(app, &g, (x0, y0), &base, keep_outside),
        PlDrag::Slice { y0 } => {
            let t = snap_round(s, &g, g.tick_at(x), alt);
            let (a, b) = (g.track_at(y0.min(y)), g.track_at(y0.max(y)));
            s.playlist.overlay = Some(Overlay::Slice { tick: t, t0: a, t1: b });
        }
        PlDrag::RightPending { x0, y0 } => {
            if (x - x0).abs() > 4.0 || (y - y0).abs() > 4.0 {
                // From now on it is a slice line that follows the mouse.
                let t = snap_round(s, &g, g.tick_at(x), alt);
                let (a, b) = (g.track_at(y0.min(y)), g.track_at(y0.max(y)));
                s.playlist.overlay = Some(Overlay::Slice { tick: t, t0: a, t1: b });
                app.drag = Some(Drag::Pl(PlDrag::Slice { y0 }));
            }
        }
        PlDrag::ZoomBox { x0, y0 } => {
            s.playlist.overlay = Some(Overlay::ZoomBox(Rect::span(x0.min(x), x0.max(x), y0.min(y), y0.max(y))));
        }
        PlDrag::Playback | PlDrag::Perform | PlDrag::ClipPreview(_) => {}
        PlDrag::SongPos => {
            s.playlist.pos = snap_down(s, &g, g.tick_at(x), alt);
            crate::init::apply(s);
        }
        PlDrag::Region(gesture)=>s.playlist.overlay=gesture.preview(s,&g,x,alt),
        PlDrag::TimeSel { range, resizing, context } => {
            if let Some((x0, y0)) = context {
                if (x - x0).hypot(y - y0) < crate::hold::SLOP { return; }
                // A drag that comes back to the press point is still a drag.
                app.drag = Some(Drag::Pl(PlDrag::TimeSel { range, resizing, context: None }));
            }
            let t = snap_round(s, &g, g.tick_at(x), alt);
            s.project.playlist_loop = range.at(t);
        }
        PlDrag::Marker { i, t0, .. } => {
            let t = snap_round(s, &g, g.tick_at(x), alt);
            let _ = t0;
            let seconds = s.project.tempo_map(s.tempo).seconds(f64::from(t));
            if let Some(m) = arr_mut(s).markers.get_mut(i) {
                m.position = t;
                if m.linear_us.is_some() { m.linear_us = Some((seconds * 1_000_000.0).round() as u64); }
            }
        }
        PlDrag::PointSelect { clip, x0, y0 } => {
            select_points(s, &g, clip, (x0, y0), (x, y));
            s.playlist.overlay = Some(Overlay::Marquee(Rect::span(x0.min(x), x0.max(x), y0.min(y), y0.max(y))));
        }
        PlDrag::PointPaint { clip, x0, y0 } => {
            if let Some(c) = clips(s).get(clip).cloned()
                && let ClipSource::Channel(ch) = c.source
                && g.body(&c).contains(x, y)
                && (x - x0).abs() >= 5.0
            {
                let steps = ((x - x0).abs() / 5.0).ceil() as usize;
                for step in 1..=steps {
                    let f = step as f32 / steps as f32;
                    let beat = beat_at(s, &g, &c, x0 + f * (x - x0));
                    let value = value_at_y(g.body(&c), y0 + f * (y - y0));
                    add_point(s, ch, beat, value);
                }
                app.drag = Some(Drag::Pl(PlDrag::PointPaint { clip, x0: x, y0: y }));
            }
        }
        PlDrag::Point { ch, clip, i, x0, y0, beat0, v0, lock } => {
            let Some(c) = clips(s).get(clip).cloned() else { return };
            let body = g.body(&c);
            // Shift locks the axis that moved most first (owner, §8).
            let lock = if shift { lock.or_else(|| ((x - x0).abs() > 3.0 || (y - y0).abs() > 3.0).then(|| (x - x0).abs() >= (y - y0).abs())) } else { None };
            app.drag = Some(Drag::Pl(PlDrag::Point { ch, clip, i, x0, y0, beat0, v0, lock }));
            let s = &mut app.state;
            let mut beat = beat0 + f64::from((x - x0) / g.ppt) / f64::from(g.ppq);
            if !alt {
                let u = f64::from(snap_unit(s, g.bar_w)) / f64::from(g.ppq);
                let (w0, _) = window(s, &c);
                beat = if g.detail(grid_snap(s),g.meter_at(c.position).0).is_some(){
                    let position=f64::from(c.position);
                    let tick=g.snap_tick(grid_snap(s),position+(beat-w0)*f64::from(g.ppq),false);
                    w0+(f64::from(tick)-position)/f64::from(g.ppq)
                }else{w0 + ((beat - w0) / u).round() * u};
            }
            let mut v = v0 + f64::from((y0 - y) / (body.h - 4.0).max(1.0));
            match lock {
                Some(true) => v = v0,
                Some(false) => beat = beat0,
                None => {}
            }
            move_point(s, ch, i, beat, v);
            let v = s.project.automation(ch).and_then(|a| a.points.get(i)).map_or(v, |p| p.value);
            app.hint = Cow::Owned(value_text(&app.state, ch, v));
        }
        PlDrag::Tension { ch, i, y0, t0 } => {
            if let Some(a) = s.project.automation_mut(ch)
                && i < a.points.len()
            {
                // Flip the sign on falling segments so dragging the midpoint handle up always raises the curve.
                let sign = if i > 0 && a.points[i].value < a.points[i - 1].value { -1.0 } else { 1.0 };
                a.points[i].tension = (t0 + sign * (y0 - y) / 80.0).clamp(-1.0, 1.0);
                s.piano.dirty = true;
            }
        }
        PlDrag::Fade { clip, out, targets } => {
            let Some(c) = clips(s).get(clip).cloned() else { return };
            let body = g.body(&c);
            let (fx_in, fx_out) = fade_xs(s, &g, &c);
            // A fade reaches at most to where the other one starts.
            let px = if out { (body.right() - x).clamp(0.0, body.right() - fx_in) } else { (x - body.x).clamp(0.0, fx_out - body.x) };
            let ms = |s: &State, c: &Clip, px: f32| {
                let ticks = f64::from(px / g.ppt);
                if out { -song_ms(s, c.end(), -ticks) as f32 } else { song_ms(s, c.position, ticks) as f32 }
            };
            let wanted = ms(s, &c, px);
            for i in targets {
                let Some(other) = clips(s).get(i).cloned() else {continue};
                let (left,right) = fade_xs(s,&g,&other);
                let body = g.body(&other);
                let room = if out {body.right()-left} else {right-body.x};
                let limit = ms(s, &other, room.max(0.));
                let on = (px>=2. && limit>0.).then_some(wanted.min(limit));
                let edge=&mut arr_mut(s).clips[i];
                if out {edge.set_fade_out(on.map(|v|(v,edge.fade_out_tension())));}
                else {edge.set_fade_in(on.map(|v|(v,edge.fade_in_tension())));}
            }
            let c=clips(s)[clip].clone();
            app.hint = Cow::Owned(handle_hint(&c, if out { Handle::FadeOut } else { Handle::FadeIn }));
            app.state.piano.dirty = true;
        }
        PlDrag::FadeTension { clip, out, y0, t0, targets } => {
            let t = (t0 + (y0 - y) * TENSION_PER_PX).clamp(-40.0, 40.0);
            for i in targets {
                let Some(c)=arr_mut(s).clips.get_mut(i) else {continue};
                if out && c.stored_fade_out().is_some() {c.set_fade_out_tension(t);}
                if !out && c.stored_fade_in().is_some() {c.set_fade_in_tension(t);}
            }
            let Some(c)=clips(s).get(clip).cloned() else { return };
            app.hint = Cow::Owned(handle_hint(&c, if out { Handle::TensionOut } else { Handle::TensionIn }));
            app.state.piano.dirty = true;
        }
        PlDrag::Gain { clip, y0, starting_db } => {
            let delta = (y0 - y) * DB_PER_PX;
            let arr = arr_mut(s);
            for (i, db0) in starting_db {
                let Some(c)=arr.clips.get_mut(i) else { continue };
                let db = (db0 + delta).clamp(gain_menu::MIN_DB, gain_menu::MAX_DB);
                c.set_gain(10f32.powf(db / 20.0));
            }
            let Some(c) = arr.clips.get(clip).cloned() else { return };
            app.hint = Cow::Owned(handle_hint(&c, Handle::Gain));
            app.state.piano.dirty = true;
        }
        PlDrag::Crossfade { a, b, y0, m0 } => {
            // The later clip's gain at the middle moves 1/120 per logical pixel; its fade-in takes the tension that
            // gives it, the earlier clip's fade-out the negative (§9a).
            let t = os_model::crossfade::tension_for_mid(m0 + f64::from(y0 - y) / XFADE_PX) as f32;
            let arr = arr_mut(s);
            if a < arr.clips.len() && b < arr.clips.len() {
                arr.clips[b].set_fade_in_tension(t);
                arr.clips[a].set_fade_out_tension(os_model::crossfade::opposite(t));
                let c = arr.clips[b].clone();
                app.hint = Cow::Owned(handle_hint(&c, Handle::Crossfade));
                app.state.piano.dirty = true;
            }
        }
    }
    if rows_changed {
        app.damage_win(crate::app::Win::Playlist);
        return;
    }
    match (moved, before) {
        (Some(idx), Some(mut dirty)) => {
            dirty.extend(rects(&app.state, &PGeom::new(&app.state, grid), &idx));
            if !handle {
                dirty.push(crate::views::playlist::overview_rect(&app.state, grid).outset(1.0));
            }
            for r in dirty {
                app.damage_rect(r);
            }
            if handle {
                app.damage_band(crate::app::HINT_RECT);
            }
        }
        _ if inside || stretching => app.damage_win(crate::app::Win::Playlist),
        _ => app.invalidate(),
    }
}

/// Button released.
pub fn drag_end(app: &mut App, d: PlDrag, grid: Rect) {
    let s = &mut app.state;
    let g = PGeom::new(s, grid);
    let overlay = s.playlist.overlay.take();
    if let PlDrag::Move { orig, .. } = &d {
        if crate::attached_mixer::active(s) {
            for (i, old) in orig {
                if let Some(row) = clips(s).get(*i).filter(|c| c.track != old.track).map(|c| c.track) {
                    crate::attached_mixer::pin_lane(s, row);
                    crate::attached_mixer::route_placement(s, *i);
                }
            }
        }
        let detached: Vec<_> = orig.iter().filter_map(|(index, old)| {
            let clip = clips(s).get(*index)?;
            match clip.source {
                ClipSource::Channel(ch) if !old.independent_automation && clip.independent_automation
                    && !clips(s).iter().any(|c| c.source == clip.source && !c.independent_automation) => Some(ch),
                _ => None,
            }
        }).collect();
        for ch in detached {
            s.playlist.automation_owners.remove(&ch);
            s.playlist.automation_views.retain(|_, active| *active != ch);
        }
    }
    // A resized clip becomes the brush for the next clip of that source.
    if let PlDrag::ResizeL { orig, .. } | PlDrag::ResizeR { orig, .. } = &d
        && let Some(c) = orig.first().and_then(|(i, _)| clips(s).get(*i)).cloned()
    {
        set_brush(s, c);
    }
    if let PlDrag::ResizeL { orig, .. } | PlDrag::ResizeR { orig, .. } = &d {
        let grown: Vec<_> = orig.iter().filter_map(|(i, old)|
            clips(s).get(*i).filter(|clip| clip.end() > old.end()).map(|_| *i)
        ).collect();
        extend_linked_automation(s, grown);
    }
    // Audio clips that land on an audio track play through its mixer track (§6c).
    if let PlDrag::Move { orig, .. } = &d {
        let idx: Vec<usize> = orig.iter().map(|&(i, _)| i).collect();
        crate::track_links::route_clips(s, &idx);
    }
    match &d {
        PlDrag::Move { orig, alt_copy, .. } if !app.alt || *alt_copy => {
            crate::playlist_motion::settle(s, grid, orig);
        }
        PlDrag::ResizeL { orig, .. } | PlDrag::ResizeR { orig, .. } if !app.alt => {
            crate::playlist_motion::settle(s, grid, orig);
        }
        _ => {}
    }
    match d {
        PlDrag::TimeSel { context: Some(at), .. } => {
            regions::loop_menu(s, at);
        }
        PlDrag::TimeSel { context: None, range, .. } => {
            let unchanged = match range {
                crate::timeline_range::RangeDrag::Draw { unchanged, .. } => unchanged,
                crate::timeline_range::RangeDrag::Move { range, .. } => Some(range),
            };
            if let Some(span) = s.project.playlist_loop.filter(|&span| Some(span) != unchanged)
                && let Some(number) = s.project.arrangement().map(|a| a.number)
            {
                s.playlist.consolidation_range = Some((number, span));
                if crate::workspace_visibility::shown("visible_playlist-select-range-clips") {
                    s.playlist.sel = clips(s).iter().enumerate()
                        .filter_map(|(i, clip)| (clip.position < span.1 && clip.end() > span.0).then_some(i))
                        .collect();
                    s.playlist.selected_points = None;
                }
            }
        }
        PlDrag::Region(gesture)=>{
            if s.rec.recording() || app.audio_rec.is_some(){s.message=Some("Finish recording before editing regions.".into());return;}
            gesture.finish(s,&g,app.mouse.0,app.alt);
        }
        PlDrag::Track{row,started:true,..}=>{
            let target=g.track_at(app.mouse.1.clamp(grid.y,grid.bottom()-1.));
            s.playlist.drop_folder=None;
            if app.mouse.1>=grid.y && app.mouse.1<grid.bottom(){
                if crate::attached_mixer::active(s) {
                    if !s.rec.recording() && app.audio_rec.is_none() {
                        if let Some(folder) = attached_drop_folder(s, row, target) {
                            s.message = move_into_folder(s, row, folder);
                        } else {
                            crate::attached_mixer::move_lane(s, row, target);
                        }
                    }
                } else if let Some(parent)=group_track(s,row).filter(|&p|track_info(s,p).is_some_and(|r|r.folder) && crate::comping::parent(s,row).is_none()) {
                    if target!=row && target!=parent {
                        if track_info(s,target).is_some_and(|r|r.folder) {
                            move_into_folder(s,row,target);
                        }else{
                            snapshot_as(s,"Move playlist track");
                            let mut order:Vec<_>=(0..TRACKS).filter(|&r|r!=row).collect();
                            let drop_after = crate::comping::parent(s,target).is_some() || is_group_track(s,target);
                            if drop_after {
                                let root=group_track(s,target).unwrap_or(target);
                                let mut end=root+1;
                                while end<TRACKS && track_info(s,end).is_some_and(|r|r.grouped) { end+=1; }
                                let at=order.iter().position(|&r|r>=end).unwrap_or(order.len());
                                order.insert(at,row);
                                arr_mut(s).tracks[row as usize].grouped=false;
                            } else {
                                order.insert(target as usize,row);
                                arr_mut(s).tracks[row as usize].grouped=group_track(s,target).is_some();
                            }
                            apply_track_order(s,&order,row,&[row],&[]);
                        }
                    }
                }else if let Some(folder)=folder_target(s,target){
                    if let Some(message)=move_into_folder(s,row,folder){s.message=Some(message);}
                }else if row!=target {
                    snapshot_as(s,"Move playlist track");reorder_track(s,row,target);
                }
            }
            app.invalidate();
        }
        PlDrag::Comp {clip,x0,start} => {
            let end=snap_round(s,&g,g.tick_at(app.mouse.0),app.alt);
            let range=if (app.mouse.0-x0).abs()>=3.0 {Some((start.min(end),start.max(end)))}else{crate::comping::section_at(s,clip,g.tick_at(app.mouse.0).max(0.) as u32)};
            if let Some(range)=range {s.message=Some(crate::comping::choose_range(s,clip,range));}
        }
        PlDrag::Perform => {
            let now = app.transport.playing().then(|| app.transport.tick().max(0.0) as u32);
            crate::perform::release(&mut app.state, now);
        }
        PlDrag::Slice { .. } => {
            if let Some(Overlay::Slice { tick, t0, t1 }) = overlay {
                snapshot(s);
                if slice(s, tick, t0, t1) == 0 {
                    crate::history::unrecord(s);
                }
            }
        }
        PlDrag::ZoomBox { x0, y0 } => {
            if app.ctrl && (app.mouse.0-x0).hypot(app.mouse.1-y0)<4. {
                let idx=(0..clips(&app.state).len()).collect::<Vec<_>>();
                zoom_on(&mut app.state,(grid.w,grid.h),&idx);
            } else { zoom_to(app,grid,x0,y0); }
        },
        PlDrag::Playback => {
            crate::warp::cancel_play(app);
            app.transport.stop();
        }
        PlDrag::ClipPreview(_) => {}
        PlDrag::SongPos => {
            // The song jumps to the new position; a running pattern goes on as the song from there, a paused one
            // stops, as with the PAT / SONG switch (§7, audio/transport.md).
            if app.transport.playing() {
                if app.transport.song() || !app.transport.paused() {
                    let p = app.state.playlist.pos;
                    app.play_song_from(p);
                } else {
                    app.transport.stop();
                }
            }
        }
        PlDrag::ResizeL { .. } | PlDrag::ResizeR { .. } if !s.playlist.stretch_base.is_empty() => {
            // Stretched channels: their Lemon Sampler takes the new stretch settings (§9b).
            for (ch, _) in std::mem::take(&mut s.playlist.stretch_base) {
                let Some(row) = s.project.channels.iter().position(|c| c.index == ch) else { continue };
                let sound = s.session.project.channels[row].sound.clone();
                s.session.plugins.set_sampler_stretch(row, &sound);
            }
        }
        PlDrag::Marker { i, t0, .. } => {
            // A click leaves no undo step; a moved marker goes back in position order.
            if markers(s).get(i).is_none_or(|m| m.position == t0) {
                crate::history::unrecord(s);
            } else {
                sort_markers(s);
                s.piano.dirty = true;
            }
            // The song position went to the marker: playback follows, as from the ruler (§7a).
            if app.transport.playing() && (app.transport.song() || !app.transport.paused()) {
                let p = app.state.playlist.pos;
                app.play_song_from(p);
            }
        }
        PlDrag::Move { orig, fresh: true, .. } => {
            extend_linked_automation(s, orig.iter().map(|&(i, _)| i));
        }
        PlDrag::Paint { .. } => {
            extend_linked_automation(s, s.playlist.sel.clone());
        }
        PlDrag::Move { orig, fresh: false, .. } | PlDrag::ResizeL { orig, .. } | PlDrag::ResizeR { orig, .. } => {
            // A click that changed nothing leaves no undo step.
            let same = orig.iter().all(|(i, o)| clips(s).get(*i) == Some(o));
            if same {
                crate::history::unrecord(s);
            }
        }
        _ => {}
    }
    let _ = g;
    app.invalidate();
}

fn attached_destination_editable(s: &State, rows: &Rows, row: u16) -> bool {
    !rows.strip(row) && !track_info(s, row).is_some_and(|t| t.locked || t.frozen.is_some())
}

/// Zoom tool / Ctrl+right-drag: frame the dragged box with room around the target.
fn zoom_to(app: &mut App, grid: Rect, x0: f32, y0: f32) {
    let (x1, y1) = app.mouse;
    let x1 = x1.clamp(grid.x, grid.right());
    let y1 = y1.clamp(grid.y, grid.bottom());
    let s = &mut app.state;
    let g = PGeom::new(s, grid);
    s.playlist.zoom_back = Some((s.playlist_bar_w, s.playlist_scroll.0, s.playlist_scroll.1));
    let bar = (g.ppq * 4) as f32;
    if (x1 - x0).abs() < 4.0 {
        let t = g.tick_at(x1);
        s.playlist_bar_w = (s.playlist_bar_w * 2.0).min(zoom_limit(s));
        s.playlist_scroll.0 = (t / bar * s.playlist_bar_w - (x1 - grid.x)).max(0.0);
    } else {
        let (t0, t1) = (g.tick_at(x0.min(x1)).max(0.0), g.tick_at(x0.max(x1)).max(0.0));
        let center = t0 + (t1 - t0) * 0.5;
        s.playlist_bar_w = (grid.w * 0.88 / ((t1 - t0).max(1.0) / bar)).clamp(4.0, zoom_limit(s));
        s.playlist_scroll.0 = (center / bar * s.playlist_bar_w - grid.w * 0.5).max(0.0);
        let center_y = y0 + (y1 - y0) * 0.5;
        let limit = (g.rows.total() - grid.h).max(0.0);
        s.playlist_scroll.1 = (s.playlist_scroll.1 + center_y - grid.cy()).clamp(0.0, limit);
    }
}

/// Zoom tool right-click: the default zoom <-> the last zoom.
fn zoom_toggle(app: &mut App) {
    let s = &mut app.state;
    let normal = crate::views::playlist::BAR_W;
    if (s.playlist_bar_w - normal).abs() > 0.01 {
        s.playlist.zoom_back = Some((s.playlist_bar_w, s.playlist_scroll.0, s.playlist_scroll.1));
        s.playlist_bar_w = normal;
        s.playlist_scroll.0 = 0.0;
    } else if let Some((z, sx, sy)) = s.playlist.zoom_back {
        s.playlist.zoom_back = Some((s.playlist_bar_w, s.playlist_scroll.0, s.playlist_scroll.1));
        s.playlist_bar_w = z;
        s.playlist_scroll = (sx, sy);
    }
    app.invalidate();
}

/// Zoom so the clips `idx` (or all) fill the view (Shift+Z, "Zoom on selection").
pub fn zoom_on(s: &mut State, grid: (f32, f32), idx: &[usize]) {
    let cs: Vec<Clip> = idx.iter().filter_map(|&i| clips(s).get(i).cloned()).collect();
    let (Some(a), Some(b)) = (cs.iter().map(|c| c.position).min(), cs.iter().map(|c| c.end()).max()) else { return };
    let bar = ref_bar(s) as f32;
    let span = ((b - a) as f32 / bar).max(1.0);
    s.playlist_bar_w = (grid.0 / span).clamp(4.0, zoom_limit(s));
    s.playlist_scroll.0 = a as f32 / bar * s.playlist_bar_w;
    let rows=Rows::new(s);let top=cs.iter().map(|c|rows.rank(c.track)).min().unwrap_or(0);
    // The selected tracks fill the view's height, on FL's 2 px height steps (§5; FL measured only at the maximum).
    let n = f32::from(cs.iter().map(|c|rows.rank(c.track)).max().unwrap_or(0) - top + 1);
    let fit = ROW_MIN + ((grid.1 / n - ROW_MIN) / 2.0).floor() * 2.0;
    s.playlist.row_h = fit.clamp(ROW_MIN, ROW_MAX);
    s.playlist_scroll.1 = Rows::new(s).top(rows.row(top.into()));
}

/// The current arrangement's name.
pub fn arrangement_name(s: &State) -> String {
    s.project.arrangement().and_then(|a| a.name.clone()).unwrap_or_else(|| "Arrangement".into())
}

fn cmd_is_clone(c: &Cmd) -> bool {
    matches!(c, Cmd::ArrClone)
}

/// Shows arrangement number `n` (event 100, spec: flp/events/playlist.md): selection and undo belong to the one
/// left; a playing song continues with the new one.
pub fn show_arrangement(s: &mut State, n: u16) {
    s.playlist.folder_motion.clear();
    s.playlist.header_selection.clear();s.playlist.header_anchor=None;
    s.project.current_arrangement = Some(n);
    s.playlist.sel.clear();
    s.playlist.hover_clip = None;
    s.playlist.hover_handle = None;
    crate::history::forget_playlist(s);
    s.piano.dirty = true;
}

/// The arrangement menu of the playlist title (§12, as FL 26 shows it): the arrangements (the current one ticked),
/// then Clone, Rename, Delete, Merge with, Add one.
pub fn arrangement_menu(s: &State, x: f32, y: f32) -> Popup {
    let cur = s.project.arrangement().map(|a| a.number);
    let mut items = vec![PItem::head("Arrangements")];
    for a in &s.project.arrangements {
        let name = a.name.clone().unwrap_or_else(|| "Arrangement".into());
        items.push(PItem::new(name, Cmd::ArrSelect(a.number)).mark(Mark::Radio(Some(a.number) == cur)));
    }
    let others: Vec<PItem> = s
        .project
        .arrangements
        .iter()
        .filter(|a| Some(a.number) != cur)
        .map(|a| PItem::new(a.name.clone().unwrap_or_else(|| "Arrangement".into()), Cmd::ArrMerge(a.number)))
        .collect();
    items.push(PItem::head("Current Arrangement"));
    items.push(PItem::new("Clone...", Cmd::ArrClone));
    items.push(PItem::new("Rename...", Cmd::ArrRename));
    let delete = PItem::new("Delete", Cmd::ArrDelete);
    items.push(if s.project.arrangements.len() > 1 { delete } else { delete.off() });
    items.push(if others.is_empty() { PItem::new("Merge with...", Cmd::Nothing).off() } else { PItem::sub("Merge with...", others) });
    items.push(PItem::sep());
    items.push(PItem::new("Add one...", Cmd::ArrAdd));
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Collapses or expands the group led by track `t` or by `t`'s group track (§6a); no-op for an ungrouped track
/// without members.
pub fn toggle_collapse(s: &mut State, t: u16) {
    let Some(g) = group_track(s, t).or_else(|| is_group_track(s, t).then_some(t)) else { return };
    snapshot(s);
    let tr = &mut arr_mut(s).tracks[usize::from(g)];
    let open = tr.collapsed;
    tr.collapsed = !open;
    let animate = s.cables.borrow().animations();
    let key = (s.project.current_arrangement, g);
    s.playlist.folder_motion.start(key, open, animate, std::time::Instant::now());
}

pub(crate) fn tick_folders(app: &mut crate::app::App, now: std::time::Instant, animate: bool) {
    if !app.state.playlist.folder_motion.running() { return; }
    app.state.playlist.folder_motion.advance(now, animate);
    if let Some(grid) = app.pl_grid() {
        let max = (Rows::new(&app.state).scroll_height() - grid.h).max(0.);
        app.state.playlist_scroll.1 = app.state.playlist_scroll.1.min(max);
    }
    app.damage_win(crate::app::Win::Playlist);
}

fn range_screen_bounds(s: &State, grid: Rect, start: u32, end: u32) -> (f32, f32) {
    let ppq = u32::from(s.project.ppq.max(4));
    let pixels_per_tick = s.playlist_bar_w / (ppq * 4) as f32;
    let origin = f64::from(grid.x) - f64::from(s.playlist_scroll.0);
    let x_at = |tick: u32| snap(origin + f64::from(tick as f32) * f64::from(pixels_per_tick));
    (x_at(start), x_at(end))
}

fn range_contains_x(s: &State, grid: Rect, x: f32) -> bool {
    s.project.playlist_loop.is_some_and(|(start, end)| {
        let (left, right) = range_screen_bounds(s, grid, start, end);
        (left..=right).contains(&x)
    })
}

pub(crate) fn active_consolidation_range(s: &State) -> Option<(u32, u32)> {
    let (number, span) = s.playlist.consolidation_range?;
    (s.project.playlist_loop == Some(span) && s.project.arrangement()?.number == number).then_some(span)
}

/// Returns the boundary that stays fixed when the pointer is over a ruler resize handle.
pub(crate) fn ruler_resize_anchor(s: &State, grid: Rect, x: f32) -> Option<u32> {
    let (start, end) = s.project.playlist_loop?;
    let (left, right) = range_screen_bounds(s, grid, start, end);
    let distance = |edge: f32| {
        if (grid.x..=grid.right()).contains(&edge) { (x - edge).abs() } else { f32::INFINITY }
    };
    let (left_distance, right_distance) = (distance(left), distance(right));
    (left_distance.min(right_distance) <= 7.0)
        .then_some(if left_distance <= right_distance { end } else { start })
}

/// Whether `y` sits inside Studio's top cycle lane, where plain left-drag draws or moves the loop.
pub(crate) fn in_cycle_lane(s: &State, grid: Rect, y: f32) -> bool {
    if !s.studio { return false; }
    let r = crate::views::playlist::ruler_rect(s, grid);
    y >= r.y && y < r.y + crate::views::playlist::studio::CYCLE_H
}

/// Seek, draw a time selection, resize an edge, or move the whole range on the ruler.
pub fn press_ruler(app: &mut App, grid: Rect, right: bool) {
    use crate::timeline_range::{RangeDrag, ruler_double_click};

    let x = app.mouse.0;
    let s = &mut app.state;
    s.playlist.popup = None;
    let g = PGeom::new(s, grid);
    let anchor = snap_round(s, &g, g.tick_at(x), app.alt);
    let original = s.project.playlist_loop;
    let inside = range_contains_x(s, grid, x);
    let context = (right && inside && regions::shown()).then_some(app.mouse);
    let ctrl_draw = app.ctrl && !right;
    let cycle_lane = !right && in_cycle_lane(s, grid, app.mouse.1);
    let drag = if (!right && app.shift || cycle_lane) && inside && let Some(range) = original
        && ruler_resize_anchor(s, grid, x).is_none()
    {
        s.playlist.last_ruler = None;
        PlDrag::TimeSel { range: RangeDrag::Move { anchor, range }, resizing: false, context }
    } else if !ctrl_draw && let Some(anchor) = ruler_resize_anchor(s, grid, x) {
        s.playlist.last_ruler = None;
        PlDrag::TimeSel { range: RangeDrag::Draw { anchor, unchanged: original }, resizing: true, context }
    } else if cycle_lane {
        s.playlist.last_ruler = None;
        s.project.playlist_loop = None;
        PlDrag::TimeSel { range: RangeDrag::Draw { anchor, unchanged: None }, resizing: false, context: None }
    } else {
        let double = if right || ctrl_draw || app.shift {
            s.playlist.last_ruler = None;
            false
        } else {
            ruler_double_click(&mut s.playlist.last_ruler, x)
        };
        if right || ctrl_draw || double {
            if double || (right && !inside) {
                s.project.playlist_loop = None;
            }
            let range = RangeDrag::Draw { anchor, unchanged: s.project.playlist_loop };
            PlDrag::TimeSel { range, resizing: false, context }
        } else {
            s.playlist.pos = snap_down(s, &g, g.tick_at(x), app.alt);
            // Seeking switches to SONG; drawing or moving a loop keeps the current transport mode.
            s.song_mode = true;
            crate::init::apply(s);
            PlDrag::SongPos
        }
    };
    app.drag = Some(Drag::Pl(drag));
    app.invalidate();
}

/// The marker under x in the marker lane.
pub fn marker_at(s: &State, g: &PGeom, x: f32) -> Option<usize> {
    markers(s).iter().enumerate().rev().find(|(_, m)| {
        let mx = g.x64(crate::scoring::marker_x(s, m)) as f32;
        x >= mx - marker_icon(m.kind).1.max(2.0) && x <= mx + marker_w(s, m)
    }).map(|(i, _)| i)
}

/// Width of a marker tab: its action's icon and its label.
pub fn marker_w(s: &State, m: &TimeMarker) -> f32 {
    let n = crate::perform::pad_name(s, m).map_or_else(|| m.name.chars().count(), |p| p.chars().count());
    (n as f32 * 7.0 + 18.0 + marker_icon(m.kind).0 + if m.linear_us.is_some() { 42.0 } else { 0.0 }).max(24.0)
}

/// How far a marker's name sits right of where it would without an action icon, and how far the icon reaches left of
/// the marker's tick, in pixels (§7a "Look"): the Start bracket moves the name 8 px; the Loop arrow's tip and the
/// Marker loop arrow stand on the tick, half of them left of it.
pub fn marker_icon(kind: u8) -> (f32, f32) {
    match kind {
        TimeMarker::START => (8.0, 0.0),
        TimeMarker::LOOP => (3.0, 5.0),
        TimeMarker::MARKER_LOOP => (4.0, 5.0),
        TimeMarker::SKIP => (9.0, 0.0),
        TimeMarker::PAUSE => (8.0, 0.0),
        TimeMarker::PUNCH_IN | TimeMarker::PUNCH_OUT => (14.0, 0.0),
        TimeMarker::SIGNATURE => (14.0, 0.0),
        TimeMarker::KEY => (10.0, 0.0),
        _ => (0.0, 0.0),
    }
}

/// Marker row press (§7a): left on a marker moves the song position to it and drags it; right opens its menu, or
/// away from the markers the row's menu, whose items act at the clicked tick (snapped).
pub fn press_markers(app: &mut App, grid: Rect, right: bool) {
    let (x, y) = app.mouse;
    let alt = app.alt;
    let s = &mut app.state;
    s.playlist.popup = None;
    let g = PGeom::new(s, grid);
    let hit = marker_at(s, &g, x);
    if right {
        let tick = snap_round(s, &g, g.tick_at(x), alt);
        s.playlist.popup = Some(match hit {
            Some(i) => marker_menu(s, i, tick, x, y),
            None => lane_menu(tick, x, y),
        });
    } else if let Some(i) = hit {
        snapshot(s);
        let t0 = markers(s)[i].position;
        // As a click on the ruler: SONG mode, the initial values follow (§7).
        s.playlist.pos = markers(s)[i].song_tick(&s.project.tempo_map(s.tempo));
        s.song_mode = true;
        crate::init::apply(s);
        app.drag = Some(Drag::Pl(PlDrag::Marker { i, dt: 0, t0 }));
    }
    app.invalidate();
}

/// Track header press (§6): name area selects (double-click renames); right-click opens the track menu.
fn folder_target(s:&State,t:u16)->Option<u16>{
    let root=group_track(s,t).unwrap_or(t);
    (is_group_track(s,root) && track_info(s,root).is_some_and(|x|x.comp.is_none())).then_some(root)
}

fn folder_members(s:&State,t:u16)->Vec<u16>{
    let mut rows=if s.playlist.header_selection.contains(&t){s.playlist.header_selection.clone()}else{vec![t]};
    rows.sort_unstable();rows.dedup();rows
}

pub fn set_track_color(s: &mut State, track: u16, color: Option<Rgb>) {
    if let Some(color) = color { crate::rename::remember_color(color); }
    let rows = folder_members(s, track);
    if rows.iter().all(|&row| track_info(s, row).and_then(|item| item.color) == color) {
        return;
    }
    snapshot_as(s, "Playlist track color");
    let tracks = &mut arr_mut(s).tracks;
    for row in rows {
        if let Some(track) = tracks.get_mut(usize::from(row)) {
            track.color = color;
            if color.is_some() && track.name.is_none() {
                track.name = Some(format!("Track {}", row + 1));
            }
        }
    }
    s.piano.dirty = true;
}

pub fn rename_track(s: &mut State, track: u16, name: &str) {
    let name = name.trim();
    let name = (!name.is_empty() && name != format!("Track {}", track + 1)).then(|| name.to_owned());
    if let Some(insert) = crate::playlist_links::name_output(s, track).filter(|&n| n > 0) {
        return crate::playlist_links::rename_pair(s, track, insert, name);
    }
    if track_info(s, track).and_then(|item| item.name.as_deref()) != name.as_deref() {
        snapshot_as(s, "Rename Playlist track");
        // Empty attached lanes borrow a row from the free pool. Once named,
        // keep the row with the insert on which the user renamed it.
        if name.is_some()
            && crate::attached_mixer::active(s)
            && !track_info(s, track).is_some_and(|lane| lane.name.is_some() || lane.grouped)
            && !clips(s).iter().any(|clip| clip.track == track)
            && crate::playlist_links::linked_output(s, track).is_none()
        {
            crate::attached_mixer::pin_lane(s, track);
        }
        if let Some(track) = arr_mut(s).tracks.get_mut(usize::from(track)) {
            track.name = name;
        }
        s.piano.dirty = true;
    }
}
/// Resolve "above" in the order the user sees, including the attached Mixer's lane order.
fn group_targets(s: &State, clicked: u16) -> Vec<(u16, u16)> {
    let selected = folder_members(s, clicked);
    let rows = Rows::new(s);
    let mut above = None;
    let mut targets = Vec::new();
    for &row in &rows.order {
        if rows.strip(row) { continue; }
        if let Some(parent) = above
            && selected.contains(&row)
            && !track_info(s, row).is_some_and(|t| t.folder || t.comp.is_some())
            && crate::comping::parent(s, row).is_none()
            && !track_info(s, group_track(s, parent).unwrap_or(parent)).is_some_and(|t| t.comp.is_some())
        {
            targets.push((row, parent));
        }
        above = Some(row);
    }
    targets
}

fn group_with_above(s: &mut State, clicked: u16) {
    let targets = group_targets(s, clicked);
    if targets.is_empty() { return; }
    let join = targets.iter().any(|&(row, _)| group_track(s, row).is_none());
    snapshot_as(s, if join { "Group with above track" } else { "Ungroup playlist tracks" });
    let mut order: Vec<u16> = (0..TRACKS).collect();
    let tracks = &mut arr_mut(s).tracks;
    for (row, above) in targets {
        if tracks[row as usize].grouped == join { continue; }
        if join {
            // Families are stored as consecutive source rows. When the visible
            // order differs, carry the row and its existing children together.
            let from = order.iter().position(|&r| r == row).unwrap();
            let end = |after: usize, order: &[u16]| (after+1..order.len())
                .find(|&i| !tracks[order[i] as usize].grouped).unwrap_or(order.len());
            let parent = order.iter().position(|&r| r == above).unwrap();
            let at = end(parent, &order);
            if at != from {
                let last = end(from, &order);
                if at <= from { order[at..last].rotate_right(last - from); }
                else if at >= last { order[from..at].rotate_left(last - from); }
            }
        }
        tracks[row as usize].grouped = join;
    }
    if order.iter().enumerate().any(|(i, &row)| i != row as usize) {
        apply_track_order(s, &order, clicked, &[], &[]);
    } else {
        crate::attached_mixer::clear(s);
    }
}

fn movable_members(s:&State,rows:&[u16])->bool{
    rows.iter().all(|&r|!is_group_track(s,r) && crate::comping::parent(s,r).is_none())
}

fn attached_drop_folder(s: &State, row: u16, target: u16) -> Option<u16> {
    let rows = folder_members(s, row);
    folder_target(s, target).filter(|&folder| {
        track_info(s, folder).is_some_and(|track| track.folder)
            && movable_members(s, &rows)
            && !rows.contains(&folder)
            && rows.iter().any(|&r| group_track(s, r) != Some(folder))
    })
}

fn move_into_folder(s:&mut State,t:u16,folder:u16)->Option<String>{
    let rows=folder_members(s,t);
    if rows.contains(&folder){return None;}
    if !movable_members(s,&rows){return Some("Select individual tracks to move into this folder.".into());}
    if rows.iter().all(|&r|group_track(s,r)==Some(folder)){return None;}
    if rows.iter().chain([&folder]).any(|&r| track_info(s, r).is_some_and(|track| track.locked)) {
        return Some("Unlock the Playlist track before moving it.".into());
    }
    snapshot_as(s,"Move tracks into folder");
    if crate::attached_mixer::active(s) {
        let projection = crate::attached_mixer::projection(s);
        let order = &projection.order[..projection.lane_count];
        for &row in order { crate::attached_mixer::pin_lane(s, row); }
        arr_mut(s).attached_order = order.to_vec();
    }
    let boundary=(folder+1..TRACKS).find(|&r|!track_info(s,r).is_some_and(|t|t.grouped)).unwrap_or(TRACKS);
    let mut order:Vec<_>=(0..TRACKS).filter(|r|!rows.contains(r)).collect();
    let at=order.partition_point(|r|*r<boundary);
    order.splice(at..at,rows.iter().copied());
    for &r in &rows{arr_mut(s).tracks[r as usize].grouped=true;}
    arr_mut(s).tracks[folder as usize].folder=true;
    apply_track_order(s,&order,t,&rows,&[]);
    Some(format!("Moved {} track(s) into folder",rows.len()))
}

fn select_header_range(s: &mut State, anchor: u16, target: u16, mut base: Vec<u16>, contents: bool) {
    let rows=Rows::new(s);
    for row in rows.order.iter().copied().filter(|r|rows.between(*r,anchor,target)) {
        if !base.contains(&row) {
            base.push(row);
        }
    }
    if contents {
        s.playlist.sel = clips(s).iter().enumerate()
            .filter_map(|(i, clip)| base.contains(&clip.track).then_some(i))
            .collect();
    }
    s.playlist.header_selection = base;
}

fn header_range_band(s: &mut State, g: &PGeom, anchor: u16, target: u16) {
    let top = g.y_of(anchor).min(g.y_of(target));
    let bottom = (g.y_of(anchor)+g.rows.height(anchor)).max(g.y_of(target)+g.rows.height(target));
    s.playlist.overlay = Some(Overlay::Marquee(Rect::new(g.grid.x, top, g.grid.w, bottom - top)));
}

pub fn press_header(app: &mut App, t: u16, right: bool, at: (f32, f32)) {
    app.state.playlist.rename_focus = RenameFocus::Track;
    app.state.playlist.picker_ui.focused = false;
    let contents = !right && crate::playlist_tools::range_chord(app);
    let grid = app.pl_grid();
    let s = &mut app.state;
    s.playlist.popup = None;
    crate::attached_mixer::select_lane(s,t);
    if s.studio { crate::inspector::follow(s, t); }
    if right {
        if !s.playlist.header_selection.is_empty() && !s.playlist.header_selection.contains(&t){
            s.playlist.header_selection=vec![t];s.playlist.header_anchor=Some(t);
        }
        s.playlist.popup = Some(track_menu(s, t, app.mouse.0, app.mouse.1));
        return app.invalidate();
    }
    // Performance mode: a click on a playing track's header stops it at the next sync point, with Alt at once (spec:
    // ui/performance-mode.md §3).
    if crate::perform::zone(s).is_some() && s.playlist.perform.live.contains_key(&t) {
        let playing = app.transport.playing().then(|| app.transport.tick().max(0.0) as u32);
        crate::perform::stop(&mut app.state, t, playing, app.alt);
    }
    let s = &mut app.state;
    // Selecting an instrument lane after arming global Record sets up a Song take.
    if s.rec.armed && crate::record::Opt::Notes.on() && crate::attached_mixer::active(s)
        && let Some(channel) = crate::piano::channel(s)
        && crate::smart_recording::instrument_lane_for(s, channel) == Some(t)
    {
        s.song_mode = true;
    }
    let now = crate::anim::now();
    s.playlist.sel.clear();
    let anchor = if app.shift && !contents { s.playlist.header_anchor.unwrap_or(s.playlist.track) } else { t };
    if app.ctrl || app.shift{
        let mut base=if app.ctrl && !contents {s.playlist.header_selection.clone()}else{Vec::new()};
        if app.ctrl && !app.shift && base.contains(&t){base.retain(|&r|r!=t);s.playlist.header_selection=base;s.playlist.last_header=None;return app.invalidate();}
        select_header_range(s, anchor, t, base.clone(), contents);
        if contents && let Some(grid) = grid {
            let g = PGeom::new(s, grid);
            header_range_band(s, &g, anchor, t);
        }
        s.playlist.header_anchor=Some(anchor);s.playlist.track=t;s.playlist.last_header=None;
        app.drag = Some(Drag::Pl(PlDrag::HeaderRange { anchor, base, contents }));
        return app.invalidate();
    }
    s.playlist.header_anchor=Some(t);s.playlist.header_selection=vec![t];
    let double = s.playlist.last_header.is_some_and(|(lt, when)| lt == t && now.duration_since(when).as_millis() < 450);
    s.playlist.track = t;
    s.playlist.last_header = Some((t, now));
    if double {
        start_edit(s, EditTarget::TrackName(t), at);
    } else {
        app.drag=Some(Drag::Pl(PlDrag::Track {row:t,y0:app.mouse.1,started:false}));
    }
    app.invalidate();
}

/// Track LED: click mutes, Ctrl+click or right-click solos (§6).
pub fn press_led(app: &mut App, t: u16, right: bool) {
    snapshot(&mut app.state);
    // Alt: the whole group the track is in (its group track and the tracks grouped under it).
    let group = if app.alt { group_span(&app.state, t) } else { None };
    match group {
        Some(g) if right || app.ctrl => toggle_group_solo(&mut app.state, g),
        Some(g) => {
            let on = !track_on(&app.state, t);
            set_tracks_on(&mut app.state, g, on);
        }
        None if right || app.ctrl => toggle_solo(&mut app.state, t),
        None => toggle_track(&mut app.state, t),
    }
    app.invalidate();
}

/// The tracks of the group track `t` is in or leads (§6a): its group track to its last grouped track.
pub fn group_span(s: &State, t: u16) -> Option<(u16, u16)> {
    let lead = group_track(s, t).or_else(|| is_group_track(s, t).then_some(t))?;
    let mut last = lead;
    while track_info(s, last + 1).is_some_and(|x| x.grouped) {
        last += 1;
    }
    Some((lead, last))
}

/// Alt+click on a group's LED: every track of the group on or off.
fn set_tracks_on(s: &mut State, (a, b): (u16, u16), on: bool) {
    s.playlist.solo = None;
    let arr = arr_mut(s);
    for tr in arr.tracks.iter_mut().take(usize::from(b) + 1).skip(usize::from(a)) {
        tr.enabled = on;
    }
    s.piano.dirty = true;
}

/// Alt+right-click on a group's LED: solo the group (its tracks on, the others muted); again ends the solo, as
/// [`toggle_solo`] does for one track.
fn toggle_group_solo(s: &mut State, (a, b): (u16, u16)) {
    if let Some((was, _)) = s.playlist.solo {
        end_solo(s);
        if was == a {
            return;
        }
    }
    let arr = arr_mut(s);
    let states: Vec<bool> = arr.tracks.iter().map(|t| t.enabled).collect();
    for (k, tr) in arr.tracks.iter_mut().enumerate() {
        tr.enabled = (usize::from(a)..=usize::from(b)).contains(&k);
    }
    s.playlist.solo = Some((a, states));
    s.piano.dirty = true;
}

pub fn start_edit(s: &mut State, target: EditTarget, at: (f32, f32)) {
    let rename = match target {
        EditTarget::TrackName(n) => Some(crate::patterns::BoxTarget::PlaylistTrack(n)),
        EditTarget::MixerName(n) => Some(crate::patterns::BoxTarget::MixerTrack(n)),
        EditTarget::PatternName(n) => Some(crate::patterns::BoxTarget::Name(n)),
        _ => None,
    };
    if let Some(target) = rename {
        s.playlist.edit = None;
        if crate::rename::editable(s, target) { crate::patterns::open_name_box(s, target, at); }
        else { s.message = Some("Unlock or unfreeze the track before renaming it".into()); }
        return;
    }
    let text = match target {
        EditTarget::Grid(control)=>control.text(s),
        EditTarget::RangeGain(..) => "0 dB".into(),
        EditTarget::ClipGain(i) => gain_menu::value_text(s, i),
        EditTarget::ClipPitch(i) => clips(s).get(i).map_or_else(String::new, clip_pitch::label),
        EditTarget::MidiOutMap(row, field) => field.text(s, row),
        EditTarget::CompoundName(id) => compound::name(s, id),
        EditTarget::Region(index,..)=>regions::name(s,index),
        EditTarget::Tempo => format!("{:.3}", s.tempo),
        EditTarget::StageWords(line) => crate::stage::line(s, line),
        EditTarget::Handle(i, h) => clips(s).get(i).map_or_else(String::new, |c| crate::clip_handles::text(c, h)),
        EditTarget::VisualText(key, artist) => crate::visual_scenes::text(s, key, artist),
        EditTarget::VisualValue(key, param) => crate::visual_scenes::value_text(s, key, param),
        target @ (EditTarget::TimelineTempo(_) | EditTarget::TimelineTempoPosition(_) | EditTarget::TimelineChord(_) | EditTarget::TimelineVideoStart(_) | EditTarget::TimelineMarkerSeconds(_)) =>
            crate::scoring::edit_text(s, target),
        EditTarget::TrackName(t) => track_name_for_edit(s, t),
        EditTarget::ArrangementName => arrangement_name(s),
        EditTarget::MarkerName(i) => markers(s).get(i).map(|m| m.name.clone()).unwrap_or_default(),
        EditTarget::PianoMarkerName(n, i) => s.project.pattern(n).and_then(|p| p.markers.get(i)).map(|m| m.name.clone()).unwrap_or_default(),
        EditTarget::NewPianoMarker(n, _) => crate::piano_tools::marker_name(s, n),
        EditTarget::NewMarker(_) | EditTarget::MarkerBase(_) | EditTarget::MarkerTwo(..) => String::new(),
        EditTarget::PointValue(ch, i) => {
            let v = s.project.automation(ch).and_then(|a| a.points.get(i)).map_or(0.0, |p| p.value);
            match s.project.automation(ch).and_then(|a| a.target()).map(target::decode) {
                Some(target::Target::Tempo) => format!("{:.3}", auto_tempo(v)),
                _ => format!("{:.1}%", v * 100.0),
            }
        }
        EditTarget::PatternName(n) => source_name(s, ClipSource::Pattern(n)),
        EditTarget::MixerName(n) => crate::mixer::name(s, n),
        EditTarget::MixerSeparatorName(n) => crate::mixer::section_label(s, n).into(),
        EditTarget::PlaybackDelay(row) => s.project.channels.get(row).map_or(0, |c| c.misc.playback_delay_ms).to_string(),
        EditTarget::MixerInputDelay(n) => crate::mixer_recording::input_delay_text(s, n),
        EditTarget::SlotName(t, k) => crate::mixer::slot_name(s, t, k).unwrap_or_default(),
        EditTarget::MemberName(t, k, id) => crate::container::member(s, t, k, id).map(|m| m.shown().to_string()).unwrap_or_default(),
        EditTarget::MixerInsert(_) => "2".into(),
        EditTarget::MixerGroup(_) | EditTarget::MixerSubmix(_) => String::new(),
        EditTarget::Chords => crate::chord_tool::last(),
        EditTarget::TypeIn(t, norm) => crate::typein::text(s, t, norm),
    };
    let sel = matches!(target,
        EditTarget::Grid(_) | EditTarget::RangeGain(..) | EditTarget::ClipGain(_) | EditTarget::ClipPitch(_) | EditTarget::MidiOutMap(..) | EditTarget::CompoundName(_) | EditTarget::Region(..) | EditTarget::TrackName(_) | EditTarget::MarkerName(_) | EditTarget::PatternName(_)
        | EditTarget::MixerName(_) | EditTarget::ArrangementName
        | EditTarget::PianoMarkerName(..) | EditTarget::NewPianoMarker(..) | EditTarget::SlotName(..)
        | EditTarget::MixerSeparatorName(_) | EditTarget::MixerInputDelay(_) | EditTarget::PlaybackDelay(_)
        | EditTarget::VisualText(..) | EditTarget::VisualValue(..)
        | EditTarget::TimelineTempo(_) | EditTarget::TimelineTempoPosition(_) | EditTarget::TimelineChord(_)
        | EditTarget::TimelineVideoStart(_) | EditTarget::TimelineMarkerSeconds(_)
    );
    let editor = if sel {
        crate::dialog::Field::selected(&text)
    } else {
        crate::dialog::Field::from(text.as_str())
    };
    s.playlist.edit = Some(TextEdit { target, text, at, sel, editor });
}

/// Enter in the text box.
pub fn commit_edit(s: &mut State) {
    let Some(e) = s.playlist.edit.take() else { return };
    if let EditTarget::Grid(control)=e.target{return control.commit(s,e.text.trim());}
    if let EditTarget::RangeGain(index, start, end) = e.target { return range_gain::commit(s, index, (start, end), &e.text); }
    if let EditTarget::ClipGain(i) = e.target { return gain_menu::commit(s, i, &e.text); }
    if let EditTarget::ClipPitch(i) = e.target { return clip_pitch::commit(s, i, &e.text); }
    if let EditTarget::MidiOutMap(row, field) = e.target { return field.commit(s, row, e.text.trim()); }
    if let EditTarget::CompoundName(id) = e.target {
        if let Some(error) = compound::commit_name(s, id, &e.text) { s.message = Some(error); }
        return;
    }
    if let EditTarget::Region(index,a,b)=e.target{return regions::commit(s,index,a,b,e.text.trim());}
    if let EditTarget::NewPianoMarker(pattern, tick) = e.target {
        let text = e.text.trim();
        if !text.is_empty() {
            crate::piano_tools::add_marker(s, pattern, tick, text);
        }
        return;
    }
    if let EditTarget::PianoMarkerName(n, i) = e.target {
        let text = e.text.trim();
        if s.project.pattern(n).and_then(|p| p.markers.get(i)).is_some_and(|m| m.name != text) {
            crate::history::record(s, "Rename piano roll marker", crate::history::Snap::pattern_slot(s, n));
            crate::patterns::pat_mut(s, n).markers[i].name = text.to_owned();
            s.piano.dirty = true;
        }
        return;
    }
    if let EditTarget::VisualValue(key, param) = e.target {
        return crate::visual_scenes::edit_value(s, key, param, &e.text);
    }
    if let EditTarget::VisualText(key, artist) = e.target {
        return crate::visual_scenes::edit_text(s, key, artist, &e.text);
    }
    if let EditTarget::MixerName(n) = e.target {
        crate::mixer::rename_track(s, n, &e.text);
        return;
    }
    if let EditTarget::SlotName(t, k) = e.target {
        crate::control::edit(s, "Slot name", crate::control::command::Region::Project, |s| {
            if crate::mixer::locked(s, t) { return; }
            // The name is kept in the project (`edit::mixer::set_slot_label`), so undo and redo carry it.
            crate::edit::mixer::set_slot_label(&mut s.session, t, k, (!e.text.is_empty()).then_some(e.text));
        });
        return;
    }
    if let EditTarget::MixerSeparatorName(n) = e.target {
        return crate::mixer::rename_separator(s, n, &e.text);
    }
    if let EditTarget::PlaybackDelay(row) = e.target {
        let Ok(ms) = e.text.trim().parse::<i16>() else { s.message = Some("Enter a delay from -1000 to +1000 ms.".into()); return; };
        if !(-1000..=1000).contains(&ms) { s.message = Some("Enter a delay from -1000 to +1000 ms.".into()); return; }
        if let Some(ch) = s.project.channels.get(row) && ch.misc.playback_delay_ms != ms {
            let before = crate::history::Snap::PlaybackDelay(row, ch.misc.playback_delay_ms);
            crate::history::record(s, "Channel playback delay", before);
            s.project.channels[row].misc.playback_delay_ms = ms;
            s.piano.dirty = true;
        }
        return;
    }
    if let EditTarget::MixerInputDelay(n) = e.target {
        return crate::mixer_recording::commit_input_delay(s, n, &e.text);
    }
    if e.target == EditTarget::Tempo {
        let text = e.text.trim();
        if let Ok(bpm) = text.parse::<f64>() {
            if bpm.is_finite() && (10.0..=522.0).contains(&bpm) {
                if bpm != s.tempo {
                    crate::history::record(s, "Tempo", crate::history::Snap::Tempo(s.tempo));
                    s.tempo = bpm;
                    s.piano.dirty = true;
                }
                return;
            }
        }
        s.message = Some("Enter a tempo from 10 to 522 BPM.".into());
        return;
    }
    if matches!(e.target, EditTarget::TimelineTempo(_) | EditTarget::TimelineTempoPosition(_) | EditTarget::TimelineChord(_) | EditTarget::TimelineVideoStart(_) | EditTarget::TimelineMarkerSeconds(_)) {
        return crate::scoring::edit(s, e.target, e.text.trim());
    }
    if let EditTarget::TrackName(t) = e.target {
        return rename_track(s, t, &e.text);
    }
    if let EditTarget::StageWords(line) = e.target {
        return crate::stage::correct(s, line, &e.text);
    }
    // The pattern's and the arrangement's names record their own step (a command on the project), and the name box
    // ArrAdd / ArrClone opened joins theirs (`newest_done`): a snapshot here would come first and split it off.
    if !matches!(e.target, EditTarget::PatternName(_) | EditTarget::ArrangementName) {
        snapshot(s);
    }
    let text = e.text.trim().to_string();
    match e.target {
        EditTarget::StageWords(_) | EditTarget::VisualText(..) | EditTarget::VisualValue(..) | EditTarget::Tempo | EditTarget::TimelineTempo(_) | EditTarget::TimelineTempoPosition(_) | EditTarget::TimelineChord(_) | EditTarget::TimelineVideoStart(_) | EditTarget::TimelineMarkerSeconds(_) => unreachable!(),
        EditTarget::ArrangementName => {
            if !text.trim().is_empty() {
                // The box ArrAdd / ArrClone just opened names the arrangement they made: their step, not a second one.
                // Still the name Add one... / Clone... gave it ("Arrangement N", or "<name> #2").
                let fresh = s.session.history.newest_done() == Some("Add arrangement")
                    && s.project.arrangement().and_then(|a| a.name.as_deref()).is_none_or(|n| n.starts_with("Arrangement ") || n.ends_with(" #2"));
                if fresh {
                    if let Some(before) = s.project.arrangement().cloned() {
                        arr_mut(s).name = Some(text.trim().to_string());
                        crate::history::extend_newest(s, |cmds| cmds.push(crate::control::Command::Put(Box::new(crate::control::command::Taken::Arrangement(Box::new(before))))));
                    }
                } else {
                    crate::control::edit(s, "Arrangement name", crate::control::command::Region::Arrangement, |s| arr_mut(s).name = Some(text.trim().to_string()));
                }
            }
        }
        EditTarget::Grid(_) | EditTarget::RangeGain(..) | EditTarget::ClipGain(_) | EditTarget::ClipPitch(_) | EditTarget::MidiOutMap(..) | EditTarget::CompoundName(_) | EditTarget::Region(..) | EditTarget::TrackName(_) => unreachable!(),
        EditTarget::MarkerName(i) => {
            if let Some(m) = arr_mut(s).markers.get_mut(i) {
                m.name = text;
            }
        }
        EditTarget::PianoMarkerName(..) | EditTarget::NewPianoMarker(..) => unreachable!(),
        EditTarget::NewMarker(pos) => {
            let name = if text.is_empty() { format!("Marker {}", markers(s).len() + 1) } else { text };
            add_marker(s, TimeMarker::new(pos, &name));
        }
        EditTarget::MarkerBase(n) => {
            let base = if text.is_empty() { "Marker".to_string() } else { text };
            add_every(s, n, &base);
        }
        EditTarget::MarkerTwo(a, b) => {
            // FL's names, two spaces included: "Sec -  start", "Sec -  end" (measured).
            let base = if text.is_empty() { "Marker".to_string() } else { text };
            add_marker(s, TimeMarker::new(a, &format!("{base} -  start")));
            add_marker(s, TimeMarker::new(b, &format!("{base} -  end")));
        }
        EditTarget::Handle(i, h) => crate::clip_handles::commit(s, i, h, &text),
        EditTarget::PointValue(ch, i) => {
            if let Some(v) = parse_value(s, ch, &text) {
                let beat = s.project.automation(ch).and_then(|a| a.points.get(i)).map_or(0.0, |p| p.beat);
                move_point(s, ch, i, beat, v);
            }
        }
        EditTarget::MixerName(_) | EditTarget::MixerSeparatorName(_) | EditTarget::MixerInputDelay(_) | EditTarget::PlaybackDelay(_) | EditTarget::SlotName(..) => unreachable!(),
        EditTarget::MemberName(t, k, id) => crate::container::rename(s, t, k, id, &text),
        EditTarget::TypeIn(t, norm) => crate::typein::accept(s, t, norm, &text),
        // Their own steps too. Settled first: they renumber mixer tracks, which moves channels' mixer tracks, part of
        // the playlist's step since audio tracks (`capture`), so the step above would no longer be empty.
        EditTarget::MixerInsert(n) => {
            crate::history::settle(s);
            s.message = crate::mixer::insert_many(s, n, &text);
        }
        EditTarget::MixerGroup(n) => {
            crate::history::settle(s);
            crate::mixer::create_group(s, n, &text);
        }
        // Above, before the playlist step.
        EditTarget::MixerSubmix(_) => {}
        EditTarget::Chords => s.message = Some(crate::chord_tool::write(s, &text)),
        EditTarget::PatternName(n) => crate::control::edit(s, "Pattern name", crate::control::command::Region::Project, |s| {
            if let Some(p) = s.project.patterns.iter_mut().find(|p| p.number == n) {
                p.name = (!text.is_empty()).then_some(text);
            } else if !text.is_empty() {
                s.project.patterns.push(os_model::Pattern { number: n, name: Some(text), ..Default::default() });
            }
        }),
    }
    s.piano.dirty = true;
}

// ---------------------------------------------------------------------------------------------------------
// Commands

fn target_uses_insert(id: u32, n: u16) -> bool {
    use os_model::target::Target::*;
    match os_model::target::decode(id) {
        MixerVolume(t)
        | MixerPan(t)
        | MixerSeparation(t)
        | MixerEq(t, ..)
        | MixerStrip(t, ..)
        | SlotOn(t, ..)
        | SlotMix(t, ..)
        | SlotParam(t, ..) => t == n,
        MixerSend(t, dst) => t == n || dst == n,
        _ => false,
    }
}

fn clip_used_outside(s: &State, arr_num: u16, rows: &[u16], source: ClipSource) -> bool {
    s.project.arrangements.iter().any(|a| {
        a.clips.iter().any(|c| !(a.number == arr_num && rows.contains(&c.track)) && c.source == source)
            || a.tracks.iter().filter_map(|t| t.frozen.as_deref()).flatten().any(|c| c.source == source)
            || a.timeline.arranger_clips.iter().any(|c| c.source == source)
            || a.timeline.compounds.iter().flat_map(|comp| comp.clips.iter().map(|(_, c)| c)).any(|c| c.source == source)
    })
}

/// Exclusive patterns, channel indices (instruments and audio clip sources; never deletes files on disk),
/// and mixer inserts owned solely by `rows` in the current arrangement.
fn unused_links_for_deleted_rows(s: &State, rows: &[u16]) -> (Vec<u16>, Vec<u16>, Vec<u16>) {
    let Some(arr) = s.project.arrangement() else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let arr_num = arr.number;
    let deleted_clips: Vec<ClipSource> = arr.clips.iter()
        .filter(|c| rows.contains(&c.track))
        .map(|c| c.source)
        .collect();

    let mut channels: Vec<u16> = s.project.instrument_lanes.iter()
        .filter(|v| v.1 == arr_num && rows.contains(&v.2))
        .filter(|v| s.project.channel(v.0).is_some_and(|c| matches!(c.kind, ChannelKind::Plugin | ChannelKind::Sampler)))
        .map(|v| v.0)
        .chain(deleted_clips.iter().filter_map(|src| match *src {
            ClipSource::Channel(ch_idx)
                if s.project.channel(ch_idx).is_some_and(|c| c.kind == ChannelKind::AudioClip) => Some(ch_idx),
            _ => None,
        }))
        .collect();
    channels.sort_unstable();
    channels.dedup();
    channels.retain(|&ch_idx| {
        !s.project.channels.iter().any(|c| c.kind == ChannelKind::Layer && c.layer_children.contains(&ch_idx))
            && !clip_used_outside(s, arr_num, rows, ClipSource::Channel(ch_idx))
            && !s.project.instrument_lanes.iter().any(|v| v.0 == ch_idx && !(v.1 == arr_num && rows.contains(&v.2)))
            && !s.project.automations.iter().any(|a| a.channel == ch_idx)
    });

    let mut patterns: Vec<u16> = deleted_clips.iter()
        .filter_map(|src| match *src {
            ClipSource::Pattern(n) => Some(n),
            ClipSource::Channel(_) => None,
        })
        .collect();
    patterns.sort_unstable();
    patterns.dedup();
    patterns.retain(|&p_num| {
        !clip_used_outside(s, arr_num, rows, ClipSource::Pattern(p_num))
            && !s.project.instrument_lanes.iter().any(|v| v.3 == p_num && !(v.1 == arr_num && rows.contains(&v.2)))
            && s.project.patterns.iter().find(|p| p.number == p_num).is_none_or(|p| p.controls.is_empty())
    });

    loop {
        let pat_before = patterns.len();
        let ch_before = channels.len();
        patterns.retain(|&p_num| {
            s.project.patterns.iter().find(|p| p.number == p_num)
                .is_none_or(|p| p.notes.iter().all(|n| channels.contains(&n.channel)))
        });
        channels.retain(|&ch_idx| {
            !s.project.patterns.iter().any(|p| {
                patterns.binary_search(&p.number).is_err()
                    && p.notes.iter().any(|n| n.channel == ch_idx)
            })
        });
        if patterns.len() == pat_before && channels.len() == ch_before {
            break;
        }
    }

    let ch_rows: Vec<usize> = s.project.channels.iter().enumerate()
        .filter_map(|(r, c)| channels.contains(&c.index).then_some(r))
        .collect();
    if ch_rows.len() >= s.project.channels.len() && !crate::rack::all_automation(&s.project.channels, &ch_rows) {
        channels.clear();
        patterns.retain(|&p_num| {
            s.project.patterns.iter().find(|p| p.number == p_num)
                .is_none_or(|p| p.notes.is_empty())
        });
    }

    let mut inserts: Vec<u16> = rows.iter()
        .filter_map(|&row| track_info(s, row).and_then(|t| t.attached_mixer))
        .chain(channels.iter().filter_map(|&ch_idx| s.project.channel(ch_idx).map(|c| c.mixer_track)))
        .collect();
    inserts.sort_unstable();
    inserts.dedup();
    inserts.retain(|&n| {
        n > 0
            && n <= crate::mixer::inserts(s)
            && !crate::mixer::protected_routes(s, n)
            && !crate::mixer::group_shift_locked(s, n)
            && !s.project.channels.iter().any(|c| !channels.contains(&c.index) && c.mixer_track == n)
            && !s.project.arrangements.iter().any(|a| {
                a.tracks.iter().enumerate().any(|(i, t)| {
                    !(a.number == arr_num && rows.contains(&(i as u16)))
                        && (t.attached_mixer == Some(n) || t.comp == Some(n))
                })
            })
            && !s.project.mixer.iter().any(|m| m.index != n && m.routes.contains(&n))
            && !s.project.peak_links.iter().any(|l| l.source == n || crate::peak_link::mixer_target(l.target) == Some(n))
            && !s.project.automations.iter().flat_map(|a| &a.targets).any(|&id| target_uses_insert(id, n))
    });
    (patterns, channels, inserts)
}

pub(crate) fn delete_playlist_rows(app: &mut App, selected: Option<u16>) -> Option<String> {
    let grid = app.pl_grid();
    let s = &mut app.state;
    if s.rec.recording() || app.audio_rec.is_some() || !s.mixer.recording.live.is_empty() {
        return Some("Finish recording before deleting Playlist tracks".into());
    }
    let count = track_count(s);
    let mut rows: Vec<u16> = selected.map_or_else(|| {
        if crate::attached_mixer::mirror_structure(s) {
            let p = crate::attached_mixer::projection(s);
            p.order[..p.lane_count].to_vec()
        } else { (0..count).collect() }
    }, |t| folder_members(s, t));
    rows.retain(|&r| r < count || crate::attached_mixer::owner(s, r).is_some());
    rows.sort_unstable();
    rows.dedup();
    if rows.is_empty() { return None; }
    if rows.iter().any(|&r| track_info(s, r).is_some_and(|t| t.locked || t.frozen.is_some())) {
        return Some("Unlock or unfreeze the selected tracks before deleting them".into());
    }
    if clips(s).iter().any(|clip| rows.contains(&clip.track) && clip_position_locked(s, clip)) {
        return Some(CLIP_LOCK_MESSAGE.into());
    }
    let (unused_patterns, unused_channels, unused_inserts) = unused_links_for_deleted_rows(s, &rows);
    let attached = crate::attached_mixer::active(s);
    let mirror = crate::attached_mixer::mirror_structure(s);
    let compound = !unused_patterns.is_empty() || !unused_channels.is_empty() || (!unused_inserts.is_empty() && !attached);
    let previous = compound.then(|| app.state.history.begin_sequence());
    if attached {
        if let Some(message) = crate::attached_mixer::delete_lanes(app, &rows) {
            if let Some(previous) = previous {
                let _ = crate::history::take_sequence_snaps(&mut app.state, previous);
            }
            return Some(message);
        }
    } else {
        let s = &mut app.state;
        snapshot_as(s, "Delete Playlist tracks");
        for row in rows.into_iter().rev() { delete_track(s, row); }
    }
    if !unused_patterns.is_empty() {
        crate::patterns::clear_unused(&mut app.state, &unused_patterns);
    }
    if !unused_inserts.is_empty() && !attached {
        if let Err(message) = crate::mixer::delete_with_lanes(app, unused_inserts, Vec::new()) {
            if let Some(previous) = previous {
                crate::history::end_sequence(&mut app.state, previous, "Delete Playlist tracks");
            }
            return Some(message);
        }
    }
    if !unused_channels.is_empty() {
        let rem_rows: Vec<usize> = app.state.project.channels.iter().enumerate()
            .filter_map(|(r, c)| unused_channels.contains(&c.index).then_some(r))
            .collect();
        if !rem_rows.is_empty() {
            if attached && !mirror {
                crate::rack::delete_step_keeping_inserts(app, &rem_rows);
            } else {
                crate::rack::delete_step(app, &rem_rows);
            }
        }
    }
    if let Some(previous) = previous {
        crate::history::end_sequence(&mut app.state, previous, "Delete Playlist tracks");
    }
    let s = &mut app.state;
    s.playlist.track = s.playlist.track.min(track_count(s).saturating_sub(1));
    let limit = grid.map_or(0., |g| (Rows::new(s).scroll_height() - g.h).max(0.));
    s.playlist_scroll.1 = s.playlist_scroll.1.min(limit);
    s.playlist_motion.borrow_mut().clear();
    app.invalidate();
    None
}

/// Run a menu / shortcut command. Returns a status message, if any.
pub fn run(app: &mut App, cmd: Cmd) -> Option<String> {
    if let Cmd::Compound(ref command) = cmd { return compound::run(app, command.clone()); }
    if matches!(cmd, Cmd::MakeUnique | Cmd::ClipUnique(_)) {
        let index = if let Cmd::ClipUnique(index) = cmd { Some(index) } else { app.state.playlist.sel.first().copied() };
        if let Some(index) = index.filter(|&i| clips(&app.state).get(i).is_some_and(|clip| compound::is_collapsed(&app.state, clip))) {
            return compound::run(app, compound::Command::MakeUnique(index));
        }
    }
    if let Cmd::PluginModulation(key,command)=cmd {crate::plugin_modulation::run(app,key,command);return None;}
    if let Cmd::InstrumentIcon(target,icon)=cmd {
        app.state.playlist.popup=None;
        crate::channel_icons::set(&mut app.state,target,icon);
        app.invalidate();
        return None;
    }
    if let Cmd::EditorToolbar(kind, command) = cmd {
        app.state.playlist.popup = None;
        crate::editor_toolbar::run(app, kind, command);
        return None;
    }
    if let Cmd::Visual(command) = cmd { crate::visual_scenes::run(app, command); return None; }
    if let Cmd::Scoring(command) = cmd { return crate::scoring::run(app, command); }
    if let Cmd::HeaderDrop(command)=cmd {app.state.playlist.popup=None;return crate::playlist_tracks::drops::run(app,command);}
    if let Cmd::TrackLink(ref command)=cmd {let result=crate::playlist_links::run(app,command.clone());app.invalidate();return result;}
    if let Cmd::PopupBack(p) = cmd { app.state.playlist.popup = Some(*p); return None; }
    // A root note picked in the Scale highlighting menu keeps the menu where it was (the scale comes next).
    if let Cmd::Piano(c @ crate::piano_tools::NCmd::ScaleRoot(_)) = cmd {
        let at = app.state.playlist.popup.as_ref().map(|p| (p.x, p.y));
        let result = crate::piano_tools::run(app, c);
        if let (Some(p), Some((x, y))) = (app.state.playlist.popup.as_mut(), at) {
            p.x = x;
            p.y = y;
        }
        return result;
    }
    if matches!(&cmd, Cmd::Undo) { app.end_playlist_drag(); }
    let grid = app.pl_grid();
    let was = app.state.playlist.popup.take();
    let structural_edit = matches!(cmd, Cmd::TrackGroup(_) | Cmd::TrackInsert(_) | Cmd::TrackDelete(_) | Cmd::TrackDeleteAll | Cmd::CreateFolder(_))
        || (crate::attached_mixer::active(&app.state) && matches!(cmd, Cmd::TrackUp(_) | Cmd::TrackDown(_) | Cmd::ShiftTracks(_)));
    if structural_edit && (app.state.rec.recording() || app.audio_rec.is_some()) {
        return Some("Finish recording before changing the track layout".into());
    }
    // Check geometry-changing clip commands before opening editors or starting background work.
    let edited_clip = match cmd {
        Cmd::StripSilence(i) | Cmd::TransientSlice(i) | Cmd::Warp(i) | Cmd::ResetPatternStretch(i) => Some(i),
        Cmd::FitLoop(i, action) if !matches!(action, crate::loop_fit::Fit::Detect | crate::loop_fit::Fit::Edges | crate::loop_fit::Fit::Trim) => Some(i),
        _ => None,
    };
    if edited_clip.is_some_and(|i| indices_position_locked(&app.state, &[i])) {
        return Some(CLIP_LOCK_MESSAGE.into());
    }
    // Commands that need the whole app.
    match cmd {
        Cmd::PickerCategory(effect, category) => {
            crate::plugin_picker::set_category(app, effect, category);
            return None;
        }
        Cmd::Picker(hit) => {
            crate::plugin_picker::act(app, hit);
            return None;
        }
        #[cfg(plugin_windows)]
        Cmd::SamplerTrack(command) => return crate::route_picker::run_sampler_track_menu(app, command),
        Cmd::EditArranger(i)=>{if clips(&app.state).get(i).is_some(){app.state.playlist.sel=vec![i];crate::arranger::open_players(app,None,7);}return None;},
        Cmd::ArrangerBand(index, slot) => return crate::arranger::band::from_clip(app, index, slot),
        Cmd::ArrangerFromClip(index, mask) => return crate::arranger::quick::start(app, index, mask),
        Cmd::Arranger(track,mask)=>{crate::arranger::open_players(app,Some(track),mask);return None;},
        Cmd::ExportImportReport=>{crate::import_report::export(app);return None;},
        Cmd::ImportReport=>{crate::import_report::show(app,0);return None;},
        Cmd::ImportOptions=>{crate::import_report::options(app);return None;},
        Cmd::MergeProject=>{crate::project_merge::open(app);return None;},
        Cmd::FindMissingSamples=>{crate::missing::pick_folder(app);return None;},
        Cmd::ApproveSubstitutes=>{crate::import_report::approve(app);return None;},
        Cmd::LocateMissingSample(old)=>{crate::import_report::locate(app,&old);return None;},
        Cmd::BrowseMissingSample(old)=>{crate::import_report::browse(app,&old);return None;},
        Cmd::UseMissingSample(old,path)=>{crate::import_report::relink(app,&old,&path);return None;},

        Cmd::InputBinding(action) => { crate::input_bindings::edit(app, action); return None; }
        Cmd::Score(command) => { crate::notation::run(app, command); return None; }
        Cmd::MenuLayout(action) => {
            crate::menu_layout::act(&mut app.state, action, app.mouse);
            app.invalidate();
            return None;
        }
        Cmd::Browser(b) => return app.browser_cmd(b),
        // A handle's Type in value...: the box where its menu was (spec: ui/playlist-fades-gain.md §2).
        Cmd::Handle(i, crate::clip_handles::HCmd::TypeIn(h)) => {
            let at = was.as_ref().map_or(app.mouse, |p| (p.x, p.y));
            start_edit(&mut app.state, EditTarget::Handle(i, h), at);
            app.invalidate();
            return None;
        }
        Cmd::HardwareSynth(command) => return crate::hardware_synth::run(app, command),
        Cmd::MidiOutEdit(row, lane) => { crate::midi_out_instrument::edit(app, row, lane); return None; }
        Cmd::MidiOutMap(row, command) => { command.run(app, row); return None; }
        Cmd::Plugin(c) => return crate::plugin_menu::run(app, c),
        Cmd::MergeAutomation => return crate::playlist_merge::merge_automation(app),
        Cmd::Project(c) => return crate::project_picker::run(app, c),
        Cmd::Rack(c) => return crate::rack::run(app, c),
        Cmd::Tempo(c) => return crate::tempo_menu::run(app, c),
        Cmd::Mixer(c) => return crate::mixer::run(app, c),
        Cmd::TrackMode(t, crate::track_links::Mode::NewInstrument(i)) => return crate::track_links::new_instrument(app, t, i),
        Cmd::SlotWin(t, c) => {
            let was = std::mem::replace(&mut app.state.selected_mixer, t);
            let m = run(app, *c);
            app.state.selected_mixer = was;
            return m;
        }
        Cmd::Param(c) => return app.params_cmd(c),
        Cmd::EditEvents(tgt, name, v, range) => return app.edit_events(tgt, &name, v, range),
        Cmd::EditEventsWindow(tgt, name, v, range) => return app.edit_events_window(tgt, &name, v, range),
        Cmd::Events(c) => return app.events_cmd(c),
        Cmd::DeletePickerSelection(source) => {
            crate::clip_picker::ask_delete_selection(app, source);
            return None;
        }
        Cmd::Pattern(c) => {
            let m = app.pattern_cmd(c);
            app.invalidate();
            return m;
        }
        Cmd::ClockMode(m) => {
            app.state.clock.mode = m;
            app.state.clock.save();
            app.invalidate();
            return None;
        }
        Cmd::MainMenu(m,i) => {app.state.menu_open=None;app.state.menu_sub=None;app.act(crate::views::menus::pick(m,i));return None;}
        Cmd::Press(action) => { app.act(*action); return None; }
        Cmd::Toolbar(sw) => {
            app.toolbar_switch(sw);
            return None;
        }
        Cmd::Arrange(l) => {
            app.arrange(l);
            return None;
        }
        Cmd::Wallpaper => {
            app.wallpaper_dialog();
            return None;
        }
        Cmd::BackColor(c) => {
            app.set_back_color(c);
            return None;
        }
        Cmd::ToolbarPreset(id) => {
            app.toolbar_preset(id);
            return None;
        }
        Cmd::WorkspaceLayout(command) => { crate::workspace_layout::run(app, command); return None; }
        Cmd::ToolbarSave => {
            app.toolbar_save_as();
            return None;
        }
        Cmd::ToolbarDelete => {
            app.toolbar_delete();
            return None;
        }
        Cmd::ClockBeat(on) => {
            app.state.clock.beat = on;
            app.state.clock.save();
            app.invalidate();
            return None;
        }
        Cmd::TimeSig(den, v) => {
            app.sig_pick(den, v);
            return None;
        }
        // Prepare for performance mode asks first (spec: ui/performance-mode.md §1).
        Cmd::PerfPrepare => {
            app.ask_prepare();
            return None;
        }
        Cmd::PerfMarkerPick(spacing, v) => {
            app.marker_pick(spacing, v);
            return None;
        }
        // Time signature markers ask for their signature (§7a).
        Cmd::AddSignature | Cmd::MarkerSigAt(_) => {
            let pos = if let Cmd::MarkerSigAt(t) = cmd { t } else { app.state.playlist.pos };
            app.open_song_signature(crate::timesig::SongSig::At(pos));
            return None;
        }
        Cmd::MarkerAction(i, TimeMarker::SIGNATURE) => {
            app.open_song_signature(crate::timesig::SongSig::Marker(i));
            return None;
        }
        Cmd::MarkerEveryMenu => {
            let (x, y) = app.mouse;
            app.state.playlist.popup = Some(Popup { x, y, items: every_items(), sub: None, scroll: [0; 2], cascade: Vec::new() });
            app.invalidate();
            return None;
        }
        Cmd::Normalize(i, mode) => {return crate::clip_normalize::open(app,i,mode).err();}
        Cmd::RangeGain(index) => return range_gain::start(app, index),
        Cmd::ClipPitchEdit(index) => {
            clip_pitch::open(&mut app.state, index, app.mouse);
            app.invalidate();
            return None;
        }
        Cmd::ClipGain(index, command) => {
            gain_menu::run(&mut app.state, index, command, app.mouse);
            app.invalidate();
            return None;
        }
        Cmd::MixPrep(i) => { crate::mix_prep::from_playlist(app, i); return None; },
        Cmd::StripSilence(i) => { crate::strip_silence::open(app, i); return None; },
        Cmd::TransientSlice(i) => return transients::open(app, i).err(),
        Cmd::Beatbox(i) => return crate::mouth::open(app, i).err(),
        Cmd::DistributeSlices(i) => return transients::distribute(app, i).err(),
        Cmd::WarpSensitivity(v)=>{crate::warp::command(app,crate::warp::Command::SetSensitivity(v));return None;},
        Cmd::Warp(i)=>{return crate::warp::open(app,i).err();},
        Cmd::VocalAlign(i) => return crate::vocal_align::open(app, i).err(),
        Cmd::TuneToReference(i) => return crate::vocal_align::open_pitch(app, i).err(),
        Cmd::AutoVocal(i) => return crate::mix_assistant::open_auto_vocal(app, i).err(),
        Cmd::Energy => { crate::energy::open(app); return None; }
        Cmd::HowItWas => { crate::how_it_was::open(app); return None; }
        Cmd::WhatNow => { crate::what_now::open(app); return None; }
        Cmd::HowMade => { crate::how_made::open(app); return None; }
        Cmd::PeakLink(c)=>{if let crate::peak_link::Command::Open(t,v)=c {let(x,y)=app.mouse;app.state.playlist.popup=Some(crate::peak_link::popup(&app.state,t,v,x,y));}else{crate::peak_link::run(&mut app.state,c);}app.invalidate();return None;},
        // The key marker list opens as a menu of its own; a root note keeps it open where it was, as in FL.
        Cmd::KeyMarkerMenu | Cmd::KeyRoot(_) => {
            if let Cmd::KeyRoot(r) = cmd {
                app.state.playlist.key_root = r % 12;
            }
            let (x, y) = match (&was, cmd) {
                (Some(p), Cmd::KeyRoot(_)) if p.sub.is_none() => (p.x, p.y),
                _ => app.mouse,
            };
            app.state.playlist.popup = Some(Popup { x, y, items: key_items(&app.state), sub: None, scroll: [0; 2], cascade: Vec::new() });
            app.invalidate();
            return None;
        }
        Cmd::Remote(c) => {
            app.remote_cmd(c);
            return None;
        }
        Cmd::MidiExt(d) => return app.set_ext_sync(d),
        Cmd::Controller(device, mode) => {
            app.midi_release_all();
            app.midi_play.surface_banks.remove(&device);
            app.midi_play.surface_touched.remove(device.as_str());
            app.midi_play.launchkey_encoder_mode.remove(device.as_str());
            app.midi_play.surface_frame_at = None;
            crate::controller::set_mode(&device, mode);
            app.invalidate();
            return Some("Controller mode saved for this input. Use the matching mode on your hardware.".into());
        }
        Cmd::Reset(c) => {
            app.reset_control(c);
            return None;
        }
        Cmd::ResetPatternStretch(i)=>{
            if clips(&app.state).get(i).is_some_and(|c|matches!(c.source,ClipSource::Pattern(_)) && c.pattern_rate()!=1.) {
                snapshot_as(&mut app.state,"Reset pattern stretch");
                let c=&mut arr_mut(&mut app.state).clips[i];c.length=(f64::from(c.length)*c.pattern_rate()).round().max(1.) as u32;c.pattern_speed=1.;app.state.piano.dirty=true;
            }
            app.invalidate();return None;
        },
        Cmd::Mpe(c)=>{crate::mpe::command(app,c);return None;},
        Cmd::PitchDraw(c) => {crate::piano_pitch::command_run(app,c);return None;},
        Cmd::ClipSignal(i, mode) => {return crate::signal_tools::start(app,i,mode).err();},
        Cmd::ClipEffects(i)=>{let result=crate::clip_effects::open(app,i).err();app.invalidate();return result;},
        Cmd::FillGaps(i)=>{let result=audio_tools::fill(&mut app.state,i);app.invalidate();return result;},
        Cmd::CheckAudio=>{let result=audio_tools::check(app);app.invalidate();return result;},
        Cmd::ClipStyle(i,style)=>{let result=crate::clip_styles::apply(app,i,style).err();app.invalidate();return result;},
        Cmd::MarkerProfile(mode)=>{crate::marker_profiles::open(app,mode);return None;},
        Cmd::TypeTempo => {
            let at = (app.mouse.0.min((app.state.screen.0 - 240.).max(0.)), app.mouse.1);
            start_edit(&mut app.state, EditTarget::Tempo, at);
            if let Some(e) = &mut app.state.playlist.edit { e.sel = true; }
            app.invalidate();
            return None;
        }
        Cmd::TypeIn(t) => {
            let at = app.mouse;
            crate::typein::open(&mut app.state, t, at);
            app.invalidate();
            return None;
        }
        Cmd::Preset(c) => return crate::presets::run(app, c),
        Cmd::TypingLayout(change) => {
            if let crate::typing_layout::Change::Octave(o) = change { crate::typing_layout::set_octave(app, o); }
            else { app.typing_layout.set(change); app.invalidate(); }
            return None;
        },
        Cmd::Harmony(c) => {crate::harmony::run(app,c);return None;},
        Cmd::Piano(c) => {
            let m = crate::piano_tools::run(app, c);
            app.invalidate();
            return m;
        }
        Cmd::Arp(c) => {
            app.arp_command(c);
            return None;
        }
        Cmd::OpenTapper => {
            app.open_tempo_tapper();
            return None;
        }
        Cmd::OpenRecent(n) => {
            app.open_recent(n);
            return None;
        }
        Cmd::Web(url) => {
            app.open_web(url);
            return None;
        }
        Cmd::MidiImport(piano) => {
            app.import_midi_dialog(piano);
            return None;
        }
        Cmd::MidiExport(piano) => {
            app.export_midi_dialog(piano);
            return None;
        }
        Cmd::FlamPreset(p) => {
            app.flam_preset(p);
            return None;
        }
        Cmd::Limit(c) => {
            crate::piano_dlg::limit_cmd(&mut app.state, c);
            app.invalidate();
            return None;
        }
        Cmd::Claw(c) => {
            crate::piano_dlg::claw_cmd(&mut app.state, c);
            app.invalidate();
            return None;
        }
        Cmd::LfoShape(w) => {
            crate::piano_dlg::lfo_shape(&mut app.state, w);
            app.invalidate();
            return None;
        }
        Cmd::Quant(c) => {
            app.quant_command(c);
            return None;
        }
        Cmd::ChopPattern(p) => {
            app.chop_command(p);
            return None;
        }
        Cmd::Misc(row, m, v) => {
            crate::misc::set(app, row, m, v);
            return None;
        }
        Cmd::MidiRouting(c)=>{crate::midi_routing::run(app,c);return None;}
        Cmd::PluginMidi(key, output, port) => {
            crate::plugin_midi::set(app, key, output, port);
            return None;
        }
        Cmd::PluginMenu(key, id, pick) => {
            app.plugin_menu_pick(key, id, pick);
            return None;
        }
        Cmd::Audio(a) => {
            app.set_audio(a);
            return None;
        }
        Cmd::Cpu(c) => return app.cpu_cmd(c),
        Cmd::Pref(c, i) => return app.pref_choose(c, i),
        Cmd::Genre(g) => return app.set_genre(g),
        Cmd::Theme(c) => return app.theme_cmd(c),
        Cmd::Template(t) => return app.set_template(&t),
        Cmd::NewTemplate(t) => {
            app.pick_new_template(&t);
            return None;
        }
        Cmd::Messages(p) => {
            app.invalidate();
            return Some(crate::messages::pick(p));
        }
        Cmd::DataFolder(c) => return app.data_folder_cmd(c),
        Cmd::Record(o) => {
            use crate::record::Opt;
            if matches!(o,Opt::Notes|Opt::Automation|Opt::Audio) {
                o.toggle();
                crate::settings_file::set_flag("rec_filter_explicit",true);
                if ![Opt::Notes,Opt::Automation,Opt::Audio].iter().any(|o|o.on()) {
                    crate::mixer_recording::flag(Opt::Notes,true);crate::settings_file::set_flag("rec_filter_explicit",false);
                }
                crate::mixer_recording::flag(Opt::Smart,true);
            } else {
                app.toggle_record_option(o);
            }
            app.invalidate();
            return None;
        }
        Cmd::OneClick(input, editor) => {
            app.one_click_start(input, editor);
            return None;
        }
        Cmd::OneClickEditor => {
            app.one_click_editor_prompt();
            return None;
        }
        Cmd::Rec(c) => return app.rec_cmd(c),
        Cmd::RecPrecountBars(bars) => {
            crate::record::set_precount_bars(bars);
            app.invalidate();
            return None;
        }
        Cmd::MetronomeSound(sound) => {
            crate::metronome::set_sound(sound);
            app.invalidate();
            return Some(format!("Metronome sound: {}", sound.label()));
        }
        Cmd::AuditionRoute(source, track) => {
            source.select(app, track);
            return None;
        }
        Cmd::MetronomeVolume(db) => {
            crate::metronome::set_volume(db);
            app.invalidate();
            return Some(format!("Metronome volume: {}", os_engine::metronome::volume_label(db)));
        }
        Cmd::Bar(beats, steps) => return app.set_bar(beats, steps),
        Cmd::TimeMode(signature) => return app.set_time_mode(signature),
        Cmd::Timebase(ppq) => return app.set_timebase(ppq),
        Cmd::PanningLaw(law) => return app.set_panning_law(law),
        Cmd::ContinuousScrolling => {
            let on = crate::autoscroll::toggle_continuous();
            app.invalidate();
            return Some(if on { "Continuous scrolling on" } else { "Continuous scrolling off" }.into());
        }
        Cmd::Detach(w, on) => {
            app.set_detached(w, on);
            return None;
        }
        #[cfg(plugin_windows)]
        Cmd::WaveSize(row,pct)=>{
            #[cfg(windows)]
            if app.plugins.hosted.get(&row).is_some_and(|h|h.name=="ML Wave"){
                crate::prefs::set_text("wave_editor_percent",&pct.to_string());
                if let Some(info)=crate::app::channel_info(&app.state.project,row){
                    app.editors.close_window(&mut app.state.session.plugins,row);if let Err(error)=app.editors.open_window(&mut app.state.session.plugins,row,info){return Some(error);}
                }
            }
            #[cfg(any(target_os="linux",target_os="macos"))]
            if app.plugins.hosted.get(&row).is_some_and(|h|h.name=="ML Wave"){
                crate::prefs::set_text("wave_editor_percent",&pct.to_string());
                #[cfg(target_os="linux")]
                if let Some(info)=crate::app::channel_info(&app.state.project,row){
                    app.editors.close_window(&mut app.state.session.plugins,row);if let Err(error)=app.editors.open_window(&mut app.state.session.plugins,row,info){return Some(error);}
                }
                #[cfg(target_os="macos")]
                if let Some(w)=app.editors.editors.get(&row).and_then(|h|h.window.as_ref()){w.set_editor_zoom(crate::plugins::wave_zoom());}
            }
            let _=(row,pct);
            return None;
        }
        Cmd::PluginDetach(row, on) => {
            app.editors.set_detached(&mut app.state.session.plugins, row, on);
            app.state.raise(crate::app::Win::Hosted(row));
            app.invalidate();
            return None;
        }
        Cmd::RenderTrack(t, mode) => {
            app.render_track(t, mode);
            return None;
        }
        Cmd::UnfreezeTrack(t) => { return Some(crate::track_render::unfreeze(&mut app.state,t)); }
        Cmd::SetIcon(key, icon) => {
            set_icon(&mut app.state, key, icon);
            app.invalidate();
            return None;
        }
        Cmd::ChannelState(c) => {
            let m = crate::channel_states::run(app, c);
            app.invalidate();
            return m;
        }
        Cmd::PluginCpu(key, smart) => {
            flip_plugin_cpu(&mut app.state, key, smart);
            app.invalidate();
            return None;
        }
        Cmd::Consolidate => return Some(consolidate(app)),
        Cmd::MasterBounce => return Some(master_bounce(app)),
        Cmd::SendToChop(i) => {
            let message = send_to_chop::send(app, i).unwrap_or_else(|err| format!("ML Chop: {err}"));
            app.invalidate();
            return Some(message);
        }
        Cmd::ExportTracks => {
            let m = export_tracks(app);
            app.invalidate();
            return Some(m);
        }
        Cmd::ExportStems => {
            app.open_stems_export();
            return None;
        }
        Cmd::ExportMinusTrack(t) => {
            app.open_minus_export(t);
            return None;
        }
        Cmd::QuantizeStarts => {
            let m = quantize_starts(&mut app.state);
            app.invalidate();
            return Some(m);
        }
        Cmd::PointValue(ch, i) => {
            let at = app.mouse;
            start_edit(&mut app.state, EditTarget::PointValue(ch, i), at);
            app.invalidate();
            return None;
        }
        Cmd::ClipRoute(i) => {
            if let Some(row) = clip_route_row(&app.state, i) {
                crate::route_picker::open(app, row);
            }
            return None;
        }
        Cmd::SendToMixer(of, from) => {
            if let Some(why) = crate::send_to_mixer::refused(&app.state, of) {
                return Some(why.into());
            }
            return crate::control::edit_app(app, crate::send_to_mixer::NAME, crate::control::command::Region::Project,
                |app| crate::send_to_mixer::send(&mut app.state, of, from));
        }
        Cmd::ClipUnique(_) => {if let Err(e)=crate::ara::store(app){return Some(e);}},
        Cmd::CleanupAudio(i)=>{crate::clip_cleanup::request(app,i);return None;},
        Cmd::TeslaTool(i,tool)=>{crate::clip_cleanup::request_tool(app,i,tool);return None;},
        Cmd::AraMenu(i) => return crate::ara::menu(app,i),
        Cmd::AraChoose(i,k) => return crate::ara::choose(app,i,k),
        Cmd::AraRemove(i) => return crate::ara::remove(app,i),
        Cmd::AraScan => {app.start_scan(crate::plugin_db::Mode::All);return Some("Scanning plugins; reopen Edit with ARA when the scan finishes".into());},
        Cmd::SeparateStems(i) => { crate::stem_separation::request(app, i); return None; }
        Cmd::ExtractMidi(i) => { crate::midi_extraction::request(app, i); return None; }
        Cmd::StemMidiMode(row, mode) => {
            let msg = crate::midi_extraction::set_audition(&mut app.state, row, mode);
            app.invalidate();
            return msg;
        }
        Cmd::FitLoop(i, cmd) => return crate::loop_fit::run(app, i, cmd),
        Cmd::Transpose(semitones) => return transpose::run(app, semitones),
        Cmd::ClipPreview(i) => {
            if let Some(c) = clips(&app.state).get(i).cloned() {
                app.preview_clip(&c);
            }
            return None;
        }
        Cmd::Pick(c, ch) => {
            let m = pick(app, c, ch);
            app.invalidate();
            return m;
        }
        _ => {}
    }
    let s = &mut app.state;
    let grid_w = grid.map_or(1400.0, |g| g.w);
    let grid_wh = grid.map_or((1400.0, 800.0), |g| (g.w, g.h));
    let msg = match cmd {
        Cmd::Scoring(_) | Cmd::Visual(_) | Cmd::Transpose(_) | Cmd::EditorToolbar(..) => unreachable!(),
        Cmd::CompTrack(t) => Some(crate::comping::enable(s, t)),
        Cmd::CompUse(i, range) => Some(crate::comping::choose(s, i, range)),
        Cmd::CompUnpack(t) => Some(crate::comping::unpack(s, t)),
        Cmd::CompCrossfade(ms) => Some(crate::comping::set_crossfade_ms(ms)),
        Cmd::Control(c) => { crate::playlist_controls::run(s, c); None }
        Cmd::TogglePicker => {s.playlist.picker_visible=!s.playlist.picker_visible;crate::settings_file::set_flag("playlist_picker",s.playlist.picker_visible);None}
        Cmd::ChooseSource(src) => {
            crate::rack::focus_source(s,src);
            pick_source(s, src);
            // A source chosen from the menu draws whole: no clicked clip's slice or length carries over (ML Studio).
            s.playlist.brush = None;
            s.playlist.brush_whole = false;
            s.playlist.picker = source_kind(s, src);
            crate::playlist_tools::select(s, PlTool::Paint);
            None
        }
        #[cfg(plugin_windows)]
        Cmd::SamplerTrack(_) => None,
        Cmd::HeaderDrop(_) | Cmd::InputBinding(_) | Cmd::MenuLayout(_) | Cmd::MainMenu(..) | Cmd::PopupBack(_) | Cmd::TypingLayout(_) | Cmd::Harmony(_) | Cmd::Nothing | Cmd::Pick(..) | Cmd::PickerCategory(..) | Cmd::Picker(_) | Cmd::DeletePickerSelection(_) | Cmd::Browser(_) | Cmd::Plugin(_) | Cmd::HardwareSynth(_) | Cmd::Project(_) | Cmd::Rack(_) | Cmd::Tempo(_) | Cmd::Mixer(_) | Cmd::Param(_) | Cmd::Preset(_) | Cmd::Misc(..) | Cmd::MidiRouting(..) | Cmd::PluginMidi(..) | Cmd::PluginMenu(..) | Cmd::PluginDetach(..) | Cmd::WaveSize(..) | Cmd::Piano(_) | Cmd::MidiOutEdit(..) | Cmd::MidiOutMap(..) | Cmd::Audio(_) | Cmd::Cpu(_) | Cmd::MetronomeSound(_) | Cmd::MetronomeVolume(_) | Cmd::AuditionRoute(..) | Cmd::Record(_) | Cmd::RecPrecountBars(_) | Cmd::OneClick(..) | Cmd::OneClickEditor | Cmd::Rec(_) | Cmd::ContinuousScrolling | Cmd::Pattern(_) | Cmd::ClockMode(_) | Cmd::ClockBeat(_) | Cmd::Toolbar(_) | Cmd::ToolbarPreset(_) | Cmd::WorkspaceLayout(_) | Cmd::ToolbarSave | Cmd::ToolbarDelete | Cmd::TimeSig(..) | Cmd::AddSignature | Cmd::MarkerSigAt(_) | Cmd::MarkerEveryMenu | Cmd::Bar(..) | Cmd::PanningLaw(_) | Cmd::TimeMode(_) | Cmd::Timebase(_) => None,
        Cmd::NotYet(name) => Some(format!("{name}: not available yet")),
        Cmd::Tool(t) => {
            crate::playlist_tools::select(s, t);
            Some(studio_tool_labels(s.playlist.tool.hint(), s.logic_keys()))
        }
        Cmd::Snap(p) => {
            s.playlist.snap = p;
            crate::snap::save(s);
            Some(format!("Snap: {}", p.label()))
        }
        Cmd::ClipSnapAnimation => {
            crate::playlist_motion::toggle(s);
            app.damage_win(crate::app::Win::Playlist);
            None
        }
        Cmd::AbsoluteTrimSnap => {
            crate::workspace_visibility::toggle(ABSOLUTE_TRIM_SNAP);
            None
        }
        Cmd::Grid(control)=>control.run(s,app.mouse),
        Cmd::Region(command)=>return regions::run(app,command),
        Cmd::GlobalSnap(sn) => Some(crate::snap::set(s, sn)),
        Cmd::Undo => crate::history::ctrl_z(s),
        Cmd::Copy => {
            copy(s);
            None
        }
        Cmd::Cut => {
            let sel = with_groups(s, s.playlist.sel.clone());
            if indices_position_locked(s, &sel) { return Some(CLIP_LOCK_MESSAGE.into()); }
            crate::control_ui::settle_ids(s);
            snapshot(s);
            let cs: Vec<Clip> = sel.iter().filter_map(|&i| clips(s).get(i).cloned()).collect();
            s.playlist.clipboard_sources = source_ids(s, &cs);
            s.playlist.clipboard = cs;
            delete(s, sel);
            None
        }
        Cmd::Paste => {
            s.playlist.rename_focus=RenameFocus::Clips;
            if crate::attached_mixer::active(s) && s.playlist.clipboard.is_empty() {
                let row = s.playlist.track;
                if track_info(s, row).is_some_and(|t| t.locked || t.frozen.is_some() || t.folder)
                    || Rows::new(s).strip(row)
                {
                    return Some("Choose an editable Playlist track before pasting".into());
                }
                if let Err(message) = crate::clip_effects::check_placements(s, [source(s)]) {
                    return Some(message.into());
                }
                snapshot_placement(s, "Place selected clip", [source(s)]);
                let clip = new_placement(s, row, s.playlist.pos);
                let index = push_placement(s, clip, true);
                extend_linked_automation(s, [index]);
                s.playlist.sel = vec![index];
            } else {
                paste(s);
            }
            None
        }
        Cmd::Duplicate => {
            if s.playlist.sel.is_empty() {
                return Some(SELECT_CLIP_FIRST.into());
            }
            duplicate(s);
            None
        }
        Cmd::Delete => {
            if indices_position_locked(s, &s.playlist.sel) { return Some(CLIP_LOCK_MESSAGE.into()); }
            snapshot(s);
            let sel = s.playlist.sel.clone();
            let single = (sel.len() == 1).then(|| clips(s).get(sel[0]).map(|c| (c.track, c.position))).flatten();
            let before_len = clips(s).len();
            delete(s, sel);
            if let Some((track, pos)) = single
                && clips(s).len() + 1 == before_len
            {
                let next = clips(s).iter().enumerate()
                    .filter(|(_, c)| c.track == track && c.position >= pos)
                    .min_by_key(|(i, c)| (c.position, *i))
                    .map(|(i, _)| i);
                let pick = next.or_else(|| {
                    clips(s).iter().enumerate()
                        .filter(|(_, c)| c.track == track && c.position < pos)
                        .max_by_key(|(i, c)| (c.position, *i))
                        .map(|(i, _)| i)
                });
                if let Some(i) = pick {
                    s.playlist.sel = vec![i];
                }
                s.playlist.last_clip = None;
            }
            None
        }
        Cmd::ShiftTime(d) => {
            if s.playlist.sel.is_empty() {
                return Some(SELECT_CLIP_FIRST.into());
            }
            let idx = targets(s);
            if indices_position_locked(s, &idx) { return Some(CLIP_LOCK_MESSAGE.into()); }
            snapshot(s);
            let min = idx.iter().filter_map(|&i| clips(s).get(i)).map(|c| c.position).min().unwrap_or(0);
            let dt=grid.map_or_else(||i64::from(ppq(s))*i64::from(d),|rect|{
                let g=PGeom::new(s,rect);
                let sn=grid_snap(s);
                g.detail(sn,g.meter_at(min).0).map_or_else(||i64::from(g.snap_unit(sn,min))*i64::from(d),
                    |grid|grid.nudge(min,d<0,s.global_snap.absolute))
            }).max(-i64::from(min));
            let arr = arr_mut(s);
            for &i in &idx {
                if let Some(c) = arr.clips.get_mut(i) {
                    c.position = (i64::from(c.position) + dt) as u32;
                }
            }
            s.piano.dirty = true;
            None
        }
        Cmd::ShiftTracks(d) => {
            if indices_position_locked(s, &s.playlist.sel) { return Some(CLIP_LOCK_MESSAGE.into()); }
            if crate::attached_mixer::active(s) && s.playlist.sel.is_empty() {
                let row = s.playlist.track;
                if let Some(to) = crate::attached_mixer::adjacent_lane(s, row, d) {
                    crate::attached_mixer::move_lane(s, row, to);
                }
            } else if s.playlist.sel.is_empty() {
                return Some(SELECT_CLIP_FIRST.into());
            } else {
                let sources: Vec<_> = s.playlist.sel.iter().filter_map(|&i| clips(s).get(i).map(|c| c.source)).collect();
                snapshot_placement(s, "Playlist edit", sources);
                shift_tracks(s, d);
            }
            None
        }
        Cmd::Mute(on) => {
            if s.playlist.sel.is_empty() {
                return Some(SELECT_CLIP_FIRST.into());
            }
            snapshot(s);
            let idx = targets(s);
            let arr = arr_mut(s);
            for i in idx {
                if let Some(c) = arr.clips.get_mut(i) {
                    c.muted = on;
                }
            }
            s.piano.dirty = true;
            None
        }
        Cmd::MakeUnique => {
            let sel = s.playlist.sel.clone();
            let lives: Vec<_> = sel.iter().map(|&i| (i, live_sampler_state(&app.state.session.plugins, &app.state, i))).collect();
            snapshot_unique(&mut app.state);
            let mut made = Vec::new();
            for (i, live) in lives {
                if let Some(new_id) = make_unique(&mut app.state, i) {
                    if let Some(st) = live
                        && let Some(ch) = app.state.project.channels.iter_mut().find(|c| c.index == new_id)
                    {
                        crate::plugins::store_sampler(ch, &st);
                    }
                    made.push(new_id);
                }
            }
            if made.is_empty() { Some("Make Unique: select an audio or pattern clip".into()) } else { None }
        }
        Cmd::InsertSpace => {
            insert_space(s);
            None
        }
        Cmd::GroupClips => {
            snapshot(s);
            match group_clips(s) {
                0 => {
                    crate::history::unrecord(s);
                    Some("Group: select two or more clips first".into())
                }
                n => Some(format!("Grouped {n} clips")),
            }
        }
        Cmd::UngroupClips => {
            snapshot(s);
            match ungroup_clips(s) {
                0 => {
                    crate::history::unrecord(s);
                    Some("Ungroup: no grouped clip is selected".into())
                }
                n => Some(format!("Ungrouped {n} clips")),
            }
        }
        Cmd::CycleSnap => {
            s.playlist.snap = next_snap(s.playlist.snap);
            crate::snap::save(s);
            Some(format!("Snap: {}", s.playlist.snap.label()))
        }
        Cmd::DeleteSpace => {
            if s.project.playlist_loop.is_none_or(|(a,b)| a >= b) {
                return Some("Delete space: make a time selection first (right-drag the ruler)".into());
            }
            delete_space(s);
            None
        }
        Cmd::EditArranger(_) | Cmd::Arranger(..) | Cmd::ArrangerFromClip(..) | Cmd::ArrangerBand(..) | Cmd::ImportReport | Cmd::ExportImportReport | Cmd::ImportOptions | Cmd::MergeProject | Cmd::FindMissingSamples | Cmd::ApproveSubstitutes | Cmd::LocateMissingSample(_) | Cmd::BrowseMissingSample(_) | Cmd::UseMissingSample(..) |
        Cmd::WarpSensitivity(_) | Cmd::StripSilence(_) | Cmd::TransientSlice(_) | Cmd::Beatbox(_) | Cmd::Energy | Cmd::HowItWas | Cmd::WhatNow | Cmd::HowMade | Cmd::DistributeSlices(_) | Cmd::MixPrep(_) | Cmd::Normalize(..) | Cmd::RangeGain(_) | Cmd::ClipGain(..) | Cmd::ClipPitchEdit(_) | Cmd::Compound(_) | Cmd::Warp(_) | Cmd::VocalAlign(_) | Cmd::TuneToReference(_) | Cmd::AutoVocal(_) | Cmd::RenderTrack(..) | Cmd::UnfreezeTrack(_) | Cmd::Consolidate | Cmd::MasterBounce | Cmd::SendToChop(_) | Cmd::ExportTracks | Cmd::QuantizeStarts | Cmd::PointValue(..) | Cmd::ClipRoute(_) | Cmd::ClipPreview(_) | Cmd::SeparateStems(_) | Cmd::ExtractMidi(_) | Cmd::AraMenu(_) | Cmd::AraChoose(..) | Cmd::AraRemove(_) | Cmd::AraScan | Cmd::FitLoop(..) | Cmd::TypeIn(_) | Cmd::TypeTempo | Cmd::Mpe(_) | Cmd::PitchDraw(_) | Cmd::ClipEffects(_) | Cmd::ClipStyle(..) | Cmd::FillGaps(_) | Cmd::CheckAudio | Cmd::MarkerProfile(_) | Cmd::ResetPatternStretch(_) | Cmd::Reset(_) | Cmd::Remote(_) | Cmd::PeakLink(_) | Cmd::MidiExt(_) | Cmd::Controller(..) => None,
        Cmd::StretchMode => {
            s.playlist.stretch = !s.playlist.stretch;
            if s.playlist.stretch { crate::playlist_tools::select(s, PlTool::Paint); }
            Some(if s.playlist.stretch { "Stretch mode on: resizing an audio clip stretches it".into() } else { "Stretch mode off".into() })
        }
        Cmd::SelectAll => {
            s.playlist.rename_focus=RenameFocus::Clips;
            s.playlist.sel = (0..clips(s).len()).collect();
            None
        }
        Cmd::Deselect => {
            s.playlist.sel.clear();
            s.project.playlist_loop = None;
            None
        }
        Cmd::InvertSelection => {
            let sel = s.playlist.sel.clone();
            s.playlist.sel = (0..clips(s).len()).filter(|i| !sel.contains(i)).collect();
            None
        }
        Cmd::SelectMuted => {
            s.playlist.sel = clips(s).iter().enumerate().filter(|(_, c)| c.muted).map(|(i, _)| i).collect();
            None
        }
        Cmd::SelectSource => {
            let src = source(s);
            s.playlist.sel = clips(s).iter().enumerate().filter(|(_, c)| c.source == src).map(|(i, _)| i).collect();
            None
        }
        Cmd::SelectTime => {
            let idx = targets(s);
            let a = idx.iter().filter_map(|&i| clips(s).get(i)).map(|c| c.position).min();
            let b = idx.iter().filter_map(|&i| clips(s).get(i)).map(Clip::end).max();
            s.project.playlist_loop = a.zip(b);
            None
        }
        Cmd::WaveColors(mode) => { mode.save(); None }
        Cmd::WaveDetail(level) => {
            let center=(s.playlist_scroll.0+grid_w/2.)/s.playlist_bar_w;
            crate::prefs::set_text("playlist_wave_detail",&level.min(2).to_string());
            s.playlist_bar_w=s.playlist_bar_w.min(zoom_limit(s));
            s.playlist_scroll.0=(center*s.playlist_bar_w-grid_w/2.).max(0.);
            None
        }
        Cmd::ZoomIn | Cmd::ZoomOut => {
            let k = if cmd == Cmd::ZoomIn { 1.25 } else { 0.8 };
            let center = (s.playlist_scroll.0 + grid_w / 2.0) / s.playlist_bar_w;
            s.playlist_bar_w = (s.playlist_bar_w * k).clamp(4.0, zoom_limit(s));
            s.playlist_scroll.0 = (center * s.playlist_bar_w - grid_w / 2.0).max(0.0);
            None
        }
        Cmd::ZoomAll => {
            let idx: Vec<usize> = (0..clips(s).len()).collect();
            zoom_on(s, grid_wh, &idx);
            None
        }
        Cmd::ZoomSelection => {
            let idx = targets(s);
            zoom_on(s, grid_wh, &idx);
            None
        }
        Cmd::AddMarker | Cmd::MarkerAddAt(_) => {
            let pos = if let Cmd::MarkerAddAt(t) = cmd { t } else { s.playlist.pos };
            let at = grid.map_or((600.0, 200.0), |g| (PGeom::new(s, g).x_of(pos as f32), g.y));
            start_edit(s, EditTarget::NewMarker(pos), at);
            None
        }
        Cmd::AddAutoMarker => {
            snapshot(s);
            let pos = s.playlist.pos;
            add_marker(s, TimeMarker::new(pos, "Auto"));
            None
        }
        Cmd::AddJumpMarker => {
            // A Marker skip at the song position and its goal one bar later, both named with one space (§7a).
            snapshot(s);
            let (pos, bar) = (s.playlist.pos, bar(s));
            add_marker(s, TimeMarker { kind: TimeMarker::SKIP, ..TimeMarker::new(pos, " ") });
            add_marker(s, TimeMarker::new(pos + bar, " "));
            None
        }
        Cmd::MarkerEvery(n) => {
            let at = grid.map_or((600.0, 200.0), |g| (g.x + 40.0, g.y));
            start_edit(s, EditTarget::MarkerBase(n), at);
            None
        }
        Cmd::AddTwoMarkers => {
            let (a, b) = s.project.playlist_loop?;
            let at = grid.map_or((600.0, 200.0), |g| (PGeom::new(s, g).x_of(a as f32), g.y));
            start_edit(s, EditTarget::MarkerTwo(a, b), at);
            None
        }
        Cmd::AddKeyMarker(k) => {
            // At the song position (measured: with it at bar 5, and at a time selection's start, which the song
            // position follows), named after the root and scale; one undo step.
            snapshot(s);
            s.playlist.key_scale = k;
            let pos = s.playlist.pos;
            add_marker(s, TimeMarker::key(pos, s.playlist.key_root, k));
            None
        }
        Cmd::PlaceLoop | Cmd::PlaceLoopAt(_) => {
            let pos = if let Cmd::PlaceLoopAt(t) = cmd { t } else { s.project.playlist_loop.map_or(0, |(a, _)| a) };
            snapshot(s);
            place_loop(s, pos);
            None
        }
        Cmd::DeleteMarkers | Cmd::ToMarkerLoop => {
            // The markers in the time selection (its start included, its end not); all of them without one.
            let range = s.project.playlist_loop;
            let inside = |m: &TimeMarker| range.is_none_or(|(a, b)| m.position >= a && m.position < b);
            if !markers(s).iter().any(inside) {
                return None;
            }
            snapshot(s);
            let arr = arr_mut(s);
            if cmd == Cmd::DeleteMarkers {
                arr.markers.retain(|m| !inside(m));
            } else {
                arr.markers.iter_mut().filter(|m| inside(m)).for_each(|m| m.kind = TimeMarker::MARKER_LOOP);
            }
            s.piano.dirty = true;
            None
        }
        Cmd::MoveContent(i, right) => {
            snapshot(s);
            if !move_content(s, i, right) {
                crate::history::unrecord(s);
            }
            None
        }
        Cmd::MarkerAction(i, kind) => {
            if markers(s).get(i).is_some_and(|m| m.kind != kind) {
                snapshot(s);
                let tick = markers(s)[i].song_tick(&s.project.tempo_map(s.tempo));
                let m = &mut arr_mut(s).markers[i];
                m.kind = kind;
                if kind != TimeMarker::PLAIN { m.linear_us = None; m.position = tick; sort_markers(s); }
                s.piano.dirty = true;
            }
            None
        }
        Cmd::DeleteMarker(i) => {
            snapshot(s);
            let arr = arr_mut(s);
            if i < arr.markers.len() {
                arr.markers.remove(i);
            }
            s.piano.dirty = true;
            None
        }
        Cmd::MarkerColor(i,color) => {
            if markers(s).get(i).is_some(){snapshot_as(s,"Marker color");arr_mut(s).markers[i].color=color;s.piano.dirty=true;}
            None
        },
        Cmd::RenameMarker(i) => {
            let at = grid.zip(markers(s).get(i)).map_or((600.0, 200.0), |(g, m)| (PGeom::new(s, g).x64(crate::scoring::marker_x(s, m)) as f32, g.y - crate::scoring::height(s) - regions::height(s) - MARKER_H));
            start_edit(s, EditTarget::MarkerName(i), at);
            None
        }
        Cmd::ClipMute(i) => {
            snapshot(s);
            if let Some(c) = arr_mut(s).clips.get_mut(i) {
                c.muted = !c.muted;
            }
            s.piano.dirty = true;
            None
        }
        Cmd::ClipPositionLock(i) => {
            let locked = !clip_position_locked(s, clips(s).get(i)?);
            let indices = compound::linked_selection(s, vec![i]);
            snapshot_as(s, if locked { "Lock clip position" } else { "Unlock clip position" });
            let arr = arr_mut(s);
            for index in indices {
                arr.clips[index].position_locked = locked;
            }
            None
        }
        Cmd::ClipDelete(i) => {
            if indices_position_locked(s, &[i]) { return Some(CLIP_LOCK_MESSAGE.into()); }
            snapshot(s);
            delete(s, vec![i]);
            None
        }
        Cmd::ClipUnique(i) if clips(s).get(i).is_some_and(|c| source_kind(s, c.source) == PickKind::Audio) => {
            let live = live_sampler_state(&app.state.session.plugins, &app.state, i);
            let msg = make_unique_audio(&mut app.state, i);
            if let Some(st) = live
                && let Some(ClipSource::Channel(new_id)) = clips(&app.state).get(i).map(|c| c.source)
                && let Some(ch) = app.state.project.channels.iter_mut().find(|c| c.index == new_id)
            {
                crate::plugins::store_sampler(ch, &st);
            }
            msg
        }
        Cmd::ClipUnique(i) => {
            snapshot_unique(s);
            make_unique(s, i).map(|_| "Made clip unique".into())
        }
        Cmd::PatternMidiFile(i) => {
            if let Some(ClipSource::Pattern(number)) = clips(s).get(i).map(|c| c.source) {
                let name = format!("Pattern {number}.mid");
                let dlg = crate::filedlg::FileDlg::new(crate::filedlg::Mode::Save, "Export pattern as MIDI", "midi", crate::dialog::Then::PatternMidi(number))
                    .filter("MIDI file", &["mid"]).name(&name);
                app.file_dialog(dlg);
            }
            None
        }
        Cmd::ClipSession(i)=>{
            let indices=if s.playlist.sel.contains(&i){s.playlist.sel.clone()}else{vec![i]};
            let parts:Vec<_>=indices.into_iter().filter_map(|k|clips(s).get(k).filter(|c|matches!(c.source,ClipSource::Pattern(_))).map(|c|(k,c.clone()))).collect();
            let active=parts.iter().position(|(k,_)|*k==i)?;
            let clip=parts[active].1.clone();
            let ClipSource::Pattern(n)=clip.source else{return None;};
            s.piano.scroll_x=parts.iter().map(|(_,c)|c.position).min().unwrap_or(0) as f32;
            s.piano.clip_session=Some(crate::piano::ClipSession{arrangement:s.project.arrangement_index(),parts,active});
            s.pattern=n;
            if let Some(row)=s.project.pattern(n).and_then(|p|p.notes.first()).and_then(|note|s.project.channels.iter().position(|ch|ch.index==note.channel)){
                s.selected_channel=row;s.rack.select_only(row);
            }
            s.piano.clear_selection();s.raise(crate::app::Win::PianoRoll);
            Some("Editing Playlist clips together. Switch the editable clip in Piano Roll > MIDI parts.".into())
        }
        Cmd::ClipUniqueSample(i) => Some(make_unique_sample(s, i)),
        Cmd::ClipPitch(i, d) => {
            let idx = crate::clip_props::menu_targets(s, i);
            crate::clip_props::pitch(s, &idx, d);
            None
        }
        Cmd::ClipReverse(i) => {
            let idx = crate::clip_props::menu_targets(s, i);
            crate::clip_props::reverse(s, &idx);
            None
        }
        Cmd::ClipResetPitch(i) => {
            let idx = crate::clip_props::menu_targets(s, i);
            crate::clip_props::reset_pitch(s, &idx);
            None
        }
        Cmd::PitchSelected(d) => {
            let idx = crate::clip_props::selected_audio(s);
            crate::clip_props::pitch(s, &idx, d);
            None
        }
        Cmd::PitchSelectedCents(d) => {
            let idx = crate::clip_props::selected_audio(s);
            crate::clip_props::pitch_cents(s, &idx, d);
            None
        }
        Cmd::ReverseSelected => {
            let idx = crate::clip_props::selected_audio(s);
            crate::clip_props::reverse(s, &idx);
            None
        }
        Cmd::Handle(i, c) => crate::clip_handles::run(s, i, c),
        Cmd::AutoCrossfades => {
            let on = !s.session.project.auto_crossfades.unwrap_or(false);
            match crate::control_ui::command(s, "Automatic crossfades", None, vec![Command::SetAutoCrossfades { on }]) {
                Ok(_) => Some(format!("Automatic crossfades: {}", if on { "on" } else { "off" })),
                Err(e) => Some(e),
            }
        }
        Cmd::Chop(i, unit) => {
            let idx = crate::clip_chop::targets(s, i);
            let seed = s.session.song_pos as u64 ^ 0x9e37_79b9;
            crate::clip_chop::chop(s, &idx, unit, seed);
            None
        }
        Cmd::MergeClips(everywhere) => crate::playlist_merge::merge_selected(s, everywhere),
        Cmd::MergeTrack(t) => crate::playlist_merge::merge_track(s, t),
        Cmd::CloneTracks => {
            let tracks = crate::playlist_merge::selected_tracks(s);
            crate::playlist_merge::clone_tracks(s, &tracks)
        }
        Cmd::CloneTrack(t) => crate::playlist_merge::clone_tracks(s, &[t]),
        Cmd::CollapseAll(on) => {
            crate::playlist_merge::collapse_all(s, on);
            None
        }
        Cmd::ClipAutomate(i, pan) => crate::auto_targets::automate_clip(s, i, pan),
        Cmd::ClipChannel(i) => {
            if let Some((row, track)) = clips(s).get(i).and_then(|c| Some((audio_clip_row(s, c)?, c.track))) {
                s.playlist.sampler_rows.insert(row, track);
                s.rack.select_only(row);
                s.pending_open = Some(row);
                app.focus_channel(row);
            }
            None
        }
        Cmd::ClipEditSource(i) => {
            s.piano.clip_session=None;
            if let Some(ClipSource::Pattern(n)) = clips(s).get(i).map(|c| c.source) {
                s.pattern = n;
                // Empty instrument-track patterns have no first note to identify their instrument.
                let row=clips(s)[i].track;
                let arr=arr_mut(s).number;
                let linked=s.project.instrument_lanes.iter().rev().find(|v|v.1==arr&&v.2==row&&v.3==n)
                    .and_then(|v|s.project.channels.iter().position(|c|c.index==v.0));
                if let Some(ch)=linked {s.selected_channel=ch;s.rack.select_only(ch);}
                // Otherwise the pattern's first channel with notes in it (in the rack's order), not the one shown last.
                if linked.is_none() {
                    let notes = crate::piano::notes(s);
                    let first = s.project.channels.iter().position(|c| notes.iter().any(|nt| nt.channel == c.index));
                    if let Some(row) = first {
                        crate::piano_tools::target(s, row);
                    }
                }
                s.raise(crate::app::Win::PianoRoll);
            }
            None
        }
        Cmd::ClipSelectSimilar(i) => {
            if let Some(src) = clips(s).get(i).map(|c| c.source) {
                s.playlist.sel = clips(s).iter().enumerate().filter(|(_, c)| c.source == src).map(|(i, _)| i).collect();
            }
            None
        }
        Cmd::LoopClip(i) => {
            if let Some(c) = clips(s).get(i).cloned() && c.length > 0 {
                s.project.playlist_loop = Some((c.position, c.position.saturating_add(c.length)));
                s.playlist.pos = c.position;
                s.song_mode = true;
            }
            None
        }
        Cmd::ClipRename(i) => {
            let src = clips(s).get(i).map(|c| c.source);
            let at = grid.zip(clips(s).get(i)).map_or((600.0, 200.0), |(g, c)| {
                let r = PGeom::new(s, g).clip_rect(c);
                (r.x, r.y)
            });
            match src {
                Some(ClipSource::Pattern(n)) => start_edit(s, EditTarget::PatternName(n), at),
                Some(ClipSource::Channel(_)) => {
                    let at = crate::patterns::box_at_mouse(app.mouse);
                    crate::patterns::open_name_box(s, crate::patterns::BoxTarget::AudioClip(i), at);
                }
                _ => return Some("Rename: choose an audio or pattern clip".into()),
            }
            None
        }
        Cmd::ClipColor(i) => {
            let src = clips(s).get(i)?.source;
            let at = crate::patterns::box_at_mouse(app.mouse);
            match src {
                ClipSource::Pattern(n) => crate::patterns::open_name_box(s, crate::patterns::BoxTarget::Name(n), at),
                _ if source_kind(s, src) == PickKind::Audio => {
                    crate::patterns::open_name_box(s, crate::patterns::BoxTarget::AudioClip(i), at);
                }
                ClipSource::Channel(id) => {
                    let row = s.project.channels.iter().position(|c| c.index == id)?;
                    crate::rack::open_box(s, crate::rack::RBox::Channel(row), at);
                }
            }
            if let Some(b) = &mut s.pat_ui.name_box { b.palette = true; b.live_color = true; }
            None
        }
        Cmd::ClipRandomColor(i) => {
            let Some(src) = clips(s).get(i).map(|c| c.source) else { return None };
            let seed = (clips(s).len() as u32).wrapping_mul(2654435761).wrapping_add(i as u32 * 40503);
            let rgb = hsl_rgb((seed % 360) as f32, 0.45, 0.45);
            if source_kind(s, src) == PickKind::Audio {
                set_audio_clip_color(s, i, Some(rgb));
                return None;
            }
            match src {
                ClipSource::Pattern(n) => {
                    if let Some(p) = s.project.patterns.iter_mut().find(|p| p.number == n) {
                        p.color = Some(rgb);
                    } else {
                        s.project.patterns.push(os_model::Pattern { number: n, color: Some(rgb), ..Default::default() });
                    }
                }
                ClipSource::Channel(ch) => {
                    if let Some(c) = s.project.channels.iter_mut().find(|c| c.index == ch) {
                        c.color = Some(rgb);
                        c.rack.stored_color = Some(rgb);
                    }
                }
            }
            None
        }
        Cmd::PointDelete(ch, i) => {
            snapshot(s);
            delete_point(s, ch, i);
            None
        }
        Cmd::PointCopy(ch, i) => {
            s.value_clip = s.project.automation(ch).and_then(|a| a.points.get(i)).map(|p| p.value);
            None
        }
        Cmd::CopyValue(target) => {
            if let Some(value) = crate::typein::get(s, target).filter(|value| value.is_finite()) {
                s.value_clip = Some(value.clamp(0.0, 1.0));
            }
            None
        }
        Cmd::PasteValue(target) => {
            if let (Some(value), Some(before)) = (s.value_clip.filter(|value| value.is_finite()), crate::typein::get(s, target)) {
                let value = value.clamp(0.0, 1.0);
                if value != before { crate::typein::set(s, target, value); }
            }
            None
        }
        Cmd::PointOriginal(ch, i) => {
            let (Some(v), Some(beat)) = (crate::playlist_controls::original(s, ch), s.project.automation(ch).and_then(|a| a.points.get(i)).map(|p| p.beat)) else { return None };
            snapshot_as(s, "Return automation point to original value");
            move_point(s, ch, i, beat, v);
            None
        }
        Cmd::PointPaste(ch, i) => {
            let (Some(v), Some(beat)) = (s.value_clip, s.project.automation(ch).and_then(|a| a.points.get(i)).map(|p| p.beat)) else { return None };
            snapshot(s);
            move_point(s, ch, i, beat, v);
            None
        }
        Cmd::PointMode(ch, i, m) => {
            snapshot(s);
            if let Some(p) = s.project.automation_mut(ch).and_then(|a| a.points.get_mut(i)) {
                p.mode = m;
                p.flag = if m.has_tension() && !matches!(m, AutoMode::Stairs | AutoMode::SmoothStairs | AutoMode::Pulse | AutoMode::Wave) { 2 } else { 0 };
            }
            s.piano.dirty = true;
            None
        }
        Cmd::TrackRename(t) => {
            let at = grid.map_or((380.0, 160.0), |g| (g.x - 108.0, PGeom::new(s, g).y_of(t)));
            start_edit(s, EditTarget::TrackName(t), at);
            None
        }
        Cmd::TrackAutoName(t) => crate::rename::auto_name(s, t),
        Cmd::TrackAutomationCreate(row,tgt,name,value) => {
            s.playlist.sel=clips(s).iter().enumerate().filter(|(_,c)|c.track==row && source_kind(s,c.source)!=PickKind::Automation).map(|(i,_)|i).take(1).collect();
            create_automation(s,tgt,&name,value);
            None
        }
        Cmd::TrackAutomationSeparate(t) => {
            s.playlist.automation_views.remove(&t);
            s.playlist.automation_owners.retain(|_, row| *row != t);
            None
        }
        Cmd::ClipMoveOwnTrack(i) => {
            let clip = clips(s).get(i)?.clone();
            let ClipSource::Channel(ch) = clip.source else { return None };
            if s.project.automation(ch).is_none() { return None; }
            let source_row = s.playlist.automation_views.iter()
                .find_map(|(&row, &v)| (v == ch && !clip.independent_automation).then_some(row))
                .unwrap_or(clip.track);
            let is_free = |row: u16| {
                !track_info(s, row).is_some_and(|t| t.locked || t.frozen.is_some())
                    && !s.playlist.automation_views.contains_key(&row)
                    && clips(s).iter().all(|o| o.track != row)
            };
            let dest = ((source_row + 1)..TRACKS)
                .chain(0..source_row)
                .find(|&row| is_free(row));
            let Some(dest) = dest else {
                return Some("No empty track available".into());
            };
            snapshot_as(s, "Move automation to its own track");
            {
                let arr = arr_mut(s);
                if let Some(count) = arr.visible_tracks.as_mut() {
                    *count = (*count).max(dest.saturating_add(1)).min(TRACKS);
                }
                if let Some(c) = arr.clips.get_mut(i) {
                    c.track = dest;
                    c.independent_automation = true;
                }
            }
            if !clips(s).iter().any(|c| c.source == clip.source && !c.independent_automation) {
                s.playlist.automation_owners.remove(&ch);
                s.playlist.automation_views.retain(|_, active| *active != ch);
            }
            s.piano.dirty = true;
            None
        }
        Cmd::ClipAttachToTrack(i) => {
            let clip = clips(s).get(i)?.clone();
            let ClipSource::Channel(ch) = clip.source else { return None };
            if s.project.automation(ch).is_none() { return None; }
            let Some(target_row) = automation_attach_row(s, &clip) else {
                return Some("No clip track found to attach to".into());
            };
            snapshot_as(s, "Attach automation to clip track");
            if let Some(c) = arr_mut(s).clips.get_mut(i) {
                c.track = target_row;
                c.independent_automation = false;
            }
            s.playlist.automation_owners.insert(ch, target_row);
            s.playlist.automation_views.retain(|_, active| *active != ch);
            s.playlist.automation_views.insert(target_row, ch);
            s.playlist.automation_last.insert(target_row, ch);
            s.piano.dirty = true;
            None
        }
        Cmd::TrackAutomationToggle(t) => {
            let next = if s.playlist.automation_views.contains_key(&t) {None} else {
                s.playlist.automation_last.get(&t).copied().filter(|ch|s.project.automation(*ch).is_some())
                    .or_else(|| automation_channels(s,t).first().copied())
            };
            if next.is_none() && !s.playlist.automation_views.contains_key(&t){return None;}
            return run(app,Cmd::TrackAutomation(t,next));
        }
        Cmd::TrackAutomation(t, channel) => {
            if let Some(ch) = channel {
                let source = ClipSource::Channel(ch);
                let automation = s.project.automation(ch)?;
                if !clips(s).iter().any(|clip| clip.source == source) {
                    let owner = automation.targets.iter()
                        .filter_map(|&target| automation_destination(s, target))
                        .find(|clip| clip.track == t)
                        .or_else(|| clips(s).iter().find(|clip| clip.track == t
                            && source_kind(s, clip.source) != PickKind::Automation).cloned());
                    let start = owner.map_or_else(|| automation_span(s).0, |clip| clip.position);
                    let length = source_len(s, source);
                    snapshot_as(s, "Restore automation clip");
                    arr_mut(s).clips.push(Clip::new(start, length, t, source));
                    s.piano.dirty = true;
                }
                for a in automation_channels(s, t) { s.playlist.automation_owners.insert(a, t); }
                s.playlist.automation_owners.insert(ch, t);
                s.playlist.automation_views.retain(|_, c| *c != ch);
                s.playlist.automation_views.insert(t, ch);
                s.playlist.automation_last.insert(t,ch);
                s.playlist.source = Some(ClipSource::Channel(ch));
                s.playlist.picker = PickKind::Automation;
            } else { if let Some(ch)=s.playlist.automation_views.remove(&t) {s.playlist.automation_last.insert(t,ch);} }
            s.playlist.sel.clear();
            None
        }
        Cmd::TrackMute(t) => {
            snapshot(s);
            toggle_track(s, t);
            None
        }
        Cmd::TrackLock(t) => {
            if t >= TRACKS { return None; }
            let locked = !track_info(s, t).is_some_and(|track| track.locked);
            snapshot_as(s, if locked { "Lock Playlist track" } else { "Unlock Playlist track" });
            if let Some(track) = arr_mut(s).tracks.get_mut(usize::from(t)) {
                track.locked = locked;
            }
            s.piano.dirty = true;
            None
        }
        Cmd::TrackSolo(t) => {
            snapshot(s);
            toggle_solo(s, t);
            None
        }
        Cmd::DissolveFolder(t) => {
            if !track_info(s,t).is_some_and(|r|r.folder){return None;}
            snapshot_as(s,"Dissolve playlist folder");
            let tracks=&mut arr_mut(s).tracks;
            tracks[t as usize].folder=false;
            tracks[t as usize].collapsed=false;
            for row in tracks.iter_mut().skip(t as usize+1).take_while(|r|r.grouped){row.grouped=false;}
            if !clips(s).iter().any(|c|c.track==t) && !s.project.instrument_lanes.iter().any(|v|v.2==t) && track_info(s,t).is_some_and(|r|r.frozen.is_none() && r.comp.is_none()){
                arr_mut(s).tracks[t as usize]=PlaylistTrack::new(u32::from(t)+1);
                let order:Vec<_>=(0..TRACKS).filter(|&r|r!=t).chain(std::iter::once(t)).collect();
                apply_track_order(s,&order,t,&[],&[]);
                s.playlist.track=t;s.playlist.header_selection=vec![t];s.playlist.header_anchor=Some(t);
            }
            Some("Folder dissolved".into())
        }
        Cmd::CreateFolder(t) => {
            let attached = crate::attached_mixer::active(s).then(|| crate::attached_mixer::projection(s));
            let mut rows=folder_members(s,t);
            if s.playlist.header_selection.is_empty(){
                let selected:Vec<_>=s.playlist.sel.iter().filter_map(|&i|clips(s).get(i).map(|c|c.track)).collect();
                if selected.contains(&t){rows=(*selected.iter().min()?..=*selected.iter().max()?).collect();}
            }
            if !movable_members(s,&rows){return Some("Select individual tracks to put in a folder.".into());}
            let first=*rows.first()?;
            if rows.contains(&(TRACKS-1)) || clips(s).iter().any(|c|c.track==TRACKS-1) ||
                track_info(s,TRACKS-1).is_some_and(|tr|*tr!=PlaylistTrack::new(u32::from(TRACKS))){
                return Some("No room to insert a folder track".into());
            }
            snapshot_as(s,"Create playlist folder");
            // Insert above the original group rather than splitting unrelated existing children.
            let first=group_track(s,first).unwrap_or(first);
            if let Some(projection) = &attached {
                rows.sort_by_key(|row| projection.order.iter().position(|r| r == row));
                for &row in &rows {
                    if track_info(s, row).is_some_and(|t| t.mode == os_model::PlaylistTrackMode::Legacy && t.attached_mixer.is_none())
                        && let Some(n) = projection.owners[usize::from(row)]
                    {
                        arr_mut(s).tracks[usize::from(row)].attached_mixer = Some(n);
                    }
                }
            }
            insert_track(s,first);
            let members:Vec<_>=rows.iter().map(|r|r+1).collect();
            if let Some(projection) = &attached {
                let first_in_view = rows[0];
                let end = projection.order.iter().position(|&row| row == first_in_view)
                    .map_or(projection.lane_count, |i| projection.lane_count.max(i + 1));
                let mut view_order = Vec::with_capacity(end + 1);
                for &row in &projection.order[..end] {
                    if row == first_in_view {
                        view_order.push(first);
                        view_order.extend(members.iter().copied());
                    }
                    if !rows.contains(&row) && row < TRACKS - 1 {
                        view_order.push(row + u16::from(row >= first));
                    }
                }
                arr_mut(s).attached_order = view_order;
            }
            let mut order:Vec<_>=(0..TRACKS).filter(|r|!members.contains(r)).collect();
            order.splice(first as usize+1..first as usize+1,members.iter().copied());
            let tracks=&mut arr_mut(s).tracks;
            tracks[first as usize].name=Some("Folder".into());tracks[first as usize].folder=true;
            for &r in &members{tracks[r as usize].grouped=true;}
            apply_track_order(s,&order,first,&members,&[]);
            s.playlist.header_selection=vec![first];s.playlist.header_anchor=Some(first);
            let at=grid.map_or((380.,160.),|g|(g.x-108.,PGeom::new(s,g).y_of(first)));
            start_edit(s,EditTarget::TrackName(first),at);
            None
        }
        Cmd::TrackGroup(t) => {
            group_with_above(s, t);
            None
        }
        Cmd::TrackMode(t, m) => crate::control::edit(s, crate::track_links::TRACK_MODE, crate::control::command::Region::Project, |s| {
            crate::track_links::set_mode(s, t, m)
        }),
        Cmd::GroupCollapse(t) => {
            toggle_collapse(s, t);
            None
        }
        Cmd::ArrSelect(n) => {
            show_arrangement(s, n);
            None
        }
        Cmd::ArrAdd | Cmd::ArrClone => crate::control::edit(s, "Add arrangement", crate::control::command::Region::Project, |s| {
            let n = s.project.arrangements.iter().map(|a| a.number + 1).max().unwrap_or(0);
            let mut a = if cmd_is_clone(&cmd) { arr_mut(s).clone() } else { os_flp::project::default_arrangement() };
            a.number = n;
            a.name = Some(if cmd_is_clone(&cmd) {
                format!("{} #2", arrangement_name(s))
            } else {
                format!("Arrangement {}", s.project.arrangements.len() + 1)
            });
            s.project.arrangements.push(a);
            show_arrangement(s, n);
            // FL's "Add one..." / "Clone..." ask for the name.
            start_edit(s, EditTarget::ArrangementName, s.playlist.arr_anchor);
            None
        }),
        Cmd::ArrRename => {
            start_edit(s, EditTarget::ArrangementName, s.playlist.arr_anchor);
            None
        }
        Cmd::ArrDelete if s.project.arrangements.len() > 1 => crate::control::edit(s, "Delete arrangement", crate::control::command::Region::Project, |s| {
            let i = s.project.arrangement_index();
            s.project.arrangements.remove(i);
            let n = s.project.arrangements[i.saturating_sub(1)].number;
            show_arrangement(s, n);
            None
        }),
        Cmd::ArrDelete => Some("The only arrangement cannot be deleted".into()),
        Cmd::ArrMerge(n) => {
            let Some(other) = s.project.arrangements.iter().find(|a| a.number == n).cloned() else { return None };
            snapshot(s);
            let first = clips(s).len();
            {
                let a = arr_mut(s);
                a.clips.extend(other.clips.iter().cloned().map(|mut c| {
                    c.set_id(0);
                    c.compound = None;
                    c
                }));
            }
            regroup_copies(s, first);
            arr_mut(s).clips.sort_by_key(|c| c.position);
            s.playlist.sel.clear();
            s.piano.dirty = true;
            Some(format!("Merged the clips of {}", other.name.unwrap_or_else(|| "Arrangement".into())))
        }
        Cmd::TrackLink(_)=>unreachable!(),
        Cmd::TrackUp(t) | Cmd::TrackDown(t) if crate::attached_mixer::active(s) => {
            let delta = if matches!(cmd, Cmd::TrackUp(_)) { -1 } else { 1 };
            if let Some(target) = crate::attached_mixer::adjacent_lane(s, t, delta) {
                crate::attached_mixer::move_lane(s, t, target);
            }
            None
        }
        Cmd::TrackUp(t) if t > 0 => {
            snapshot(s);
            s.playlist.track = move_track(s, t, -1);
            None
        }
        Cmd::TrackDown(t) if t + 1 < track_count(s) => {
            snapshot(s);
            s.playlist.track = move_track(s, t, 1);
            None
        }
        Cmd::TrackUp(_) | Cmd::TrackDown(_) => None,
        Cmd::TrackInsert(t) => {
            if crate::attached_mixer::mirror_structure(s) && (s.rec.recording() || app.audio_rec.is_some() || !s.mixer.recording.live.is_empty()) {
                return Some("Stop recording before inserting linked tracks".into());
            }
            let grouped = track_info(s, t).is_some_and(|x| x.grouped);
            let take_parent = grouped.then(|| crate::comping::parent(s, t)).flatten();
            let at = take_parent.unwrap_or(t);
            if crate::attached_mixer::mirror_structure(s) {
                crate::attached_mixer::insert_lane(s, t)
            } else if crate::attached_mixer::active(s) && t < TRACKS {
                snapshot(s);
                insert_track(s, at);
                if grouped && take_parent.is_none() && at < TRACKS {
                    arr_mut(s).tracks[usize::from(at)].grouped = true;
                }
                arr_mut(s).tracks[usize::from(at)].mode = os_model::PlaylistTrackMode::Free;
                s.playlist.track = at;
                None
            } else {
                snapshot(s);
                insert_track(s, at);
                if grouped && take_parent.is_none() && at < TRACKS {
                    arr_mut(s).tracks[usize::from(at)].grouped = true;
                }
                None
            }
        }
        Cmd::TrackDelete(t) => delete_playlist_rows(app, Some(t)),
        Cmd::TrackDeleteAll => {
            use crate::dialog::{Answer, Kind, Msg, Then};
            let number = s.project.arrangement().map_or(0, |a| a.number);
            let prompt = if crate::attached_mixer::mirror_structure(s) {
                "Delete all tracks and clips in this arrangement and their paired Mixer inserts? You can undo this edit."
            } else { "Delete all tracks and their clips in this arrangement? You can undo this edit." };
            app.show_msg(Msg::new(Kind::Question, "Delete all Playlist tracks",
                crate::dialog::spans(&[prompt]),
                &[Answer::Yes, Answer::No], Then::DeleteAllPlaylistTracks(number)));
            None
        }
        Cmd::TrackHeight(row, height) => {
            snapshot_as(s, "Resize playlist track");
            set_track_height(s, row, height.map(f32::from));
            None
        }
        Cmd::AllRowHeight(track,height) => {
            snapshot_as(s,"Resize all playlist tracks");for t in &mut arr_mut(s).tracks{t.height=None;}
            if let Some(grid)=grid {
                let rows=Rows::new(s);
                let anchor=grid.y+rows.top(track)+rows.height(track)*0.5-s.playlist_scroll.1;
                set_row_h(s,grid,anchor.clamp(grid.y,grid.bottom()),f32::from(height));
            }
            None
        }
        Cmd::TrackColor(t, c) => {
            set_track_color(s, t, c);
            None
        }
        Cmd::TrackCustomColor(t) => {
            let at = crate::patterns::box_at_mouse(app.mouse);
            crate::patterns::open_name_box(s, crate::patterns::BoxTarget::PlaylistTrack(t), at);
            if let Some(popup) = &mut s.pat_ui.name_box { popup.palette = true; popup.live_color = true; }
            None
        }
        Cmd::TrackMuteClips(t, on) => {
            snapshot(s);
            for c in arr_mut(s).clips.iter_mut().filter(|c| c.track == t) {
                c.muted = on;
            }
            s.piano.dirty = true;
            None
        }
        Cmd::CreateAutomation(tgt, name, v) => {
            create_automation(s, tgt, &name, v);
            s.raise(crate::app::Win::Playlist);
            Some(format!("Created automation clip \"{name}\""))
        }
        Cmd::InitControl(tgt, v) => {
            crate::init::init(s, tgt, v);
            None
        }
        Cmd::DeleteInit(tgt) => {
            crate::init::delete(s, tgt);
            None
        }
        Cmd::JumpQuantize(q) => {
            s.playlist.jump_quantize = q;
            None
        }
        Cmd::PerfClipProgress | Cmd::PerfTrackProgress | Cmd::PerfPlusScene | Cmd::PerfVelocitySubclips => {
            let (flag, name) = match cmd {
                Cmd::PerfClipProgress => (&mut s.playlist.perf_clip_progress, "Performance clip progress"),
                Cmd::PerfTrackProgress => (&mut s.playlist.perf_track_progress, "Performance track progress"),
                Cmd::PerfVelocitySubclips => (&mut s.playlist.perf_velocity_subclips, "Velocity picks sub-clips"),
                _ => (&mut s.playlist.perf_plus_scene, "Ctrl+click triggers +Scene"),
            };
            *flag = !*flag;
            Some(format!("{name}: {}", if *flag { "on" } else { "off" }))
        }
        Cmd::PerfToggle => Some(crate::perform::toggle(s)),
        Cmd::PerfSet(t, which, v) => {
            snapshot_as(s, "Performance settings");
            let p = &mut arr_mut(s).tracks[usize::from(t)].perf;
            match which {
                0 => p.press = v,
                1 => p.motion = v,
                2 => p.trigger_sync = v,
                3 => p.position_sync = v,
                4 => p.queue = v != 0,
                _ => p.tolerant = v != 0,
            }
            s.piano.dirty = true;
            None
        }
        Cmd::ResetEmptyTracks => {
            snapshot(s);
            let used: Vec<u16> = clips(s).iter().map(|c| c.track).collect();
            let number = s.project.arrangement().map_or(0, |a| a.number);
            let bound: Vec<u16> = s.project.instrument_lanes.iter().filter(|v| v.1 == number).map(|v| v.2).collect();
            let len = s.project.arrangement().map_or(0, |a| a.tracks.len());
            let skip: Vec<bool> = (0..len).map(|k| {
                let row = k as u16;
                track_info(s, row).is_some_and(|tr| {
                    tr.folder || tr.grouped || tr.comp.is_some() || tr.frozen.is_some() || tr.locked
                        || tr.attached_mixer.is_some() || tr.mode != os_model::PlaylistTrackMode::Legacy
                        || is_group_track(s, row) || bound.contains(&row)
                })
            }).collect();
            let mut changed = false;
            {
                let arr = arr_mut(s);
                for (k, tr) in arr.tracks.iter_mut().enumerate() {
                    let row = k as u16;
                    if used.contains(&row) || skip.get(k).copied().unwrap_or(true) {
                        continue;
                    }
                    *tr = PlaylistTrack::new(tr.number);
                    changed = true;
                }
            }
            if !changed {
                crate::history::unrecord(s);
            }
            s.piano.dirty = true;
            None
        }
        Cmd::LockClips(on) => {
            let before = s.project.arrangement().map(|a| a.tracks.iter().map(|t| t.clip_lock).collect::<Vec<_>>());
            snapshot_as(s, if on { "Lock tracks to clips" } else { "Unlock tracks from clips" });
            let m = if on {
                match lock_tracks(s) {
                    (0, 0) => "No track has clips to lock to".to_string(),
                    (n, 0) => format!("Locked {n} track(s) to their clips"),
                    (n, k) => format!("Locked {n} track(s) to their clips; {k} with clips of several sources left unlocked"),
                }
            } else {
                match unlock_tracks(s) {
                    0 => "No track is locked to a clip".to_string(),
                    n => format!("Unlocked {n} track(s)"),
                }
            };
            if s.project.arrangement().map(|a| a.tracks.iter().map(|t| t.clip_lock).collect::<Vec<_>>()) == before {
                crate::history::unrecord(s);
            }
            Some(m)
        }
        Cmd::PluginModulation(..) | Cmd::InstrumentIcon(..) => None,
        // Run above.
        Cmd::Pref(..) => None,
        Cmd::Genre(_) => None,
        Cmd::Theme(_) => None,
        Cmd::Template(_) | Cmd::NewTemplate(_) => None,
        Cmd::Arp(_) | Cmd::MidiImport(_) | Cmd::MidiExport(_) | Cmd::Score(_) | Cmd::OpenRecent(_) | Cmd::OpenTapper | Cmd::Web(_) => None,
        Cmd::FlamPreset(_) => None,
        Cmd::Limit(_) => None,
        Cmd::Claw(_) => None,
        Cmd::LfoShape(_) => None,
        Cmd::Quant(_) => None,
        Cmd::ChopPattern(_) => None,
        Cmd::Messages(_) => None,
        Cmd::DataFolder(_) | Cmd::CleanupAudio(_) | Cmd::ClipSignal(..) => None,
        // Handled above (they return before this match).
        _ => None,
    };
    app.invalidate();
    msg
}

/// An RGB colour from hue (degrees), saturation and lightness (0..1).
pub(crate) fn hsl_rgb(h: f32, s: f32, l: f32) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let k = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgb::new(k(r), k(g), k(b))
}

/// Ctrl+Alt+C: render the selection (or the time selection) to a WAV file and put it on a new track as an audio
/// clip; the rendered clips are muted so the song sounds the same (OS choice, §5).
/// Tools > Quick quantize start times (§10, OS): every selected clip (every clip when none is selected) starts on the
/// nearest snap step (on the nearest beat when snapping is off); lengths stay. One undo step.
pub fn quantize_starts(s: &mut State) -> String {
    let p = ppq(s);
    let unit = match snap_unit(s, s.playlist_bar_w) {
        0 | 1 => p,
        u => u,
    };
    quantize_to(s, grid_snap(s), unit)
}

pub(crate) fn quantize_to(s: &mut State, snap:Snap, unit: u32) -> String {
    let snap = if matches!(snap, Snap::None) { Snap::Beat } else { snap };
    let geom = PGeom::new(s, Rect::new(0., 0., 1., 1.));
    let target = |pos: u32| geom.snap_tick(snap, f64::from(pos), false);
    let _ = unit;
    let idx: Vec<usize> = if s.playlist.sel.is_empty() { (0..clips(s).len()).collect() } else { s.playlist.sel.clone() };
    let idx: Vec<_> = idx.into_iter().filter(|&i| clips(s).get(i)
        .is_some_and(|c| target(c.position) != c.position)).collect();
    if indices_position_locked(s, &idx) {
        return CLIP_LOCK_MESSAGE.into();
    }
    let moved = idx.len();
    if moved == 0 {
        return "Quick quantize: every clip already starts on the grid".into();
    }
    snapshot(s);
    let a = arr_mut(s);
    for &i in &idx {
        if let Some(c) = a.clips.get_mut(i) {
            c.position = target(c.position);
        }
    }
    s.piano.dirty = true;
    format!("Quick quantize: moved {moved} clip start{}", if moved == 1 { "" } else { "s" })
}

/// A playlist render under way on the audio thread (`App::playlist_render`): what to do with the file(s) once written.
/// Both go through the export's path (`App::start_export_of`), so hosted instruments and effects play.
#[derive(Debug, Clone)]
pub enum Render {
    /// Export all playlist tracks (and FILE ▸ Export all playlist track groups, `crate::group_export`): `todo` files
    /// are still to render, one at a time, from `audible` clips, into `dir`.
    /// `approved`: the files there already that the user agreed to replace.
    Tracks { todo: Vec<Part>, audible: Vec<Clip>, dir: PathBuf, written: usize, approved: Vec<PathBuf> },
    /// Disk recording ▸ Render armed tracks: the files go on the playlist at `at` (`crate::disk_rec_menu::place`).
    Armed { at: u32 },
}

/// One file of a track export: the clips of `tracks`, ticks `0..end` (and what rings on past it with `ring`),
/// written as `name`.wav.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub tracks: Vec<u16>,
    pub name: String,
    pub end: u32,
    pub ring: bool,
}

/// A render's job: one 32-bit float WAV, `name` in `dir`, ticks `0..ticks` exactly (the span fixes the length, so
/// the files of a track export line up), insert and master effects as the engine plays them.
pub(crate) fn render_job(s: &State, dir: &Path, name: &str, ticks: u32, ring: bool) -> crate::export::Job {
    let mut j = crate::pattern_render::job(s, dir, name);
    j.options.tail = if ring { crate::export::Tail::Ring } else { crate::export::Tail::Cut };
    j.options.master_fx = true;
    j.span = Some((0, u64::from(ticks.max(1))));
    j.tempo = (s.project.tick_tempo(s.tempo), f64::from(ticks) / f64::from(s.project.ppq.max(1)));
    j
}

pub(crate) fn render_dir(s: &State) -> PathBuf {
    s.path.as_ref().and_then(|p| p.parent()).map(|d| d.join("Rendered")).unwrap_or_else(|| std::env::temp_dir().join("AQUILA").join("Rendered"))
}

/// Tools > Export all playlist tracks (§10, OS): every track with unmuted clips on a playing track is rendered alone,
/// from the song's start, into `Rendered/<project> tracks` next to the project file (the temp folder for a new
/// project): "<NN> <track name>.wav", float, at least as long as the song so the files line up. Hosted instruments and
/// effects play (the render runs on the audio thread as an export does), one track after another.
pub fn export_tracks(app: &mut App) -> String {
    export_tracks_replacing(app, &[])
}

/// [`export_tracks`] over the files the user has `approved` replacing.
pub(crate) fn export_tracks_replacing(app: &mut App, approved: &[PathBuf]) -> String {
    use crate::export as ex;
    if app.export.is_some() {
        return "Export tracks: another render is running".into();
    }
    if crate::audio_edits::pending(&app.state.project){app.state.playlist.vocal.pending_output=Some(crate::audio_edits::Output::Tracks(app.state.project.clone()));return "Preparing current audio edits before track export...".into();}
    let s = &app.state;
    let audible: Vec<Clip> = clips(s).iter().filter(|c| !c.muted && track_on(s, c.track)).cloned().collect();
    let Some(end) = audible.iter().map(|c| c.end()).max() else { return "Export tracks: the arranger has no clips to play".into() };
    let todo: Vec<Part> = audible
        .iter()
        .filter(|c| source_kind(s, c.source) != PickKind::Automation)
        .map(|c| c.track)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|t| Part { tracks: vec![t], name: format!("{:02} {}", t + 1, file_safe(&track_name(s, t))), end, ring: false })
        .collect();
    let stem = s.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| "Untitled".to_string(), |n| n.to_string_lossy().into_owned());
    let base = render_dir(s);
    let folder = |name: &str| base.join(format!("{name} tracks"));
    let numbered = approved.is_empty() && ex::auto_number();
    let dir = if numbered {
        match ex::available_name(&stem, |name| ex::occupied(&folder(name))) {
            Ok(name) => folder(&name),
            Err(err) => return format!("Export tracks: {err}"),
        }
    } else { folder(&stem) };
    if let Err(err) = ex::check_directory(&dir) {
        return format!("Export tracks: {err}");
    }
    match ex::existing_files(todo.iter().map(|part| dir.join(format!("{}.wav", part.name)))) {
        Ok(existing) if existing.iter().any(|path| !approved.contains(path)) => {
            if numbered {
                return "Export tracks: the destination appeared during export. Try again for a new number.".into();
            }
            use crate::dialog::Then;
            let message = crate::export_form::replace_message(&dir, &existing, Then::ReplacePlaylistExport(existing.clone()));
            app.show_msg(message);
            return "Waiting for export confirmation".into();
        }
        Err(err) => return format!("Export tracks: {err}"),
        _ => {}
    }
    if numbered {
        if let Err(err) = std::fs::create_dir_all(&base).and_then(|()| std::fs::create_dir(&dir)) {
            return format!("Export tracks: {}: {err}", dir.display());
        }
    } else if let Err(err) = std::fs::create_dir_all(&dir) {
        return format!("Export tracks: {}: {err}", dir.display());
    }
    start_parts(app, todo, audible, dir, approved.to_vec())
}

/// `name` with the characters a file name can't hold as "_".
pub fn file_safe(name: &str) -> String {
    name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect()
}

/// Starts a track export of `todo` (in order) from the `audible` clips into `dir`, over the files `approved`.
pub fn start_parts(app: &mut App, mut todo: Vec<Part>, audible: Vec<Clip>, dir: PathBuf, approved: Vec<PathBuf>) -> String {
    todo.reverse(); // popped from the end: the first part first
    app.playlist_render = Some(Render::Tracks { todo, audible, dir, written: 0, approved });
    next_track(app)
}

/// Starts the next track of an Export all playlist tracks, or ends it.
fn next_track(app: &mut App) -> String {
    let Some(Render::Tracks { todo, audible, dir, written, approved }) = &mut app.playlist_render else { return String::new() };
    let Some(part) = todo.pop() else {
        let m = format!("Exported {written} track{} to {}", if *written == 1 { "" } else { "s" }, dir.display());
        app.playlist_render = None;
        return m;
    };
    let s = &app.state;
    // Automation curves play with every file, wherever their row is: they shape the tracks beside them.
    let (dir, mine): (PathBuf, Vec<Clip>) = (dir.clone(), audible
        .iter()
        .filter(|c| part.tracks.contains(&c.track) || source_kind(s, c.source) == PickKind::Automation)
        .cloned()
        .collect());
    let approved = approved.clone();
    let t = part.tracks[0];
    let mut job = render_job(s, &dir, &part.name, part.end, part.ring);
    job.approved_replacements = approved;
    let mut p = crate::rack::play_project(s);
    if let Some(arr) = p.arrangement_mut() {
        arr.clips = mine;
        for tr in &mut arr.tracks {
            tr.enabled = true;
        }
    }
    app.start_export_of(job, p, true);
    format!("Exporting track {}...", t + 1)
}

/// Tools > Consolidate (§10): the selected clips (or the range's) rendered to one audio clip, with hosted instruments
/// and effects; the source clips are muted and the new clip goes on the first free track. The render runs as an
/// export; `App::consolidation_done` places the clip.
pub fn consolidate(app: &mut App) -> String {
    app.state.message = None;
    let message = consolidate::start(app, false)
        .map(|()| app.state.message.take().unwrap_or_else(|| "Rendering Playlist selection...".into()))
        .unwrap_or_else(|e| format!("Consolidate: {e}"));
    app.invalidate();
    message
}

pub(crate) fn master_bounce(app: &mut App) -> String {
    app.state.message = None;
    let message = consolidate::start(app, true)
        .map(|()| app.state.message.take().unwrap_or_else(|| "Bouncing Master mix...".into()))
        .unwrap_or_else(|e| format!("Master bounce: {e}"));
    app.invalidate();
    message
}

impl App {
    /// A playlist render's export has finished (`App::export_tick`): Export all playlist tracks goes on to the next
    /// track, Render armed tracks places its clips.
    pub(crate) fn playlist_render_done(&mut self, r: Render, result: Result<(f64, Vec<PathBuf>), String>) {
        let msg = match (r, result) {
            (Render::Tracks { .. }, Err(e)) => format!("Export tracks: {e}"),
            (Render::Armed { .. }, Err(e)) => format!("Render armed tracks: {e}"),
            (Render::Armed { at }, Ok((_, files))) => crate::disk_rec_menu::place(&mut self.state, at, &files),
            (Render::Tracks { todo, audible, dir, written, approved }, Ok(_)) => {
                self.playlist_render = Some(Render::Tracks { todo, audible, dir, written: written + 1, approved });
                next_track(self)
            }
        };
        self.state.message = Some(msg);
        self.invalidate();
    }
}

/// Keys while the playlist is focused. Returns true when handled.
pub(crate) fn clip_shortcut(key:&winit::keyboard::Key,ctrl:bool,alt:bool,shift:bool)->Option<Cmd> {
    use winit::keyboard::{Key,NamedKey};
    Some(match key {
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") => Cmd::SelectAll,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("d") => Cmd::Deselect,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("c") => Cmd::Copy,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("x") => Cmd::Cut,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("v") => Cmd::Paste,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("b") => Cmd::Duplicate,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("z") => Cmd::Undo,
        Key::Character(c) if alt && !ctrl && c.eq_ignore_ascii_case("m") => Cmd::Mute(!shift),
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("i") => Cmd::InvertSelection,
        Key::Character(c) if shift && !ctrl && !alt && (c == "4" || c == "$") => Cmd::ZoomAll,
        Key::Character(c) if shift && !ctrl && !alt && (c == "5" || c == "%") => Cmd::ZoomSelection,
        Key::Named(NamedKey::PageUp) => Cmd::ZoomIn,
        Key::Named(NamedKey::PageDown) => Cmd::ZoomOut,
        Key::Named(NamedKey::ArrowLeft) if shift => Cmd::ShiftTime(-1),
        Key::Named(NamedKey::ArrowRight) if shift => Cmd::ShiftTime(1),
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("z") => Cmd::ZoomSelection,
        Key::Named(NamedKey::End) if !ctrl && !alt => Cmd::ZoomSelection,
        _ => return None,
    })
}

pub fn key(app: &mut App, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
    use winit::keyboard::{Key, NamedKey};
    let shift = app.shift;
    let back = !ctrl && !alt && *key == Key::Named(NamedKey::Backspace) && app.state.playlist.edit.is_none();
    let key = if back && crate::context::backspace_deletes(&app.state) { &Key::Named(NamedKey::Delete) } else { key };
    if !ctrl && app.state.playlist.edit.is_none() && matches!(key, Key::Named(NamedKey::Delete))
        && let Some((ch, points)) = app.state.playlist.selected_points.take()
    {
        let s = &mut app.state;
        let indices: Vec<_> = s.project.automation(ch).into_iter().flat_map(|a|
            a.points.iter().enumerate().filter(|(i, p)| *i > 0 && points.contains(p)).map(|(i, _)| i)
        ).collect();
        if !indices.is_empty() {
            snapshot_as(s, "Delete automation points");
            for i in indices.into_iter().rev() { delete_point(s, ch, i); }
        }
        app.invalidate();
        return true;
    }
    // Inline text box first.
    if app.state.playlist.edit.is_some() {
        let e = app.state.playlist.edit.as_mut().expect("checked");
        match key {
            Key::Named(NamedKey::Enter) => commit_edit(&mut app.state),
            Key::Named(NamedKey::Escape) => app.state.playlist.edit = None,
            _ => {
                if e.editor.text!=e.text {e.editor.set(&e.text);}
                if e.sel && !e.editor.all {e.editor.select_all();}
                e.editor.key_mod(key,ctrl,alt,shift);
                e.text.clone_from(&e.editor.text);e.sel=e.editor.all;
            }
        }
        app.invalidate();
        return true;
    }
    if app.state.playlist.popup.is_some() && matches!(key, Key::Named(NamedKey::Escape)) {
        app.state.playlist.popup = None;
        app.invalidate();
        return true;
    }
    let cmd = match key {
        // Shift+4 and Shift+5 by the key, whatever the layout types with it (a Turkish Shift+4 is "+").
        _ if shift && !ctrl && !alt && app.shift_digit(key, 4) => Cmd::ZoomAll,
        _ if shift && !ctrl && !alt && app.shift_digit(key, 5) => Cmd::ZoomSelection,
        Key::Named(NamedKey::F2) if !ctrl && !alt && !shift => {
            let s=&app.state;
            if s.playlist.rename_focus==RenameFocus::Track {
                Cmd::TrackRename(s.playlist.track)
            } else if let Some(i)=s.playlist.last_clip.map(|(i,_)|i)
                .filter(|i|s.playlist.sel.contains(i) && *i<clips(s).len())
                .or_else(||s.playlist.sel.iter().copied().find(|&i|i<clips(s).len())) {
                Cmd::ClipRename(i)
            } else { Cmd::TrackRename(s.playlist.track) }
        },
        Key::Character(c) if ctrl && alt && c.eq_ignore_ascii_case("c") => Cmd::Consolidate,
        Key::Character(c) if ctrl && shift && c.eq_ignore_ascii_case("c") => Cmd::MakeUnique,
        // Performance mode, also with Shift (spec: ui/playlist.md, ui/performance-mode.md §1).
        // In the Studio look with the FL Studio keyboard profile Ctrl+P is FL's record metronome precount (handled
        // after the editor keys); the Performance mode command stays in the menus.
        Key::Character(c) if ctrl && !alt && !(app.fl_keys() && !shift) && c.eq_ignore_ascii_case("p") => Cmd::PerfToggle,
        Key::Character(c) if ctrl && shift && !alt && c.eq_ignore_ascii_case("b") => Cmd::CloneTracks,
        Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("l") => Cmd::SendToMixer(crate::send_to_mixer::Of::Playlist, shift),
        Key::Character(c) if ctrl && alt && !shift && c.eq_ignore_ascii_case("g") => Cmd::MergeAutomation,
        Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("g") => Cmd::MergeClips(shift),
        Key::Character(c) if alt && !ctrl && shift && c.eq_ignore_ascii_case("t") => Cmd::AddSignature,
        Key::Character(c) if alt && !ctrl && c.eq_ignore_ascii_case("t") => Cmd::AddMarker,
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("t") => Cmd::PlaceLoop,
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("m") => Cmd::StretchMode,
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("g") => Cmd::GroupClips,
        Key::Character(c) if alt && !ctrl && (c.eq_ignore_ascii_case("g") || c.eq_ignore_ascii_case("u")) => Cmd::UngroupClips,
        // 7 / 8 pitch the selected audio clips, 9 reverses them, while the typing keyboard is off (spec:
        // ui/playlist-clip-properties.md §1).
        // By the key's place (the digit row), whatever the layout types there. Alt+7 / Alt+8 move by a cent.
        Key::Character(_) if !ctrl && !shift && !app.typing_on() && [7, 8, 9].iter().any(|&d| app.digit_key(key, d)) => {
            match ([7, 8].into_iter().find(|&d| app.digit_key(key, d)), alt) {
                (Some(7), false) => Cmd::PitchSelected(-1),
                (Some(8), false) => Cmd::PitchSelected(1),
                (Some(7), true) => Cmd::PitchSelectedCents(-1),
                (Some(_), true) => Cmd::PitchSelectedCents(1),
                (_, false) => Cmd::ReverseSelected,
                (None, true) => return false,
            }
        }
        Key::Named(NamedKey::Tab) if shift && !ctrl && !alt => Cmd::CycleSnap,
        // The global snap on / off (spec: ui/global-snap.md §1).
        Key::Named(NamedKey::Backspace) if !ctrl && !alt => {
            app.state.message = Some(crate::snap::toggle(&mut app.state));
            app.invalidate();
            return true;
        }
        // Tool letters; with Shift too, which the typing keyboard leaves alone (it takes the plain letters as notes).
        // Shift+T and Shift+Z were taken above (as in the piano roll, spec: ui/piano-keys.md §4 rule 16).
        Key::Character(c) if !ctrl && !alt && (shift || !app.typing_on()) && !(shift && c.eq_ignore_ascii_case("z")) && PlTool::from_letter_for(c, app.logic_keys()).is_some() => {
            Cmd::Tool(PlTool::from_letter_for(c, app.logic_keys()).expect("checked"))
        }
        Key::Named(NamedKey::Delete) if ctrl => Cmd::DeleteSpace,
        // Ctrl+Alt+Ins (Slice and insert space) is Insert space here: it already slices (spec: ui/playlist-chop.md §2).
        Key::Named(NamedKey::Insert) if ctrl => Cmd::InsertSpace,
        Key::Named(NamedKey::Delete) if !ctrl && !alt && !shift && crate::clip_picker::delete_selected_key(app) => return true,
        Key::Named(NamedKey::Delete) if app.state.playlist.sel.is_empty()
            && (app.state.playlist.header_selection.len() > 1
                || (app.state.playlist.rename_focus == RenameFocus::Track
                    && app.state.playlist.header_selection.contains(&app.state.playlist.track))) => Cmd::TrackDelete(app.state.playlist.track),
        Key::Named(NamedKey::Delete) => Cmd::Delete,
        Key::Named(NamedKey::ArrowUp) if shift => Cmd::ShiftTracks(-1),
        Key::Named(NamedKey::ArrowDown) if shift => Cmd::ShiftTracks(1),
        Key::Named(dir @ (NamedKey::ArrowUp | NamedKey::ArrowDown))
            if alt && !app.state.playlist.sel.is_empty() && app.drag.is_none() => {
            let step = if ctrl { 12 } else { 1 };
            Cmd::Transpose(if *dir == NamedKey::ArrowUp { step } else { -step })
        }
        Key::Named(dir @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) if ctrl => {
            let s = &mut app.state;
            let rows = Rows::new(s);
            let rank = usize::from(rows.rank(s.playlist.track));
            let next = if *dir == NamedKey::ArrowDown {
                rows.order[rank + 1..].iter().find(|&&row| !rows.strip(row))
            } else {
                rows.order[..rank].iter().rev().find(|&&row| !rows.strip(row))
            };
            if let Some(&row) = next {
                s.playlist.track = row;
                crate::attached_mixer::select_lane(s, row);
                app.invalidate();
            }
            return true;
        }
        Key::Named(NamedKey::Home) if !ctrl && !alt => {
            app.state.playlist.pos=0;
            if app.state.song_mode {app.set_song_pos(0,true);}
            return true;
        }
        Key::Named(NamedKey::Enter) if ctrl && !alt && !shift => Cmd::SelectTime,
        Key::Named(NamedKey::Escape) => {
            if close_compound_brush(&mut app.state) {
                app.invalidate();
                return true;
            }
            // Also closes menus and the picker (the global Escape).
            run(app, Cmd::Deselect);
            return false;
        }
        _ => match clip_shortcut(key,ctrl,alt,shift) {Some(cmd)=>cmd,None=>return false},
    };
    if let Some(m) = run(app, cmd) {
        app.state.message = Some(m);
    }
    true
}

/// The timebase changed from `from` to `to` ticks per quarter (`Project::set_ppq` rescaled the project): the song
/// position, clipboard, clip brush and undo steps follow, so nothing of the old timebase comes
/// back (automation data stays, as in the project).
pub fn rescale(s: &mut State, from: u16, to: u16) {
    use os_model::rescale_tick;
    let pl = &mut s.playlist;
    if let Some(editor) = pl.compound_editor.as_mut() { editor.rescale(from, to); }
    pl.pos = rescale_tick(pl.pos, from, to);
    pl.clipboard.iter_mut().for_each(|c| c.rescale(from, to));
    if let Some(c) = &mut pl.brush {
        c.rescale(from, to);
    }
}

/// The plugin window's ▸ menu (spec: ui/plugin-window.md "Docking and the window menu"): FL's entries; Detached and
/// Browse parameters work here, `fill_plugin_window_menu` and `presets::fill_window_menu` enable more. An effect slot's
/// window (`row` an `fx_key`) has no Piano roll and no Channel column, as in the original.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn plugin_window_menu(row: usize, detached: bool, x: f32, y: f32) -> Popup {
    // A container's effect has a slot effect's entries (AQUILA's design: spec plugins/patcher/README.md §4.3).
    let slot = crate::plugins::fx_of(row).is_some() || row >= crate::plugins::MEMBER_KEY;
    let mut items = vec![
        PItem::not_yet("Piano roll"),
        PItem::not_yet("Replace"),
        PItem::not_yet("Delete..."),
        PItem::head("Presets"),
        PItem::not_yet("Presets"),
        PItem::not_yet("Browse presets"),
        PItem::not_yet("Save preset as..."),
        PItem::not_yet("Add to favourites"),
        PItem::not_yet("Display preset name in preset selector").mark(Mark::Check(true)),
        PItem::head("A/B compare"),
        PItem::not_yet("Copy to B"),
        PItem::not_yet("Swap A / B"),
        PItem::head("Parameters"),
        PItem::new("Link all parameters...", Cmd::Remote(crate::remote::RCmd::LinkAll(row))),
        PItem::new("Show all parameters", Cmd::Param(crate::params::PCmd::Browse(row))),
        PItem::head("CPU"),
        PItem::not_yet("Allow threaded processing").mark(Mark::Check(true)),
        PItem::not_yet("Auto-bypass when silent").mark(Mark::Check(false)),
        PItem::sep(),
        PItem::not_yet("Rename, color and icon...").key("F2"),
        PItem::not_yet("Change color..."),
        PItem::not_yet("Random color"),
        PItem::not_yet("Change icon..."),
        // Named for what it does, not checked as in FL: Detach while docked, Attach while detached (owner, 2026-10-18).
        PItem::new(if detached { "Attach" } else { "Detach" }, Cmd::PluginDetach(row, !detached)),
        PItem::col(),
        PItem::head("Channel"),
        PItem::new("Save channel state as...", Cmd::ChannelState(crate::channel_states::CsCmd::Save(row))),
        PItem::new("Browse channel states", Cmd::ChannelState(crate::channel_states::CsCmd::Browse)),
        PItem::sep(),
        PItem::new("Route to free mixer track", Cmd::Rack(crate::rack::RCmd::AssignFree(row))).key("Ctrl+L"),
    ];
    if slot {
        items.remove(0);
        if let Some(c) = items.iter().position(|i| i.col) {
            items.truncate(c);
        }
    }
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Parameter chooser above each track's mute switch. Selecting a source projects its
/// existing clips onto this row; the saved clips and their playback remain unchanged.
fn automation_is_overlaid(s: &State, c: &Clip) -> bool {
    let ClipSource::Channel(ch) = c.source else { return false };
    !c.independent_automation
        && (s.playlist.automation_views.values().any(|&v| v == ch)
            || s.playlist.automation_owners.contains_key(&ch)
            || clips(s).iter().any(|o| o.track == c.track && source_kind(s, o.source) != PickKind::Automation))
}

fn automation_attach_row(s: &State, c: &Clip) -> Option<u16> {
    let ClipSource::Channel(ch) = c.source else { return None };
    if let Some(row) = s.project.automation(ch)
        .and_then(|a| a.targets.iter().filter_map(|&t| automation_destination(s, t)).next())
        .map(|clip| clip.track)
    {
        return Some(row);
    }
    let overlapping = clips(s).iter()
        .filter(|o| source_kind(s, o.source) != PickKind::Automation && o.position < c.end() && o.end() > c.position)
        .min_by_key(|o| (o.track > c.track, o.track.abs_diff(c.track)))
        .map(|o| o.track);
    overlapping.or_else(|| {
        clips(s).iter()
            .filter(|o| source_kind(s, o.source) != PickKind::Automation)
            .min_by_key(|o| (o.track > c.track, o.track.abs_diff(c.track)))
            .map(|o| o.track)
    })
}

fn automation_channels(s: &State, row: u16) -> Vec<u16> {
    use os_model::target::Target as T;
    let mut channels = Vec::new();
    for c in clips(s).iter().filter(|c| c.track == row) {
        match c.source {
            ClipSource::Channel(ch) => channels.push(ch),
            ClipSource::Pattern(n) => if let Some(p) = s.project.pattern(n) { channels.extend(p.notes.iter().map(|n| n.channel)); },
        }
    }
    let mixers: Vec<_> = s.project.channels.iter().filter(|c| channels.contains(&c.index)).map(|c| c.mixer_track).collect();
    let linked = |a: &Automation| a.targets.iter().any(|id| match target::decode(*id) {
        T::ChannelVolume(c) | T::ChannelPan(c) | T::ChannelPitch(c) | T::ChannelParam(c, _) | T::ChannelLevel(c, _) => channels.contains(&c),
        T::MixerVolume(m) | T::MixerPan(m) | T::MixerSeparation(m) | T::MixerEq(m, _, _) | T::MixerStrip(m, _) | T::MixerSend(m, _) | T::SlotOn(m, _) | T::SlotMix(m, _) | T::SlotParam(m, _, _) => mixers.contains(&m),
        _ => false,
    }) || clips(s).iter().any(|c| c.track == row && c.source == ClipSource::Channel(a.channel));
    s.project.automations.iter().filter(|a| linked(a)).map(|a| a.channel).collect()
}

pub fn automation_menu(s: &mut State, row: u16, at: (f32, f32)) {
    let channels = automation_channels(s, row);
    let linked = |a: &Automation| channels.contains(&a.channel) || s.playlist.automation_owners.get(&a.channel) == Some(&row);
    let mut items = Vec::new();
    for connected in [true, false] {
        let autos: Vec<_> = s.project.automations.iter().filter(|a| linked(a) == connected).collect();
        if autos.is_empty() { continue; }
        items.push(PItem::head(if connected { "Linked to this track" } else { "Other automation (assign to this row)" }));
        for a in autos {
            let active=s.playlist.automation_views.get(&row)==Some(&a.channel);
            items.push(PItem::new(source_name(s, ClipSource::Channel(a.channel)), Cmd::TrackAutomation(row, Some(a.channel))).mark(Mark::Check(active)));
        }
    }
    let available=track_automation_controls(s,row);
    if !available.is_empty() {items.push(PItem::sub("Create automation",available));}
    s.playlist.popup = if items.is_empty(){None}else{Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() })};
}

fn clip_channels(s:&State,c:&Clip)->Vec<u16> {
    match c.source {
        ClipSource::Channel(ch) if s.project.automation(ch).is_none()=>vec![ch],
        ClipSource::Pattern(n)=>s.project.pattern(n).map_or_else(Vec::new,|p|p.notes.iter().map(|n|n.channel).collect()),
        _=>Vec::new(),
    }
}
fn clip_matches_target(s: &State, clip: &Clip, target: u32) -> bool {
    use os_model::target::Target as T;
    let channels = clip_channels(s, clip);
    if channels.is_empty() { return false; }
    match target::decode(target) {
        T::ChannelVolume(ch) | T::ChannelPan(ch) | T::ChannelPitch(ch)
        | T::ChannelLevel(ch, _) | T::ChannelParam(ch, _) => channels.contains(&ch),
        T::MixerVolume(m) | T::MixerPan(m) | T::MixerSeparation(m) | T::MixerEq(m, ..)
        | T::MixerStrip(m, _) | T::MixerSend(m, _) | T::SlotOn(m, _) | T::SlotMix(m, _)
        | T::SlotParam(m, ..) => m == 0 || s.project.channels.iter()
            .any(|ch| channels.contains(&ch.index) && ch.mixer_track == m),
        _ => false,
    }
}

fn automation_destination(s:&State,tgt:u32)->Option<Clip> {
    let matches = |clip: &Clip| clip_matches_target(s, clip, tgt);
    s.playlist.sel.iter().filter_map(|&i|clips(s).get(i)).find(|c|matches(c))
        .or_else(||clips(s).iter().find(|c|matches(c)&&c.position<=s.playlist.pos&&c.end()>s.playlist.pos))
        .or_else(||clips(s).iter().find(|c|matches(c))).cloned()
}
fn track_automation_controls(s:&State,row:u16)->Vec<PItem> {
    use crate::knobs::KnobId as K;
    let channels:Vec<_>=clips(s).iter().filter(|c|c.track==row).flat_map(|c|clip_channels(s,c)).collect();
    let mut mixers:Vec<_>=s.project.channels.iter().filter(|c|channels.contains(&c.index)).map(|c|c.mixer_track).collect();
    mixers.sort_unstable();mixers.dedup();
    let mut out=Vec::new();
    for m in mixers {
        let name=crate::mixer::name(s,m);
        let mut add=|label:String,tgt:u32,value:f64|out.push(PItem::new(format!("{name} - {label}"),Cmd::TrackAutomationCreate(row,tgt,format!("{name} - {label}"),value)));
        add("Volume".into(),target::mixer(m,target::MIXER_VOLUME),s.project.mixer.iter().find(|t|t.index==m).and_then(|t|t.volume).unwrap_or(0.8));
        for (label,k,tgt) in [("Pan",K::MixPan(m),target::mixer(m,target::MIXER_PAN)),("Stereo separation",K::MixSep(m),target::mixer(m,target::MIXER_SEPARATION)),("Low cut",K::Strip(m,0),target::strip(m,0)),("Compressor",K::Strip(m,1),target::strip(m,1)),("PRE saturation",K::Strip(m,2),target::strip(m,2)),("Gate",K::Strip(m,3),target::strip(m,3)),("Tame",K::Strip(m,4),target::strip(m,4))] {add(label.into(),tgt,f64::from(s.knob(k)));}
        for (b,label) in ["Low","Mid","High"].iter().enumerate() {for (f,param,suffix) in [(0,target::EQ_GAIN,"gain"),(1,target::EQ_FREQ,"frequency"),(2,target::EQ_WIDTH,"width")] {add(format!("{label} {suffix}"),target::mixer(m,param+b as u8),f64::from(s.knob(K::Eq(m,b as u8,f))));}}
    }
    out
}

#[cfg(test)]
mod unique_audio_tests {
    use super::*;
    #[test]
    fn playlist_audio_clip_appearance_round_trip() {
        let mut app = App::new(None);
        let source = ClipSource::Channel(0);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        let channel = &mut app.state.project.channels[0];
        channel.kind = ChannelKind::AudioClip;
        channel.name = Some("Shared source".into());
        channel.sample_path = Some("sample.wav".into());
        // Deliberately unsorted to exercise the saved Playlist's stable position ordering.
        arr_mut(&mut app.state).clips = vec![Clip::new(192, 192, 1, source), Clip::new(0, 192, 0, source)];
        let menu = clip_menu(&app.state, 0, 0., 0.);
        assert!(menu.items.iter().any(|item| item.cmd == Cmd::ClipRename(0)));
        assert!(menu.items.iter().any(|item| item.cmd == Cmd::ClipColor(0)));
        run(&mut app, Cmd::ClipRename(0));
        app.state.pat_ui.name_box.as_mut().unwrap().text = "Vocal – chorus".into();
        crate::patterns::accept(&mut app.state);
        run(&mut app, Cmd::ClipColor(0));
        assert!(app.state.pat_ui.name_box.as_ref().unwrap().palette);
        crate::patterns::set_color(&mut app.state, 0);
        let s = &mut app.state;
        assert_eq!(clip_name(s, &clips(s)[0]), "Vocal – chorus");
        assert_eq!(clip_name(s, &clips(s)[1]), "Shared source");
        let chosen = clips(s)[0].color.unwrap();
        assert_eq!(clips(s)[1].color, None);
        crate::history::undo(s).unwrap();
        assert_eq!(clips(s)[0].color, None);
        crate::history::redo(s).unwrap();
        assert_eq!(clips(s)[0].color, Some(chosen));
        let file = os_flp::project::create(&s.project).unwrap();
        let back = os_flp::project::load(&os_flp::FlpFile::parse(&file.to_bytes().unwrap()).unwrap()).unwrap();
        let clips = &back.arrangements[0].clips;
        assert_eq!(clips[0].name, None);
        assert_eq!(clips[0].color, None);
        assert_eq!(clips[1].name.as_deref(), Some("Vocal – chorus"));
        assert_eq!(clips[1].color, Some(chosen));
        assert_eq!(clips[0].source, clips[1].source);
        assert_eq!(back.channels[0].name.as_deref(), Some("Shared source"));
    }

    #[test]
    fn make_unique_audio_slice_preserves_trim_and_isolates_settings() {
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        let s=&mut app.state;
        let mut ch=s.project.channels[0].clone();
        ch.index=0;ch.kind=os_model::ChannelKind::AudioClip;
        ch.name=Some("Chopped loop".into());ch.sample_path=Some("loop.wav".into());
        ch.mixer_track=6;
        s.project.channels=vec![ch.clone()];
        let mut slice=Clip::new(384,120,4,ClipSource::Channel(0));
        slice.window=Some((125.0,750.0));
        arr_mut(s).clips=vec![slice.clone(),slice.clone()];
        assert!(clip_menu(s,1,0.0,0.0).items.iter().any(|p|p.label=="Make Unique"&&p.cmd==Cmd::ClipUnique(1)));
        let before=s.project.clone();
        run(&mut app,Cmd::ClipUnique(1));
        let s=&mut app.state;
        let next=s.project.channels.last().unwrap();
        assert_eq!(next.index,1);assert_eq!(next.name.as_deref(),Some("Chopped loop #2"));
        let mut expected=ch.clone();expected.index=1;expected.name=next.name.clone();
        assert_eq!(next,&expected);
        assert_eq!(clips(s)[0],slice);
        let mut unique=slice.clone();unique.source=ClipSource::Channel(1);
        assert_eq!(clips(s)[1],unique);
        let after=s.project.clone();
        crate::history::undo(s);
        assert_eq!(s.project.channels,before.channels);assert_eq!(s.project.arrangements,before.arrangements);
        crate::history::redo(s);
        assert_eq!(s.project.channels,after.channels);assert_eq!(s.project.arrangements,after.arrangements);
        s.project.channels[1].mixer_track=9;
        s.project.channels[1].sample_path=Some("replacement.wav".into());
        assert_eq!(s.project.channels[0],ch);
        let saved=os_flp::project::create(&s.project).unwrap();
        let back=os_flp::project::load(&os_flp::FlpFile::parse(&saved.to_bytes().unwrap()).unwrap()).unwrap();
        assert_eq!(back.channels.len(),2);
        assert_ne!(back.arrangements[0].clips[0].source,back.arrangements[0].clips[1].source);
        assert_eq!(back.arrangements[0].clips[1].window,slice.window);
    }

    #[test]
    fn make_unique_copies_unsaved_lemon_sampler_settings() {
        use serde_json::json;
        for (label, cmd) in [("ClipUnique", Cmd::ClipUnique(1)), ("MakeUnique", Cmd::MakeUnique)] {
            let mut app = App::new(None);
            app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
            app.state.session.plugins = crate::plugins::Plugins::default();
            app.state.session.plugins.available = crate::plugins::builtin();
            let mut ch = app.state.project.channels[0].clone();
            ch.index = 0;
            ch.kind = os_model::ChannelKind::AudioClip;
            ch.name = Some("Vocal".into());
            ch.sample_path = Some("vocal.wav".into());
            app.state.project.channels = vec![ch];
            let clip = Clip::new(0, 120, 0, ClipSource::Channel(0));
            arr_mut(&mut app.state).clips = vec![clip.clone(), clip];
            app.state.playlist.sel = vec![1];
            app.sync_samplers(None);
            assert!(app.state.session.hosted_rows.contains(&0), "{label}: sampler must be hosted");
            let edits = [
                ("envvol_on", json!({ "bool": true })),
                ("envvol_att", json!({ "f32": 0.5 })),
                ("f_cut", json!({ "f32": 0.25 })),
                ("fx_boost", json!({ "f32": 0.5 })),
                ("fx_start", json!({ "f32": 0.25 })),
                ("fx_length", json!({ "f32": 0.6 })),
                ("fx_in", json!({ "f32": 0.25 })),
            ];
            let st = crate::plugins::with_params(&app.state.session.plugins.state(0).unwrap(), &edits).unwrap();
            assert!(app.state.session.plugins.set_state(0, &st));

            run(&mut app, cmd);
            let next = app.state.project.channels.last().unwrap();
            assert_eq!(next.index, 1, "{label}");
            assert!(next.envelopes[os_model::Envelope::VOLUME].enabled, "{label}: volume envelope lost");
            assert_eq!(next.envelopes[os_model::Envelope::VOLUME].attack, 32768, "{label}: attack lost");
            assert_eq!(next.sound.cutoff, 64, "{label}: filter cutoff lost");
            assert_eq!(next.sound.fx.boost, 128, "{label}: boost lost");
            let after = app.state.project.channels.clone();
            assert!(!app.state.project.channels[0].envelopes[os_model::Envelope::VOLUME].enabled, "{label}: source changed");
            crate::history::undo(&mut app.state);
            assert_eq!(app.state.project.channels.len(), 1, "{label}: undo");
            crate::history::redo(&mut app.state);
            assert_eq!(app.state.project.channels, after, "{label}: redo");
        }
    }

    #[test]
    fn make_unique_pattern_still_clones_and_undo_removes_clone() {
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        let original = ClipSource::Pattern(1);
        let new = ClipSource::Pattern(2);
        app.state.project.patterns[0].notes = vec![os_model::Note::step(0, 24)];
        let sibling = Clip::new(384,384,0,original);
        let mut clip = Clip::new(0,48,0,original);
        clip.name = Some("Long drum sequence name".into());
        arr_mut(&mut app.state).clips=vec![clip.clone(),sibling.clone()];
        let patterns=app.state.project.patterns.clone();
        run(&mut app,Cmd::ClipUnique(0));
        assert_eq!(clips(&app.state)[0].source,new);
        assert_eq!(clip_name(&app.state,&clips(&app.state)[0]),"2 · Long drum sequence name");
        assert_eq!(&clips(&app.state)[1],&sibling);
        assert_eq!(app.state.project.pattern(2).unwrap().notes,patterns[0].notes);
        crate::history::undo(&mut app.state);
        assert_eq!(app.state.project.patterns,patterns);
        assert_eq!(clips(&app.state)[0],clip);
        crate::history::redo(&mut app.state);
        assert_eq!(clip_name(&app.state,&clips(&app.state)[0]),"2 · Long drum sequence name");
        run(&mut app,Cmd::ClipUnique(0));
        assert_eq!(clip_name(&app.state,&clips(&app.state)[0]),"3 · Long drum sequence name");
    }
}

// Rendering-only edge interpolation from upstream; this never writes the project.

/// The CPU switches of the plugin in window `key` (a channel row or an `fx_key`; `None`: no plugin there, or a
/// channel that hosts none, a sampler's or an audio clip's).
pub fn plugin_cpu(s: &State, key: usize) -> Option<os_model::PluginCpu> {
    // A container's member: its own (AQUILA's design, `crate::container::Member::cpu`).
    if let Some((t, k, id)) = crate::container::of_key(s, key) {
        return crate::container::member(s, t, k, id).map(|m| m.cpu);
    }
    match crate::plugins::fx_of(key) {
        Some((t, k)) => {
            let m = s.project.mixer.iter().find(|m| m.index == t)?;
            m.slots.get(usize::from(k))?.as_ref().map(|_| m.slot_cpu[usize::from(k)])
        }
        None => s.project.channels.get(key).filter(|c| c.kind == os_model::ChannelKind::Plugin).map(|c| c.misc.cpu),
    }
}

/// Plugin window menu > CPU (spec: ui/plugin-window.md "CPU"): flips Smart disable (`smart`) or Allow threaded processing
/// of the plugin in window `key`, one undo step. Saved with the plugin (event 212's flags); the engine renders the same.
pub fn flip_plugin_cpu(s: &mut State, key: usize, smart: bool) {
    use crate::control::command::Region;
    if plugin_cpu(s, key).is_none() {
        return;
    }
    let flip = |c: &mut os_model::PluginCpu| {
        let b = if smart { &mut c.smart_disable } else { &mut c.threaded };
        *b = !*b;
    };
    let name = if smart { "Auto-bypass when silent" } else { "Threaded processing" };
    if let Some((t, k, id)) = crate::container::of_key(s, key) {
        crate::container::edit_own(s, t, k, id, name, |m| flip(&mut m.cpu));
        return;
    }
    match crate::plugins::fx_of(key) {
        Some((t, k)) => crate::control::edit(s, name, Region::Track(t), |s| {
            if let Some(m) = s.project.mixer.iter_mut().find(|m| m.index == t) {
                flip(&mut m.slot_cpu[usize::from(k)]);
            }
        }),
        None => crate::control::edit(s, name, Region::Channel(key), |s| flip(&mut s.project.channels[key].misc.cpu)),
    }
    s.piano.dirty = true;
}

/// Enables the window menu's entries that act on the window's channel or slot (`key`, a rack row or a `fx_key`; spec:
/// ui/plugin-window.md "Lemon Studio: the channel and slot entries"). A channel's window: Piano roll, Delete...,
/// Rename, color and icon..., Change color... and Random color are the rack's channel menu entries of those names
/// (ui/channel-rack.md §18), the boxes opening at the mouse as the picker's do. An effect slot's window: Replace ▸,
/// Delete... and Rename, color and icon... are the mixer slot menu's (ui/mixer.md §7.2), on that slot whichever track
/// is selected, and so are Change color... ▸ and Random color (the slot's colour). Both: the CPU entries (`fill_cpu`).
pub fn fill_plugin_window_menu(s: &State, key: usize, menu: &mut Popup) {
    use crate::mixer::MCmd;
    use crate::rack::RCmd;
    let set = |it: &mut PItem, cmd: Cmd| {
        it.cmd = cmd;
        it.enabled = true;
    };
    // Every command of a slot's entries runs with its track selected.
    fn on_track(t: u16, items: &mut [PItem]) {
        for it in items.iter_mut() {
            if it.cmd != Cmd::Nothing {
                it.cmd = Cmd::SlotWin(t, Box::new(std::mem::replace(&mut it.cmd, Cmd::Nothing)));
            }
            on_track(t, &mut it.children);
        }
    }
    // A container's effect: Replace ▸ puts another effect in its place (an instrument, another instrument), Delete...
    // removes it from the container. Its own name, colour, icon and CPU switches are a slot's entries on the member
    // (AQUILA's design, spec: plugins/patcher/README.md §4.5), each one undo step, saved with the container.
    if let Some(&(t, k, id)) = s.params.members.get(&key) {
        let Some(list) = crate::container::members(s, t, k) else { return };
        let Some(i) = list.iter().position(|m| m.id == id) else { return };
        let target = if list[i].instrument { crate::plugin_menu::Target::MemberInst(k, i) } else { crate::plugin_menu::Target::Member(k, i) };
        for it in menu.items.iter_mut() {
            match &*it.label {
                "Replace" => {
                    let mut replace = crate::plugin_menu::items(s, target, true);
                    on_track(t, &mut replace);
                    *it = PItem::sub("Replace", replace);
                }
                "Delete..." => set(it, Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::Member(k, i, crate::container::Op::Remove))))),
                "Rename, color and icon..." => set(it, Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::MemberRename(k, i))))),
                "Change color..." => {
                    let mut colors = crate::mixer::color_items(|c| Cmd::Mixer(MCmd::MemberColor(k, i, c)));
                    on_track(t, &mut colors);
                    *it = PItem::sub("Change color...", colors);
                }
                "Random color" => set(it, Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::MemberRandomColor(k, i))))),
                "Change icon..." => *it = PItem::sub("Change icon...", icon_items(s, key)),
                _ => {}
            }
        }
        fill_cpu(s, key, menu);
        return;
    }
    if let Some((t, k)) = crate::plugins::fx_of(key) {
        for it in menu.items.iter_mut() {
            match &*it.label {
                "Replace" => {
                    let mut replace = crate::plugin_menu::items(s, crate::plugin_menu::Target::Fx(Some(k)), true);
                    on_track(t, &mut replace);
                    *it = PItem::sub("Replace", replace);
                }
                "Delete..." => set(it, Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::SlotDelete(k))))),
                "Rename, color and icon..." => set(it, Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::SlotRename(k))))),
                "Change color..." => {
                    let mut colors = crate::mixer::color_items(|c| Cmd::Mixer(MCmd::SlotColor(k, c)));
                    on_track(t, &mut colors);
                    *it = PItem::sub("Change color...", colors);
                }
                "Random color" => set(it, Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::SlotRandomColor(k))))),
                "Change icon..." => *it = PItem::sub("Change icon...", icon_items(s, key)),
                _ => {}
            }
        }
        fill_cpu(s, key, menu);
        return;
    }
    let Some(ch) = s.project.channels.get(key).map(|c| c.index) else { return };
    for it in menu.items.iter_mut() {
        match &*it.label {
            "Piano roll" => set(it, Cmd::Rack(RCmd::PianoRoll(key))),
            "Delete..." => set(it, Cmd::Rack(RCmd::Delete(key))),
            "Rename, color and icon..." => set(it, Cmd::Pick(PickCmd::Rename, ch)),
            "Change color..." => set(it, Cmd::Pick(PickCmd::ChangeColor, ch)),
            "Random color" => set(it, Cmd::Rack(RCmd::RandomColor(key))),
            "Change icon..." => *it = crate::channel_icons::menu(s, crate::channel_icons::Target::Channel(key)),
            _ => {}
        }
    }
    fill_cpu(s, key, menu);
}

/// The window menu's CPU entries, ticked from the plugin's switches; greyed (with the defaults' ticks) for a channel
/// hosting no plugin, as in the original.
fn fill_cpu(s: &State, key: usize, menu: &mut Popup) {
    let Some(c) = plugin_cpu(s, key) else { return };
    for it in menu.items.iter_mut() {
        let (on, smart) = match &*it.label {
            "Allow threaded processing" => (c.threaded, false),
            "Auto-bypass when silent" => (c.smart_disable, true),
            _ => continue,
        };
        it.cmd = Cmd::PluginCpu(key, smart);
        it.enabled = true;
        it.mark = Mark::Check(on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app
    }

    fn sig(pos: u32, num: u8, den: u8) -> TimeMarker {
        TimeMarker { kind: TimeMarker::SIGNATURE, numerator: num, denominator: den, ..TimeMarker::new(pos, &format!("{num}/{den}")) }
    }

    fn lens(s: &State, to: u32) -> Vec<(i32, u32, u32)> {
        Bars::new(s).lines(0, to)
    }

    /// The playlist's bars are the project's (3/8: 144 ticks at PPQ 96), not always four beats; Snap > Bar and the
    /// ruler's bar lines follow, and a time-signature marker of the arrangement starts bars of its own length.
    #[test]
    fn bars_follow_the_time_signature() {
        let mut app = app();
        let s = &mut app.state;
        assert_eq!(lens(s, 800), [(0, 0, 384), (1, 384, 384), (2, 768, 384)], "4/4");
        assert_eq!(snap_ticks(s, Snap::Bar, 0.0), 384);
        // The project's bar: 3 beats of 2 steps = 3/8.
        s.project.bar = Some((3, 2));
        assert_eq!(snap_ticks(s, Snap::Bar, 0.0), 144);
        assert_eq!(lens(s, 300), [(0, 0, 144), (1, 144, 144), (2, 288, 144)], "3/8");
        let b = Bars::new(s);
        assert_eq!((b.floor(300), b.index(300), b.nearest(200.0), b.nearest(230.0)), (288, 2, 144, 288));
        // The snap itself: the nearest bar line, a quarter-bar unit counted from the bar's start.
        s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::Bar);
        let g = PGeom::new(s, Rect::new(0.0, 0.0, 1000.0, 500.0));
        assert_eq!(snap_place(s, &g, 200.0, false), 144);
        assert_eq!(snap_place(s, &g, 230.0, false), 288);
        assert_eq!(snap_down(s, &g, 300.0, false), 288);
        s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::Step);
        assert_eq!(snap_place(s, &g, 300.0, false), 288 + 24 * 1, "a step counted from the bar's start (12 ticks off is half a step)");
        // 4/4 again, a 3/4 marker at bar 3 (tick 768): its bars are 288 ticks and count on from the 3rd.
        s.project.bar = None;
        add_marker(s, sig(768, 3, 4));
        assert_eq!(lens(s, 1400), [(0, 0, 384), (1, 384, 384), (2, 768, 288), (3, 1056, 288), (4, 1344, 288)]);
        let b = Bars::new(s);
        assert_eq!((b.floor(800), b.index(1100), b.index(100)), (768, 3, 0));
        s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::Bar);
        let g = PGeom::new(s, Rect::new(0.0, 0.0, 1000.0, 500.0));
        assert_eq!(snap_place(s, &g, 1000.0, false), 1056);
        // A marker inside a bar cuts it short and starts new bars there; one at 0 sets the first bar.
        s.project.arrangement_mut().unwrap().markers.clear();
        add_marker(s, sig(1000, 3, 4));
        assert_eq!(lens(s, 1290), [(0, 0, 384), (1, 384, 384), (2, 768, 232), (3, 1000, 288), (4, 1288, 288)]);
        s.project.arrangement_mut().unwrap().markers.clear();
        add_marker(s, sig(0, 5, 8));
        assert_eq!(lens(s, 500)[0], (0, 0, 240));
    }

    /// A solo belongs to the arrangement it was made in: shown another one, soloing there starts afresh rather than
    /// putting the first arrangement's track states on this one's tracks.
    #[test]
    fn a_solo_stays_with_its_arrangement() {
        use crate::prefs::{set_check, RESTORE_AFTER_SOLO};
        set_check(&RESTORE_AFTER_SOLO, true);
        let mut app = app();
        let s = &mut app.state;
        arr_mut(s).tracks[3].enabled = false;
        toggle_solo(s, 0);
        let mut other = s.project.arrangement().cloned().expect("an arrangement");
        other.tracks.iter_mut().for_each(|t| t.enabled = true);
        other.number += 1;
        let n = other.number;
        s.project.arrangements.push(other);
        show_arrangement(s, n);
        toggle_solo(s, 5);
        assert!(arr_mut(s).tracks.iter().enumerate().all(|(k, t)| t.enabled == (k == 5)), "a fresh solo of track 5");
        toggle_solo(s, 5);
        assert!(arr_mut(s).tracks.iter().all(|t| t.enabled), "this arrangement's own states come back, track 3 on");
    }

    /// The clip brush (issue #381, as FL draws): a clicked clip is the template of the next clips of its source, its
    /// window, fades and gain too, not its mute, group or selection; a resized clip, as it ends up, is one too. Picking
    /// its source in the picker keeps only its length and window, and another source's clip is drawn fresh.
    #[test]
    fn drawn_clips_copy_the_last_clicked_clip() {
        let mut app = app();
        let grid = Rect::new(0.0, 0.0, 1000.0, 500.0);
        let s = &mut app.state;
        let ch = s.project.channels[1].index;
        let audio = ClipSource::Channel(ch);
        let mut t = Clip { window: Some((200.0, 1584.0)), muted: true, ..Clip::new(0, 288, 0, audio) };
        t.set_fade_in(Some((300.0, -4.8)));
        t.set_fade_out(Some((250.0, 0.0)));
        t.set_gain(1.3);
        t.set_group(2);
        t.raw[19] |= CLIP_SELECTED;
        let p = Clip { window: Some((96.0, 288.0)), ..Clip::new(0, 192, 2, ClipSource::Pattern(1)) };
        arr_mut(s).clips = vec![t.clone(), p.clone()];
        s.playlist.tool = PlTool::Draw;
        let g = PGeom::new(s, grid);
        let bar = g.bar_w;
        let press = |app: &mut App, x: f32, y: f32| {
            app.mouse = (x, y);
            press_grid(app, grid, false);
            if let Some(Drag::Pl(d)) = app.drag.take() {
                drag_end(app, d, grid);
            }
            clips(&app.state).len() - 1
        };
        let on = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let empty = |track: u16| (bar * 4.0 + 2.0, g.y_of(track) + 4.0);

        let (x, y) = on(g.clip_rect(&t));
        press(&mut app, x, y);
        assert_eq!(app.state.playlist.source, Some(audio), "the clicked clip's source is current");
        let (x, y) = empty(1);
        let n = press(&mut app, x, y);
        let c = &clips(&app.state)[n];
        assert_eq!((c.source, c.track, c.length, c.window), (audio, 1, 288, Some((200.0, 1584.0))), "its length and window");
        assert_eq!((c.fade_in(), c.fade_out(), c.gain()), (t.fade_in(), t.fade_out(), 1.3), "its fades and gain");
        assert!(!c.muted && c.group() == 0 && c.raw[19] & CLIP_SELECTED == 0, "not its mute, group or selection");
        assert_eq!(c.position, 4 * ref_bar(&app.state));

        // A clip showing its whole pattern: the clips drawn after the pattern grew show all of it as well.
        let whole = Clip::new(0, source_len(&app.state, ClipSource::Pattern(1)), 7, ClipSource::Pattern(1));
        arr_mut(&mut app.state).clips.push(whole.clone());
        let (x, y) = on(g.clip_rect(&whole));
        press(&mut app, x, y);
        let two = 2 * ref_bar(&app.state).max(whole.length);
        let pat = app.state.project.patterns.iter_mut().find(|p| p.number == 1).expect("pattern 1");
        pat.length = Some(two);
        let (x, y) = empty(8);
        let n = press(&mut app, x, y);
        assert_eq!(clips(&app.state)[n].length, two, "the pattern's new length");
        arr_mut(&mut app.state).clips.truncate(3);

        let (x, y) = on(g.clip_rect(&p));
        press(&mut app, x, y);
        let (x, y) = empty(3);
        let n = press(&mut app, x, y);
        let c = &clips(&app.state)[n];
        assert_eq!((c.source, c.length, c.window), (ClipSource::Pattern(1), 192, Some((96.0, 288.0))), "a pattern clip's window");

        // The picker: the brush's source keeps its length and window; another source is drawn whole.
        pick_source(&mut app.state, audio);
        assert_eq!(app.state.playlist.brush, None, "another source's pick drops the brush");
        let (x, y) = empty(4);
        let n = press(&mut app, x, y);
        let c = &clips(&app.state)[n];
        assert_eq!((c.length, c.window), (source_len(&app.state, audio), None), "a fresh clip");
        let (x, y) = on(g.clip_rect(&clips(&app.state)[2]));
        press(&mut app, x, y);
        pick_source(&mut app.state, audio);
        let (x, y) = empty(5);
        let n = press(&mut app, x, y);
        let c = &clips(&app.state)[n];
        assert_eq!((c.length, c.window), (288, Some((200.0, 1584.0))), "the same source's pick keeps the length and window");
        assert_eq!((c.fade_in(), c.fade_out()), (None, None), "but not the fades");

        // A resize (its press made the clip's source current): the clip as it ends up.
        let i = 3;
        let r = clips(&app.state)[i].clone();
        app.state.playlist.source = Some(r.source);
        arr_mut(&mut app.state).clips[i].length = 96;
        drag_end(&mut app, PlDrag::ResizeR { x0: 0.0, orig: vec![(i, r)], scroll_x: 0.0 }, grid);
        let (x, y) = empty(6);
        let n = press(&mut app, x, y);
        let c = &clips(&app.state)[n];
        assert_eq!((c.source, c.length), (ClipSource::Pattern(1), 96), "the resized clip's length");
    }

    /// A song at 90 BPM that goes on at 180 from bar 9, and so many seconds of sound on row 0 from `bar` on.
    fn faster_from_bar_nine(name: &str, secs: usize, bar: u32) -> (App, std::path::PathBuf) {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.tempo = 90.;
        let s = &mut app.state;
        let bar_ticks = s.project.bar_ticks();
        arr_mut(s).clips.clear();
        arr_mut(s).timeline.tempo = vec![os_model::timeline::TempoPoint { tick: 8 * bar_ticks, bpm: 180., ramp: false, ramp_end: None }];
        let path = std::env::temp_dir().join(format!("aquila-tempo-track-{name}-{}.wav", std::process::id()));
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 6000, &vec![0.25; secs * 12000]).unwrap();
        s.playlist.controls.zero_crossing = false;
        add_audio_clip_as(s, &path.to_string_lossy(), 0, (bar - 1) * bar_ticks, "Arranger edit").unwrap();
        (app, path)
    }

    /// An audio clip lasts its seconds by the Tempo track: dropped, cut, trimmed, slipped and stretched it is as long as
    /// what it plays, and each piece goes on where the one before it stopped.
    #[test]
    fn audio_clips_last_their_seconds_by_the_tempo_track() {
        // Two bars at 90 and eight at 180.
        let (mut app, path) = faster_from_bar_nine("clips", 16, 7);
        let s = &mut app.state;
        let bar = s.project.bar_ticks();
        let whole = clips(s)[0].clone();
        assert_eq!((whole.position, whole.length, whole.window), (6 * bar, 10 * bar, None));
        assert!(!fit_audio(s));
        let map = s.project.tempo_map(90.);
        let at = |tick: u32| (map.seconds(f64::from(tick)) - map.seconds(f64::from(6 * bar))) * 1000.;
        let near = |a: (f64, f64), b: (f64, f64)| assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6, "{a:?} for {b:?}");
        for cut in [7 * bar + 100, 8 * bar, 9 * bar + 50] {
            let right = split(s, 0, cut).unwrap();
            for (i, from, to) in [(0, 6 * bar, cut), (right, cut, 16 * bar)] {
                let c = &clips(s)[i];
                assert_eq!((c.position, c.end()), (from, to));
                near(c.window.unwrap(), (at(from), at(to)));
            }
            assert!(!fit_audio(s), "the pieces are as long as they last");
            arr_mut(s).clips = vec![whole.clone()];
        }
        resize_right(s, 0, &whole, 3 * bar);
        near(clips(s)[0].window.unwrap(), (0., at(9 * bar)));
        assert!(!fit_audio(s) && clips(s)[0].length == 3 * bar);
        let short = clips(s)[0].clone();
        resize_right(s, 0, &short, 10 * bar);
        near(clips(s)[0].window.unwrap(), (0., 16000.));
        resize_left(s, 0, &whole, i64::from(2 * bar + 96));
        let trimmed = clips(s)[0].clone();
        assert_eq!((trimmed.position, trimmed.end()), (8 * bar + 96, 16 * bar));
        near(trimmed.window.unwrap(), (at(8 * bar + 96), 16000.));
        assert!(!fit_audio(s));
        // Back to its first sound, and no further.
        resize_left(s, 0, &trimmed, -i64::from(8 * bar));
        assert_eq!(clips(s)[0].position, 6 * bar);
        near(clips(s)[0].window.unwrap(), (0., 16000.));
        // A beat later inside a clip that lies at 180: a third of a second.
        arr_mut(s).clips = vec![trimmed.clone()];
        slip(s, 0, &trimmed, 96);
        let (from, to) = trimmed.window.unwrap();
        near(clips(s)[0].window.unwrap(), (from - 1000. / 3., to - 1000. / 3.));
        assert!(!fit_audio(s));
        // Its fades are drawn by the same clock, and what plays it alone goes by the song's own tempo.
        arr_mut(s).clips[0].set_fade_in(Some((1000., 0.)));
        let c = clips(s)[0].clone();
        let g = PGeom::new(s, Rect::new(0., 0., 4000., 400.));
        assert!((fade_xs(s, &g, &c).0 - g.body(&c).x - 288. * g.ppt).abs() <= 1., "three beats");
        assert_eq!(length_out_of_place(s, &whole), 6 * bar);
        arr_mut(s).clips = vec![whole.clone()];
        make_unique_sample(s, 0);
        assert!(!fit_audio(s) && clips(s)[0].length == 10 * bar, "all of it is in the new file");
        let made = s.project.channels.last().unwrap().sample_path.clone().unwrap();
        std::fs::remove_file(made).unwrap();

        // Stretched, it still lasts seconds: at 180 throughout, twice as many bars are twice the time.
        arr_mut(s).clips = vec![Clip { position: 8 * bar, length: 12 * bar, ..whole.clone() }];
        assert!(!fit_audio(s));
        let c = clips(s)[0].clone();
        let ClipSource::Channel(ch) = c.source else { panic!() };
        s.playlist.stretch_base = vec![(ch, s.project.channel(ch).unwrap().sound.stretch_multiplier())];
        assert!(stretch_clip(s, 0, &c, c.position, 24 * bar));
        assert_eq!((clips(s)[0].length, s.project.channel(ch).unwrap().sound.stretch_multiplier()), (24 * bar, 2.));
        assert!(!fit_audio(s));
        // A sample fitted to beats keeps them wherever it is.
        s.project.channels.iter_mut().find(|c| c.index == ch).unwrap().sound.set_stretch_time(16.);
        assert!(fit_audio(s) && clips(s)[0].length == 4 * bar);
        std::fs::remove_file(path).unwrap();
    }

    /// Songs saved before audio clips followed the Tempo track open as they were heard through the hosted sampler:
    /// past a faster point a whole clip or a faded trimmed clip stopped at its drawn end, while an unfaded trimmed clip
    /// played to its trim or to the song's end. A clip pitched down an octave had played half its sample by then. A song
    /// saved since opens as it is.
    #[test]
    fn older_songs_with_tempo_points_open_as_they_were_heard() {
        let (mut app, path) = faster_from_bar_nine("older", 16, 9);
        let dir = tempfile::tempdir().unwrap();
        let s = &mut app.state;
        let bar = s.project.bar_ticks();
        let new = clips(s)[0].clone();
        assert_eq!(new.length, 12 * bar);
        let old = |position, window: Option<(f64, f64)>, reversed: bool, fade_out: Option<(f32, f32)>, pitch: i32| {
            let mut c = Clip { position, window, ..new.clone() };
            c.length = window.map_or(6 * bar, |(a, b)| ((b - a) / 1000. * 144.).round() as u32);
            c.set_reversed(reversed);
            c.set_fade_out(fade_out);
            c.set_pitch_cents(pitch);
            c
        };
        let clips_then = [
            old(0, None, false, None, 0),
            old(8 * bar, None, false, None, 0),
            old(14 * bar, Some((4000., 12000.)), false, None, 0),
            old(14 * bar, Some((4000., 12000.)), false, Some((100., 0.)), 0),
            old(20 * bar, Some((4000., 12000.)), true, None, 0),
            old(8 * bar, None, false, None, -1200),
        ];
        let open = |app: &mut App, file: &std::path::Path| {
            app.save_to(file.to_path_buf());
            let mut back = App::new(None);
            back.state.session.plugins = crate::plugins::Plugins::default();
            back.state.session.plugins.available = crate::plugins::builtin();
            back.state.session.plugins.set_rate(48000);
            back.open(file.to_path_buf());
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while back.loading() {
                back.plugin_tick();
                assert!(std::time::Instant::now() < until, "{:?}", back.state.message);
            }
            back.tick();
            back
        };
        arr_mut(s).clips = clips_then.to_vec();
        let back = open(&mut app, &dir.path().join("Older.lmn"));
        let found = |app: &App| clips(&app.state).iter().map(|c| (c.position, c.length, c.window.map(|(a, b)| (a.round(), b.round())), c.pitch_cents())).collect::<Vec<_>>();
        let expected = [
            (0, 6 * bar, None, 0),
            (8 * bar, 6 * bar, Some((0., 8000.)), 0),
            // Half as much of the sample as the clip above in the same time.
            (8 * bar, 6 * bar, Some((0., 4000.)), -1200),
            // Unfaded trimmed clip played past its old 3-bar box to the end of its trim at bar 20.
            (14 * bar, 6 * bar, Some((4000., 12000.)), 0),
            // Faded trimmed clip faded to silence at its old 3-bar box end.
            (14 * bar, 3 * bar, Some((4000., 8000.)), 0),
            // Reversed trimmed clip hit the song's end at bar 23.
            (20 * bar, 3 * bar, Some((8000., 12000.)), 0),
        ];
        assert_eq!(found(&back), expected);
        assert!(!back.unsaved(), "opening is no edit");
        arr_mut(&mut app.state).clips = vec![new];
        let back = open(&mut app, &dir.path().join("Newer.lmn"));
        assert_eq!(found(&back), [(8 * bar, 12 * bar, None, 0)]);
        std::fs::remove_file(path).unwrap();
    }

    /// Audio clips have independent Playlist names; renaming one preserves the shared rack channel.
    #[test]
    fn renaming_an_audio_clip_preserves_its_channel() {
        let mut app = app();
        let ch = app.state.project.channels[1].index;
        let original = app.state.project.channels[1].name.clone();
        arr_mut(&mut app.state).clips.push(Clip::new(0, 96, 0, ClipSource::Channel(ch)));
        let i = clips(&app.state).len() - 1;
        assert_eq!(run(&mut app, Cmd::ClipRename(i)), None);
        let b = app.state.pat_ui.name_box.as_mut().expect("the clip's name box opens");
        assert_eq!(b.target, crate::patterns::BoxTarget::AudioClip(i));
        b.text = "Vocals".into();
        crate::patterns::accept(&mut app.state);
        assert_eq!(clips(&app.state)[i].name.as_deref(), Some("Vocals"));
        assert_eq!(app.state.project.channels[1].name, original);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(clips(&app.state)[i].name, None);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(clips(&app.state)[i].name.as_deref(), Some("Vocals"));
    }

    /// TOOLS ▸ Lock / Unlock all tracks (AQUILA's design): a track whose clips share one source is locked to it
    /// and Draw places that source there whatever is current; a track of mixed sources stays free; each is one undo
    /// step, and one that changes nothing makes none.
    #[test]
    fn lock_tracks_to_their_clips() {
        let mut app = app();
        let s = &mut app.state;
        arr_mut(s).clips.clear();
        let (p1, p2) = (ClipSource::Pattern(1), ClipSource::Pattern(2));
        arr_mut(s).clips.extend([Clip::new(0, 96, 0, p1), Clip::new(384, 96, 0, p1), Clip::new(0, 96, 1, p1), Clip::new(96, 96, 1, p2)]);
        s.playlist.source = Some(p2);
        let steps = s.history.len();
        assert_eq!(run(&mut app, Cmd::LockClips(true)).as_deref(), Some("Locked 1 track(s) to their clips; 1 with clips of several sources left unlocked"));
        let s = &mut app.state;
        assert_eq!((track_info(s, 0).unwrap().clip_lock, track_info(s, 1).unwrap().clip_lock), (Some(p1), None));
        assert_eq!((source_for(s, 0), source_for(s, 1), source_for(s, 2)), (p1, p2, p2));
        let i = place(s, 0, 768);
        assert_eq!(clips(s)[i].source, p1, "Draw on a locked track places its source");
        let i = place(s, 2, 0);
        assert_eq!(clips(s)[i].source, p2);
        assert_eq!(s.history.len(), steps + 1);
        assert_eq!(run(&mut app, Cmd::LockClips(false)).as_deref(), Some("Unlocked 1 track(s)"));
        assert!(track_info(&app.state, 0).unwrap().clip_lock.is_none());
        let steps = app.state.history.len();
        assert_eq!(run(&mut app, Cmd::LockClips(false)).as_deref(), Some("No track is locked to a clip"));
        assert_eq!(app.state.history.len(), steps, "nothing to unlock: no step");
        crate::history::undo(&mut app.state);
        assert_eq!(track_info(&app.state, 0).unwrap().clip_lock, Some(p1), "undo brings the lock back");
    }

    fn entry<'a>(m: &'a Popup, label: &str) -> &'a PItem {
        m.items.iter().find(|i| i.label == label && !i.head).expect(label)
    }

    /// The picker's Chokes itself is the rack's (ui/channel-rack.md §18): ticked while the channel cuts itself, ticking
    /// takes the lowest free cut group, unticking clears it, and each is one undo step.
    #[test]
    fn picker_cut_itself() {
        let mut app = app();
        app.state.project.channels[0].kind = os_model::ChannelKind::AudioClip;
        let ch = app.state.project.channels[0].index;
        let it = |app: &App| entry(&pick_menu(&app.state, ch, 0.0, 0.0), "Chokes itself").clone();
        assert!(it(&app).enabled);
        assert_eq!(it(&app).mark, Mark::Check(false));
        let cmd = it(&app).cmd;
        run(&mut app, cmd);
        let m = &app.state.project.channels[0].misc;
        assert_eq!((m.cut, m.cut_by), (1, 1));
        assert_eq!(it(&app).mark, Mark::Check(true));
        let cmd = it(&app).cmd;
        run(&mut app, cmd);
        let m = &app.state.project.channels[0].misc;
        assert_eq!((m.cut, m.cut_by), (0, 0));
        crate::history::undo(&mut app.state);
        assert_eq!(it(&app).mark, Mark::Check(true), "one undo step");
    }

    /// Edit sample... (AQUILA's design): greyed without a sample; with one, the sample goes into Tesla on the
    /// master track.
    #[test]
    fn picker_edit_sample_opens_tesla() {
        let mut app = app();
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.project.channels[0].kind = os_model::ChannelKind::AudioClip;
        app.state.project.channels[0].sample_path = None;
        let ch = app.state.project.channels[0].index;
        assert!(!entry(&pick_menu(&app.state, ch, 0.0, 0.0), "Edit sample...").enabled, "no sample");
        let dir = std::env::temp_dir().join(format!("ls_edit_sample_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Tone.wav");
        let tone = tesla::sample::Sample::from_channels(44100, vec![vec![0.25; 4410], vec![-0.25; 4410]], tesla::sample::Format::Int16);
        std::fs::write(&file, tesla::wav::write(&tone, tesla::wav::Depth::Own)).unwrap();
        app.state.project.channels[0].sample_path = Some(file.to_string_lossy().into_owned());
        let it = entry(&pick_menu(&app.state, ch, 0.0, 0.0), "Edit sample...").clone();
        assert!(it.enabled);
        assert_eq!(run(&mut app, it.cmd).as_deref(), Some("Tone.wav is in the audio editor"));
        let Some(crate::mixer::FxReq::Create { track: 0, state: Some(st), .. }) = app.state.mixer.pending.last().cloned() else {
            panic!("{:?}", app.state.mixer.pending)
        };
        let saved = tesla::state::from_plugin_state(&st).unwrap();
        assert_eq!((saved.sample.frames(), saved.sample.rate), (4410, 44100));
        assert_eq!(std::path::PathBuf::from(&saved.path), file);
        assert_eq!(app.state.project.channels[0].sample_path.as_deref(), Some(file.to_string_lossy().as_ref()), "the channel keeps its sample");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A channel's plugin window menu: Piano roll, Delete..., Rename, color and icon..., Change color... and Random
    /// color are the rack's channel entries.
    #[test]
    fn channel_window_menu_entries() {
        use crate::app::Win;
        let mut app = app();
        let mut m = plugin_window_menu(1, false, 0.0, 0.0);
        fill_plugin_window_menu(&app.state, 1, &mut m);
        for label in ["Piano roll", "Delete...", "Rename, color and icon...", "Change color...", "Random color"] {
            assert!(entry(&m, label).enabled, "{label}");
        }
        // Every entry of the menu's channel part works now.
        assert_eq!(entry(&m, "Link all parameters...").cmd, Cmd::Remote(crate::remote::RCmd::LinkAll(1)));
        assert_eq!(entry(&m, "Save channel state as...").cmd, Cmd::ChannelState(crate::channel_states::CsCmd::Save(1)));
        assert_eq!(entry(&m, "Browse channel states").cmd, Cmd::ChannelState(crate::channel_states::CsCmd::Browse));
        let icons = entry(&m, "Change icon...");
        assert!(icons.children.iter().any(|i| i.label == "None"), "clears the icon");
        assert!(icons.children.iter().any(|i| i.label == "Vocals"), "picture icons");
        assert!(icons.children.iter().any(|i| i.label == "Star"), "symbol icons");
        run(&mut app, entry(&m, "Piano roll").cmd.clone());
        assert!(app.state.shown(Win::PianoRoll));
        assert_eq!(app.state.selected_channel, 1);
        let before = app.state.project.channels[1].color;
        run(&mut app, entry(&m, "Random color").cmd.clone());
        assert_ne!(app.state.project.channels[1].color, before);
        run(&mut app, entry(&m, "Rename, color and icon...").cmd.clone());
        assert!(app.state.pat_ui.name_box.is_some(), "the name box opens");
        app.state.pat_ui.name_box = None;
        run(&mut app, entry(&m, "Change color...").cmd.clone());
        assert!(app.state.pat_ui.name_box.as_ref().is_some_and(|b| b.palette), "with its palette");
        app.state.pat_ui.name_box = None;
        run(&mut app, entry(&m, "Delete...").cmd.clone());
        assert!(app.state.rack.pending_delete.is_some() || app.state.rack.delete_now.is_some(), "asks first");
    }

    /// An effect slot's window menu: Replace ▸, Delete... and Rename, color and icon... act on that slot, whichever
    /// mixer track is selected; the channel entries stay greyed.
    #[test]
    fn slot_window_menu_entries() {
        let mut app = app();
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        let (t, k) = (3u16, 2u8);
        crate::mixer::track_mut(&mut app.state, t).unwrap().slots[usize::from(k)] = Some(crate::plugins::new_slot("Test FX"));
        app.state.selected_mixer = 5;
        let key = crate::plugins::fx_key(t, k);
        let mut m = plugin_window_menu(key, false, 0.0, 0.0);
        fill_plugin_window_menu(&app.state, key, &mut m);
        // As in the original: no Piano roll and no Channel column.
        for label in ["Piano roll", "Save channel state as...", "Browse channel states", "Route to free mixer track"] {
            assert!(!m.items.iter().any(|i| i.label == label), "{label}");
        }
        assert!(!m.items.iter().any(|i| i.col));
        assert_eq!(entry(&m, "Link all parameters...").cmd, Cmd::Remote(crate::remote::RCmd::LinkAll(key)));
        // Change icon... ▸: the slot's icon, its window's title draws it.
        let star = entry(&m, "Change icon...").children.iter().find(|i| i.label == "Star").unwrap().cmd.clone();
        run(&mut app, star);
        assert_eq!(window_icon(&app.state.project, key), Some(crate::icons::Icon::Star));
        // Change color... ▸ and Random color: the slot's colour, on that slot.
        let change = entry(&m, "Change color...");
        assert!(change.enabled && change.children.len() > 1);
        let red = change.children.iter().find(|i| i.cmd != Cmd::Nothing && i.label != change.children[0].label).unwrap().cmd.clone();
        run(&mut app, red);
        let c = crate::mixer::slot_color(&app.state, t, k);
        assert!(c.is_some(), "a colour on slot {k} of track {t}");
        run(&mut app, entry(&m, "Random color").cmd.clone());
        assert!(crate::mixer::slot_color(&app.state, t, k).is_some_and(|r| Some(r) != c));
        app.state.selected_mixer = 5;
        // Replace ▸: the effects, into this slot.
        fn leaf(items: &[PItem]) -> Option<&PItem> {
            items.iter().find_map(|i| if i.children.is_empty() { matches!(i.cmd, Cmd::SlotWin(_, ref inner) if matches!(**inner, Cmd::Plugin(crate::plugin_menu::PlugCmd::Effect { .. }))).then_some(i) } else { leaf(&i.children) })
        }
        let replace = entry(&m, "Replace");
        assert!(replace.enabled && !replace.children.is_empty());
        let Some(Cmd::SlotWin(3, inner)) = leaf(&replace.children).map(|i| i.cmd.clone()) else { panic!("an effect to pick") };
        assert!(matches!(*inner, Cmd::Plugin(crate::plugin_menu::PlugCmd::Effect { slot: Some(2), .. })), "{inner:?}");
        run(&mut app, entry(&m, "Rename, color and icon...").cmd.clone());
        assert_eq!(app.state.playlist.edit.as_ref().map(|e| e.target.clone()), Some(EditTarget::SlotName(t, k)));
        app.state.playlist.edit = None;
        run(&mut app, entry(&m, "Delete...").cmd.clone());
        assert!(crate::mixer::track(&app.state, t).unwrap().slots[usize::from(k)].is_none(), "the slot is cleared");
        assert_eq!(app.state.selected_mixer, 5, "the selection stays");
        crate::history::undo(&mut app.state);
        assert!(crate::mixer::track(&app.state, t).unwrap().slots[usize::from(k)].is_some(), "one undo step");
    }

    /// Change icon... (AQUILA's design, ui/plugin-window.md "Change icon"): the picker's and the window menu's
    /// submenu set the channel's icon, ticked there; the picker item and the clips draw it, it follows the channel when
    /// rows move, None clears it.
    #[test]
    fn change_icon() {
        let mut app = app();
        { let s = &mut app.state.session; s.control.settle(&mut s.project); }
        app.state.project.channels[0].kind = os_model::ChannelKind::AudioClip;
        let ch = app.state.project.channels[0].index;
        let menu = |app: &App| entry(&pick_menu(&app.state, ch, 0.0, 0.0), "Change icon...").clone();
        let m = menu(&app);
        assert!(m.enabled && m.children[0].label == "None" && m.children[0].mark == Mark::Radio(true));
        let star = m.children.iter().find(|i| i.label == "Star").unwrap().cmd.clone();
        run(&mut app, star);
        assert_eq!(window_icon(&app.state.project, 0), Some(crate::icons::Icon::Star));
        assert_eq!(menu(&app).children.iter().find(|i| i.label == "Star").unwrap().mark, Mark::Check(true));
        // The window menu shows the same choice.
        let mut w = plugin_window_menu(0, false, 0.0, 0.0);
        fill_plugin_window_menu(&app.state, 0, &mut w);
        assert_eq!(entry(&w, "Change icon...").children.iter().find(|i| i.label == "Star").unwrap().mark, Mark::Check(true));
        // It belongs to the channel, not the row.
        app.state.project.channels.swap(0, 1);
        assert_eq!(window_icon(&app.state.project, 1), Some(crate::icons::Icon::Star));
        assert_eq!(window_icon(&app.state.project, 0), None);
        run(&mut app, Cmd::SetIcon(1, None));
        assert!(icons(&app.state.project).is_empty());
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some(crate::channel_icons::CHANGE));
        assert_eq!(window_icon(&app.state.project, 1), Some(crate::icons::Icon::Star), "one undo step");
    }

    /// The window menu's CPU entries (ui/plugin-window.md "CPU"): ticked from the plugin's switches, each flip one undo
    /// step, for a plugin channel and an effect slot (whose switches follow it when it moves); greyed for a sampler.
    #[test]
    fn window_menu_cpu_switches() {
        let mut app = app();
        let menu = |app: &App, key: usize| {
            let mut m = plugin_window_menu(key, false, 0.0, 0.0);
            fill_plugin_window_menu(&app.state, key, &mut m);
            m
        };
        { let s = &mut app.state.session; s.control.settle(&mut s.project); }
        app.state.project.channels[1].kind = os_model::ChannelKind::Sampler;
        for label in ["Allow threaded processing", "Auto-bypass when silent"] {
            assert!(!entry(&menu(&app, 1), label).enabled, "{label}: a sampler hosts no plugin");
        }
        app.state.project.channels[1].kind = os_model::ChannelKind::Plugin;
        let m = menu(&app, 1);
        assert_eq!(entry(&m, "Allow threaded processing").mark, Mark::Check(true));
        assert_eq!(entry(&m, "Auto-bypass when silent").mark, Mark::Check(false));
        run(&mut app, entry(&m, "Auto-bypass when silent").cmd.clone());
        let cpu = app.state.project.channels[1].misc.cpu;
        assert_eq!((cpu.threaded, cpu.smart_disable), (true, true));
        assert_eq!(entry(&menu(&app, 1), "Auto-bypass when silent").mark, Mark::Check(true));
        assert!(crate::history::edit_label(&app.state, false).to_lowercase().contains("auto-bypass when silent"), "the step's name");
        crate::history::undo(&mut app.state);
        assert!(!app.state.project.channels[1].misc.cpu.smart_disable, "one undo step");

        let (t, k) = (3u16, 2u8);
        crate::mixer::track_mut(&mut app.state, t).unwrap().slots[usize::from(k)] = Some(crate::plugins::new_slot("Test FX"));
        let key = crate::plugins::fx_key(t, k);
        let cmd = entry(&menu(&app, key), "Allow threaded processing").cmd.clone();
        run(&mut app, cmd);
        assert!(!crate::mixer::track(&app.state, t).unwrap().slot_cpu[usize::from(k)].threaded);
        assert_eq!(entry(&menu(&app, key), "Allow threaded processing").mark, Mark::Check(false));
        app.state.selected_mixer = t;
        run(&mut app, Cmd::Mixer(crate::mixer::MCmd::SlotMove(k, 1)));
        let m = crate::mixer::track(&app.state, t).unwrap();
        assert_eq!((m.slot_cpu[2].threaded, m.slot_cpu[3].threaded), (true, false), "the switches follow the plugin");
        crate::history::undo(&mut app.state);
        crate::history::undo(&mut app.state);
        assert!(crate::mixer::track(&app.state, t).unwrap().slot_cpu.iter().all(|c| c.threaded));
    }

    #[test]
    fn clicking_an_audio_clip_selects_it_and_empty_selection_commands_refuse() {
        let mut app = app();
        app.set_design(os_theme::design::Design::Lemon, false);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("Loop.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48_000, &[0.25; 96_000]).unwrap();
        let bar = bar(&app.state);
        arr_mut(&mut app.state).clips.clear();
        let audio = drop_audio_clip(&mut app.state, wav.to_str().unwrap(), 0, 0).unwrap();
        arr_mut(&mut app.state).clips.push(Clip::new(0, bar, 1, ClipSource::Pattern(1)));
        app.state.playlist.sel.clear();
        app.state.playlist.tool = PlTool::Paint;
        let mut c = os_ui::Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut c, None);
        let grid = app.pl_grid().unwrap();
        let rect = PGeom::new(&app.state, grid).clip_rect(&clips(&app.state)[audio]);
        app.mouse = (rect.cx(), rect.cy());
        press_grid(&mut app, grid, false);
        app.drag = None;
        app.paint(&mut c, None);
        if let Ok(out) = std::env::var("AQUILA_P3_SHOT") {
            let _ = std::fs::create_dir_all(&out);
            c.pixmap.save_png(std::path::Path::new(&out).join("audio-click.png")).unwrap();
        }
        assert_eq!(app.state.playlist.sel, vec![audio], "clicking an audio clip with the brush selects it");
        // Duplicate copies only the selected audio clip, not the whole song.
        assert_eq!(run(&mut app, Cmd::Duplicate), None);
        assert_eq!(clips(&app.state).len(), 3);
        assert_eq!(clips(&app.state)[2].source, clips(&app.state)[audio].source);
        // Empty selection: Duplicate, Mute and Shift+arrows do nothing and say so.
        app.state.playlist.sel.clear();
        let before_clips = clips(&app.state).to_vec();
        let before_done = app.state.history.done();
        for cmd in [Cmd::Duplicate, Cmd::Mute(true), Cmd::Mute(false), Cmd::ShiftTime(-1), Cmd::ShiftTime(1), Cmd::ShiftTracks(-1), Cmd::ShiftTracks(1)] {
            assert_eq!(run(&mut app, cmd.clone()).as_deref(), Some(SELECT_CLIP_FIRST), "{cmd:?}");
            assert_eq!(clips(&app.state), before_clips.as_slice(), "{cmd:?}");
            assert_eq!(app.state.history.done(), before_done, "{cmd:?}");
        }
        // Delete removes only the clicked clip.
        app.state.playlist.last_clip = None;
        app.mouse = (rect.cx(), rect.cy());
        press_grid(&mut app, grid, false);
        app.drag = None;
        assert_eq!(run(&mut app, Cmd::Delete), None);
        assert_eq!(clips(&app.state).len(), 2);
    }

    #[test]
    fn studio_dropped_audio_gets_its_own_mixer_channel_and_inspector_follows_master_tracks() {
        let mut app = app();
        app.set_design(os_theme::design::Design::Lemon, false);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        crate::prefs::set_check(&crate::prefs::ROUTE_RACK_SAMPLES, true);
        let mut c = os_ui::Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut c, None);

        let dir = tempfile::tempdir().unwrap();
        let backing = dir.path().join("Backing.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&backing).unwrap(), 48_000, &[0.2; 48_000]).unwrap();
        let clip_idx = drop_audio_clip(&mut app.state, backing.to_str().unwrap(), 0, 0).unwrap();
        let ch_id = match clips(&app.state)[clip_idx].source { ClipSource::Channel(id) => id, _ => panic!("audio clip") };
        let backing_insert = app.state.project.channel(ch_id).unwrap().mixer_track;
        assert!(backing_insert > 0, "dropped audio in Studio must get its own mixer channel");
        assert_eq!(app.state.selected_mixer, backing_insert, "inspector shows the new strip at once");
        assert_eq!(track_info(&app.state, 0).and_then(|t| t.attached_mixer), Some(backing_insert));

        // Selecting a track routed straight to Master must switch the inspector to Master instead of keeping the old strip.
        let legacy_ch = crate::app::add_channel(&mut app.state.project);
        let legacy_id = app.state.project.channels[legacy_ch].index;
        app.state.project.channels[legacy_ch].mixer_track = 0;
        arr_mut(&mut app.state).clips.push(Clip::new(0, 384, 2, ClipSource::Channel(legacy_id)));
        crate::inspector::follow(&mut app.state, 2);
        assert_eq!(app.state.selected_mixer, 0, "inspector must not stay stuck on the previous track's strip");

        // Switching back to the dropped audio track brings its strip back.
        crate::inspector::follow(&mut app.state, 0);
        assert_eq!(app.state.selected_mixer, backing_insert);
    }

    #[test]
    fn studio_defaults_to_pointer_and_drags_clips_directly() {
        assert_eq!(default_tool(os_theme::design::Design::Lemon), PlTool::Select);
        assert_eq!(default_tool(os_theme::design::Design::Citrus), PlTool::Paint);
        let mut app = app();
        app.set_design(os_theme::design::Design::Lemon, false);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        let bar = bar(&app.state);
        arr_mut(&mut app.state).clips.clear();
        arr_mut(&mut app.state).clips.push(Clip::new(0, bar, 0, ClipSource::Pattern(1)));
        app.state.playlist.tool = default_tool(app.design());
        let mut c = os_ui::Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut c, None);
        let grid = app.pl_grid().unwrap();
        let rect = PGeom::new(&app.state, grid).clip_rect(&clips(&app.state)[0]);
        app.mouse = (rect.cx(), rect.cy());
        press_grid(&mut app, grid, false);
        assert!(matches!(app.drag, Some(Drag::Pl(PlDrag::Move { .. }))), "dragging a clip with the Studio pointer moves it");
        assert_eq!(app.state.playlist.sel, vec![0]);
        app.drag = None;
        app.mouse = (grid.right() - 40.0, rect.cy());
        press_grid(&mut app, grid, false);
        assert!(matches!(app.drag, Some(Drag::Pl(PlDrag::Marquee { .. }))), "dragging empty grid draws a marquee");
    }

    #[test]
    fn deleting_track_removes_unused_instrument_and_mixer_insert_in_one_undo() {
        let mut app = app();
        let arr_num = arr_mut(&mut app.state).number;
        let bass_ch = app.state.project.channels[1].index;
        app.state.project.channels[0].mixer_track = 1;
        app.state.project.channels[1].mixer_track = 2;
        app.state.project.channels[1].name = Some("Bass".into());
        app.state.project.patterns.iter_mut().for_each(|p| p.notes.clear());
        app.state.project.mixer[2].name = Some("Bass Bus".into());
        app.state.project.instrument_lanes = vec![(app.state.project.channels[0].index, arr_num, 0, 1), (bass_ch, arr_num, 1, 1)];
        let arr = arr_mut(&mut app.state);
        arr.tracks[1].attached_mixer = Some(2);
        arr.tracks[1].name = Some("Bass".into());
        arr.visible_tracks = Some(3);
        let before_channels = app.state.project.channels.len();

        assert!(delete_playlist_rows(&mut app, Some(1)).is_none());
        assert_eq!(app.state.project.channels.len(), before_channels - 1, "unused instrument must be removed with its track");
        assert!(app.state.project.channels.iter().all(|c| c.name.as_deref() != Some("Bass")));
        assert!(app.state.project.mixer.iter().all(|m| m.name.as_deref() != Some("Bass Bus")),
            "unused mixer insert must be removed with its track");

        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project.channels.len(), before_channels, "one undo restores instrument");
        assert!(app.state.project.channels.iter().any(|c| c.name.as_deref() == Some("Bass")));
        assert_eq!(app.state.project.mixer[2].name.as_deref(), Some("Bass Bus"), "one undo restores mixer insert");
        assert_eq!(app.state.project.arrangement().unwrap().tracks[1].name.as_deref(), Some("Bass"));
    }

    #[test]
    fn deleting_track_keeps_instrument_and_mixer_insert_when_still_used() {
        let mut app = app();
        let arr_num = arr_mut(&mut app.state).number;
        let bass_ch = app.state.project.channels[1].index;
        app.state.project.channels[0].mixer_track = 1;
        app.state.project.channels[1].mixer_track = 2;
        app.state.project.channels[1].name = Some("Bass".into());
        app.state.project.mixer[2].name = Some("Shared Bus".into());
        app.state.project.patterns[0].notes.push(os_model::Note::step(bass_ch, 0));
        app.state.project.instrument_lanes = vec![(bass_ch, arr_num, 1, 1)];
        let arr = arr_mut(&mut app.state);
        arr.tracks[1].attached_mixer = Some(2);
        arr.tracks[2].attached_mixer = Some(2);
        arr.visible_tracks = Some(3);
        let before_channels = app.state.project.channels.len();

        assert!(delete_playlist_rows(&mut app, Some(1)).is_none());
        assert_eq!(app.state.project.channels.len(), before_channels, "instrument used by a pattern must stay");
        assert_eq!(app.state.project.mixer[2].name.as_deref(), Some("Shared Bus"), "mixer insert still used must stay");
    }

    #[test]
    fn delete_key_removes_single_selected_track_header() {
        let mut app = app();
        let arr = arr_mut(&mut app.state);
        arr.visible_tracks = Some(3);
        arr.tracks[0].name = Some("Keep0".into());
        arr.tracks[1].name = Some("Gone1".into());
        arr.tracks[2].name = Some("Keep2".into());
        app.state.playlist.track = 1;
        app.state.playlist.header_selection = vec![1];
        app.state.playlist.sel.clear();
        app.state.playlist.rename_focus = RenameFocus::Track;

        assert!(key(&mut app, &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Delete), false, false));
        assert_eq!(track_count(&app.state), 2);
        assert_eq!(track_info(&app.state, 1).unwrap().name.as_deref(), Some("Keep2"));
        // Pressing Delete again without selecting another header must not delete Keep2.
        assert!(key(&mut app, &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Delete), false, false));
        assert_eq!(track_count(&app.state), 2);
    }

    #[test]
    fn delete_selects_next_or_previous_clip_only_for_single_deletion() {
        let mut app = app();
        arr_mut(&mut app.state).clips = vec![
            Clip::new(0, 192, 0, ClipSource::Pattern(1)),
            Clip::new(384, 192, 0, ClipSource::Pattern(1)),
            Clip::new(768, 192, 0, ClipSource::Pattern(1)),
            Clip::new(0, 192, 1, ClipSource::Pattern(1)),
        ];
        // Delete middle clip (384) -> selects next clip on same track (768).
        app.state.playlist.sel = vec![1];
        run(&mut app, Cmd::Delete);
        assert_eq!(app.state.playlist.sel.len(), 1);
        let picked = clips(&app.state)[app.state.playlist.sel[0]].clone();
        assert_eq!((picked.track, picked.position), (0, 768));

        // Delete last clip on track 0 (768) -> selects previous clip on same track (0).
        run(&mut app, Cmd::Delete);
        assert_eq!(app.state.playlist.sel.len(), 1);
        let picked = clips(&app.state)[app.state.playlist.sel[0]].clone();
        assert_eq!((picked.track, picked.position), (0, 0));

        // Delete only remaining clip on track 0 -> selects nothing even if track 1 has clips.
        run(&mut app, Cmd::Delete);
        assert!(app.state.playlist.sel.is_empty());
        assert!(app.state.playlist.last_clip.is_none());

        // Delete multiple clips together with a clip remaining on the same track -> selects nothing.
        arr_mut(&mut app.state).clips = vec![
            Clip::new(0, 192, 0, ClipSource::Pattern(1)),
            Clip::new(384, 192, 0, ClipSource::Pattern(1)),
            Clip::new(768, 192, 0, ClipSource::Pattern(1)),
        ];
        app.state.playlist.sel = vec![0, 1];
        run(&mut app, Cmd::Delete);
        assert!(app.state.playlist.sel.is_empty());
        assert_eq!(clips(&app.state).len(), 1);
    }

    #[test]
    fn deleting_instrument_track_with_exclusive_pattern_removes_pattern_instrument_and_mixer_in_one_undo() {
        let mut app = app();
        let arr_num = arr_mut(&mut app.state).number;
        let bass_ch = app.state.project.channels[1].index;
        app.state.project.channels[0].mixer_track = 1;
        app.state.project.channels[1].mixer_track = 2;
        app.state.project.channels[1].name = Some("Bass".into());
        app.state.project.mixer[2].name = Some("Bass Bus".into());
        // Pattern 1 belongs to Keep0 (channel 0) on track 0; Pattern 2 holds Bass notes only on track 1.
        app.state.project.patterns = vec![
            os_model::Pattern { number: 1, name: Some("Drums".into()), notes: vec![os_model::Note::step(0, 0)], ..Default::default() },
            os_model::Pattern { number: 2, name: Some("Bass Line".into()), notes: vec![os_model::Note::step(bass_ch, 0), os_model::Note::step(bass_ch, 96)], ..Default::default() },
        ];
        app.state.project.instrument_lanes = vec![(0, arr_num, 0, 1), (bass_ch, arr_num, 1, 2)];
        let arr = arr_mut(&mut app.state);
        arr.visible_tracks = Some(3);
        arr.tracks[1].attached_mixer = Some(2);
        arr.tracks[1].name = Some("Bass".into());
        arr.clips = vec![
            Clip::new(0, 384, 0, ClipSource::Pattern(1)),
            Clip::new(0, 384, 1, ClipSource::Pattern(2)),
        ];
        let before_channels = app.state.project.channels.len();

        assert!(delete_playlist_rows(&mut app, Some(1)).is_none());
        assert!(!crate::patterns::listed(&app.state).contains(&2), "exclusive pattern must be removed");
        assert!(crate::patterns::listed(&app.state).contains(&1), "other track's pattern must stay");
        assert_eq!(app.state.project.channels.len(), before_channels - 1, "exclusive instrument with notes must be removed");
        assert!(app.state.project.channels.iter().all(|c| c.name.as_deref() != Some("Bass")));
        assert!(app.state.project.mixer.iter().all(|m| m.name.as_deref() != Some("Bass Bus")),
            "exclusive mixer insert must be removed");

        crate::history::undo(&mut app.state).unwrap();
        assert!(crate::patterns::listed(&app.state).contains(&2), "one undo restores pattern");
        assert_eq!(app.state.project.patterns.iter().find(|p| p.number == 2).unwrap().notes.len(), 2);
        assert_eq!(app.state.project.channels.len(), before_channels, "one undo restores instrument");
        assert_eq!(app.state.project.mixer[2].name.as_deref(), Some("Bass Bus"), "one undo restores mixer insert");
        assert_eq!(app.state.project.arrangement().unwrap().tracks[1].name.as_deref(), Some("Bass"));
    }

    #[test]
    fn deleting_audio_track_removes_clip_source_and_mixer_but_keeps_file_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("take1.wav");
        std::fs::write(&wav, b"RIFF0000WAVEfmt ").unwrap();

        let mut app = app();
        let ch_row = crate::app::add_channel(&mut app.state.project);
        let audio_ch = app.state.project.channels[ch_row].index;
        app.state.project.channels[ch_row].kind = ChannelKind::AudioClip;
        app.state.project.channels[ch_row].name = Some("Vocal Take".into());
        app.state.project.channels[ch_row].sample_path = Some(wav.to_string_lossy().into_owned());
        app.state.project.channels[ch_row].mixer_track = 7;
        app.state.project.mixer[7].name = Some("Vocal Bus".into());
        let arr = arr_mut(&mut app.state);
        arr.visible_tracks = Some(3);
        arr.tracks[1].attached_mixer = Some(7);
        arr.tracks[1].name = Some("Vocals".into());
        arr.clips = vec![Clip::new(0, 384, 1, ClipSource::Channel(audio_ch))];
        let before_channels = app.state.project.channels.len();

        assert!(delete_playlist_rows(&mut app, Some(1)).is_none());
        assert!(wav.is_file(), "audio file on disk must never be deleted");
        assert_eq!(app.state.project.channels.len(), before_channels - 1, "audio clip source must be removed from project");
        assert!(app.state.project.channels.iter().all(|c| c.name.as_deref() != Some("Vocal Take")));
        assert!(app.state.project.mixer.iter().all(|m| m.name.as_deref() != Some("Vocal Bus")),
            "audio track mixer insert must be removed");

        crate::history::undo(&mut app.state).unwrap();
        assert!(wav.is_file());
        assert_eq!(app.state.project.channels.len(), before_channels, "one undo restores audio clip source");
        assert_eq!(app.state.project.mixer[7].name.as_deref(), Some("Vocal Bus"), "one undo restores mixer insert");
        assert_eq!(clips(&app.state).len(), 1);
    }

    #[test]
    fn deleting_track_keeps_pattern_instrument_and_mixer_when_pattern_used_elsewhere() {
        let mut app = app();
        let arr_num = arr_mut(&mut app.state).number;
        let bass_ch = app.state.project.channels[1].index;
        app.state.project.channels[0].mixer_track = 1;
        app.state.project.channels[1].mixer_track = 2;
        app.state.project.channels[1].name = Some("Bass".into());
        app.state.project.mixer[2].name = Some("Bass Bus".into());
        app.state.project.patterns = vec![
            os_model::Pattern { number: 2, name: Some("Bass Line".into()), notes: vec![os_model::Note::step(bass_ch, 0)], ..Default::default() },
        ];
        app.state.project.instrument_lanes = vec![(bass_ch, arr_num, 1, 2)];
        let arr = arr_mut(&mut app.state);
        arr.visible_tracks = Some(3);
        arr.tracks[1].attached_mixer = Some(2);
        arr.clips = vec![
            Clip::new(0, 384, 1, ClipSource::Pattern(2)),
            Clip::new(384, 384, 2, ClipSource::Pattern(2)),
        ];
        let before_channels = app.state.project.channels.len();

        assert!(delete_playlist_rows(&mut app, Some(1)).is_none());
        assert!(crate::patterns::listed(&app.state).contains(&2), "pattern placed on another track must stay");
        assert_eq!(app.state.project.channels.len(), before_channels, "instrument used by kept pattern must stay");
        assert_eq!(app.state.project.mixer[2].name.as_deref(), Some("Bass Bus"), "mixer insert must stay");
    }

    #[test]
    fn deleting_track_keeps_unplaced_pattern_instrument_and_mixer() {
        let mut app = app();
        let arr_num = arr_mut(&mut app.state).number;
        let bass_ch = app.state.project.channels[1].index;
        app.state.project.channels[0].mixer_track = 1;
        app.state.project.channels[1].mixer_track = 2;
        app.state.project.channels[1].name = Some("Bass".into());
        app.state.project.mixer[2].name = Some("Bass Bus".into());
        app.state.project.patterns = vec![
            os_model::Pattern { number: 2, name: Some("Placed".into()), notes: vec![os_model::Note::step(bass_ch, 0)], ..Default::default() },
            os_model::Pattern { number: 3, name: Some("Unplaced".into()), notes: vec![os_model::Note::step(bass_ch, 0)], ..Default::default() },
        ];
        app.state.project.instrument_lanes = vec![(bass_ch, arr_num, 1, 2)];
        let arr = arr_mut(&mut app.state);
        arr.visible_tracks = Some(3);
        arr.tracks[1].attached_mixer = Some(2);
        arr.clips = vec![Clip::new(0, 384, 1, ClipSource::Pattern(2))];
        let before_channels = app.state.project.channels.len();

        assert!(delete_playlist_rows(&mut app, Some(1)).is_none());
        assert!(crate::patterns::listed(&app.state).contains(&3), "unplaced pattern must stay");
        assert!(crate::patterns::listed(&app.state).contains(&2), "placed pattern stays because instrument stays");
        assert_eq!(app.state.project.channels.len(), before_channels, "instrument used in unplaced pattern must stay");
        assert_eq!(app.state.project.mixer[2].name.as_deref(), Some("Bass Bus"), "mixer insert must stay");
    }

    #[test]
    fn deleting_track_keeps_shared_pattern_and_both_instruments() {
        let mut app = app();
        let arr_num = arr_mut(&mut app.state).number;
        let kick_ch = app.state.project.channels[0].index;
        let bass_ch = app.state.project.channels[1].index;
        app.state.project.channels[0].mixer_track = 1;
        app.state.project.channels[1].mixer_track = 2;
        app.state.project.channels[1].name = Some("Bass".into());
        app.state.project.mixer[2].name = Some("Bass Bus".into());
        app.state.project.patterns = vec![
            os_model::Pattern {
                number: 2,
                name: Some("Shared".into()),
                notes: vec![os_model::Note::step(kick_ch, 0), os_model::Note::step(bass_ch, 96)],
                ..Default::default()
            },
        ];
        app.state.project.instrument_lanes = vec![(bass_ch, arr_num, 1, 2)];
        let arr = arr_mut(&mut app.state);
        arr.visible_tracks = Some(3);
        arr.tracks[1].attached_mixer = Some(2);
        arr.clips = vec![Clip::new(0, 384, 1, ClipSource::Pattern(2))];
        let before_channels = app.state.project.channels.len();

        assert!(delete_playlist_rows(&mut app, Some(1)).is_none());
        assert!(crate::patterns::listed(&app.state).contains(&2), "pattern with notes of another instrument must stay");
        assert_eq!(app.state.project.channels.len(), before_channels, "both instruments must stay");
        assert_eq!(app.state.project.mixer[2].name.as_deref(), Some("Bass Bus"), "mixer insert must stay");
    }

    #[test]
    fn deleting_real_track_respects_attached_mixer_with_mirror_on_and_off() {
        // Mirror ON: removes exclusive pattern, instrument, and Mixer insert in one Undo.
        let mut app_on = app();
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, true);
        crate::attached_mixer::toggle(&mut app_on);
        let arr_num = arr_mut(&mut app_on.state).number;
        let bass_ch = app_on.state.project.channels[1].index;
        app_on.state.project.channels[0].mixer_track = 1;
        app_on.state.project.channels[1].mixer_track = 2;
        app_on.state.project.channels[1].name = Some("Bass".into());
        app_on.state.project.mixer[2].name = Some("Bass Bus".into());
        app_on.state.project.patterns = vec![
            os_model::Pattern { number: 2, name: Some("Bass Line".into()), notes: vec![os_model::Note::step(bass_ch, 0)], ..Default::default() },
        ];
        app_on.state.project.instrument_lanes = vec![(bass_ch, arr_num, 1, 2)];
        let arr = arr_mut(&mut app_on.state);
        arr.tracks[1].attached_mixer = Some(2);
        arr.clips = vec![Clip::new(0, 384, 1, ClipSource::Pattern(2))];
        let before_ch = app_on.state.project.channels.len();
        let before_mix = app_on.state.project.mixer.len();

        assert!(delete_playlist_rows(&mut app_on, Some(1)).is_none());
        assert!(!crate::patterns::listed(&app_on.state).contains(&2));
        assert_eq!(app_on.state.project.channels.len(), before_ch - 1);
        assert_eq!(app_on.state.project.mixer.len(), before_mix - 1);
        crate::history::undo(&mut app_on.state).unwrap();
        assert!(crate::patterns::listed(&app_on.state).contains(&2));
        assert_eq!(app_on.state.project.channels.len(), before_ch);
        assert_eq!(app_on.state.project.mixer.len(), before_mix);

        // Mirror OFF: removes exclusive pattern and instrument, keeps Mixer insert in one Undo.
        let mut app_off = app();
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        crate::attached_mixer::toggle(&mut app_off);
        let arr_num = arr_mut(&mut app_off.state).number;
        let bass_ch = app_off.state.project.channels[1].index;
        app_off.state.project.channels[0].mixer_track = 1;
        app_off.state.project.channels[1].mixer_track = 2;
        app_off.state.project.channels[1].name = Some("Bass".into());
        app_off.state.project.mixer[2].name = Some("Bass Bus".into());
        app_off.state.project.patterns = vec![
            os_model::Pattern { number: 2, name: Some("Bass Line".into()), notes: vec![os_model::Note::step(bass_ch, 0)], ..Default::default() },
        ];
        app_off.state.project.instrument_lanes = vec![(bass_ch, arr_num, 1, 2)];
        let arr = arr_mut(&mut app_off.state);
        arr.tracks[1].attached_mixer = Some(2);
        arr.clips = vec![Clip::new(0, 384, 1, ClipSource::Pattern(2))];
        let before_ch = app_off.state.project.channels.len();
        let before_mix = app_off.state.project.mixer.len();

        assert!(delete_playlist_rows(&mut app_off, Some(1)).is_none());
        assert!(!crate::patterns::listed(&app_off.state).contains(&2));
        assert_eq!(app_off.state.project.channels.len(), before_ch - 1);
        assert_eq!(app_off.state.project.mixer.len(), before_mix, "mirror off must keep Mixer insert");
        crate::history::undo(&mut app_off.state).unwrap();
        assert!(crate::patterns::listed(&app_off.state).contains(&2));
        assert_eq!(app_off.state.project.channels.len(), before_ch);
        assert_eq!(app_off.state.project.mixer.len(), before_mix);
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, true);
    }

    #[test]
    fn select_tool_shift_drag_copies_clip_and_empty_shift_drag_still_marquees() {
        for design in [os_theme::Design::Lemon, os_theme::Design::Citrus] {
            let mut app = App::new(None);
            app.set_design(design, false);
            app.state.startup_layout_pending = false;
            if !app.state.shown(crate::app::Win::Playlist) {
                app.act(crate::app::Action::ToggleWin(crate::app::Win::Playlist));
            }
            app.state.raise(crate::app::Win::Playlist);
            let bar = u32::from(app.state.session.project.ppq.max(4)) * 4;
            arr_mut(&mut app.state).clips = vec![Clip::new(bar, bar, 0, ClipSource::Pattern(1))];
            app.state.playlist.tool = PlTool::Select;
            app.state.playlist.snap = crate::snap::EditorSnap::Main;
            app.state.global_snap.now = crate::playlist::Snap::Bar;
            let mut c = os_ui::Canvas::new(1920, 1080, 1.0).unwrap();
            app.paint(&mut c, None);
            let grid = app.pl_grid().unwrap();
            let g = PGeom::new(&app.state, grid);
            let r = g.clip_rect(&clips(&app.state)[0]);
            app.mouse_move(r.cx(), r.cy());
            app.shift = true;
            app.mouse_down();
            app.mouse_move(r.cx() + 2.0 * bar as f32 * g.ppt, r.cy());
            app.mouse_up();
            app.shift = false;
            assert_eq!(clips(&app.state).len(), 2, "{design:?}: Shift+drag on clip with Select must duplicate");
            assert_eq!(clips(&app.state)[0].position, bar, "{design:?}: original stays put");
            assert_eq!(clips(&app.state)[1].position, bar * 3, "{design:?}: copy lands on target bar");

            // Shift+drag on empty space still draws a marquee.
            app.mouse_move(r.x + 5.0 * bar as f32 * g.ppt, r.cy());
            app.shift = true;
            app.mouse_down();
            assert!(matches!(app.drag, Some(Drag::Pl(PlDrag::Marquee { keep_outside: true, .. }))), "{design:?}: empty Shift+drag still marquees (drag={:?})", app.drag);
            app.mouse_up();
            app.shift = false;
        }
    }

    #[test]
    fn option_alt_drag_copies_clip_with_draw_paint_and_select_snapped() {
        for tool in [PlTool::Draw, PlTool::Paint, PlTool::Select] {
            let mut app = App::new(None);
            app.set_design(os_theme::Design::Lemon, false);
            app.state.startup_layout_pending = false;
            if !app.state.shown(crate::app::Win::Playlist) {
                app.act(crate::app::Action::ToggleWin(crate::app::Win::Playlist));
            }
            app.state.raise(crate::app::Win::Playlist);
            let bar = u32::from(app.state.session.project.ppq.max(4)) * 4;
            arr_mut(&mut app.state).clips = vec![Clip::new(bar, bar, 0, ClipSource::Pattern(1))];
            app.state.playlist.tool = tool;
            app.state.playlist.snap = crate::snap::EditorSnap::Main;
            app.state.global_snap.now = crate::playlist::Snap::Bar;
            let mut c = os_ui::Canvas::new(1920, 1080, 1.0).unwrap();
            app.paint(&mut c, None);
            let grid = app.pl_grid().unwrap();
            let g = PGeom::new(&app.state, grid);
            let r = g.clip_rect(&clips(&app.state)[0]);
            app.mouse_move(r.cx(), r.cy());
            app.alt = true;
            app.mouse_down();
            assert_eq!(app.cursor(), crate::app::Cursor::Playlist(tool, crate::playlist_tools::COPYING), "{tool:?}: Alt copy cursor");
            // Drag slightly off bar 3 so we also verify Alt+copy keeps snapping.
            app.mouse_move(r.cx() + 2.12 * bar as f32 * g.ppt, r.cy());
            app.mouse_up();
            app.alt = false;
            assert_eq!(clips(&app.state).len(), 2, "{tool:?}: Option/Alt+drag must duplicate");
            assert_eq!(clips(&app.state)[0].position, bar, "{tool:?}: original stays put");
            assert_eq!(clips(&app.state)[1].position, bar * 3, "{tool:?}: Option/Alt copy snaps to bar");
        }
    }

    #[test]
    fn tension_drag_follows_cursor_for_rising_and_falling_segments() {
        for (v0, v1, label) in [(0.2_f64, 0.8_f64, "rising"), (0.8_f64, 0.2_f64, "falling")] {
            let mut app = App::new(None);
            app.set_design(os_theme::Design::Lemon, false);
            app.state.startup_layout_pending = false;
            if !app.state.shown(crate::app::Win::Playlist) {
                app.act(crate::app::Action::ToggleWin(crate::app::Win::Playlist));
            }
            app.state.raise(crate::app::Win::Playlist);
            let ch = create_automation(&mut app.state, os_model::target::TEMPO, "Tempo", v0);
            {
                let a = app.state.session.project.automation_mut(ch).unwrap();
                a.points[0].value = v0;
                a.points[1].value = v1;
                a.points[1].tension = 0.0;
            }
            let mut c = os_ui::Canvas::new(1920, 1080, 1.0).unwrap();
            app.paint(&mut c, None);
            let grid = app.pl_grid().unwrap();
            let g = PGeom::new(&app.state, grid);
            let ci = clips(&app.state).iter().position(|cl| cl.source == ClipSource::Channel(ch)).unwrap();
            let cl = clips(&app.state)[ci].clone();
            let body = g.body(&cl);
            let mid_tick = cl.position as f32 + {
                let a = app.state.session.project.automation(ch).unwrap();
                ((a.points[0].beat + a.points[1].beat) * 0.5 * f64::from(g.ppq)) as f32
            };
            let hx = g.x_of(mid_tick);
            let hy = value_y(body, 0.5);
            // Drag the midpoint handle UP by 30 px: midpoint value must go UP (> 0.5).
            app.mouse_move(hx, hy);
            app.mouse_down();
            app.mouse_move(hx, hy - 30.0);
            app.mouse_up();
            let up_mid = {
                let a = app.state.session.project.automation(ch).unwrap();
                os_model::curve::segment_value(&a.points, 1, 0.5)
            };
            assert!(up_mid > 0.55, "{label}: dragging tension handle UP should raise curve midpoint (got {up_mid})");
            // Reset tension and drag DOWN by 30 px: midpoint value must go DOWN (< 0.5).
            app.state.session.project.automation_mut(ch).unwrap().points[1].tension = 0.0;
            app.state.playlist.last_clip = None;
            app.paint(&mut c, None);
            app.mouse_move(hx, hy);
            app.mouse_down();
            app.mouse_move(hx, hy + 30.0);
            app.mouse_up();
            let down_mid = {
                let a = app.state.session.project.automation(ch).unwrap();
                os_model::curve::segment_value(&a.points, 1, 0.5)
            };
            assert!(down_mid < 0.45, "{label}: dragging tension handle DOWN should lower curve midpoint (got {down_mid})");
        }
    }

    #[test]
    fn overlaid_automation_title_drag_and_menu_move_attach_single_undo() {
        let mut app = App::new(None);
        *app.state.session.project = crate::app::test_project();
        app.state.show_browser = false;
        app.state.z = vec![crate::app::Win::Playlist];
        app.state.playlist.row_h = 64.0;
        app.state.playlist_bar_w = 220.0;
        arr_mut(&mut app.state).visible_tracks = Some(6);
        arr_mut(&mut app.state).clips = vec![Clip::new(0, 768, 1, ClipSource::Pattern(1))];
        let ch = create_automation(&mut app.state, target::mixer(0, target::MIXER_VOLUME), "Volume", 1.0);
        let ci = clips(&app.state).iter().position(|c| c.source == ClipSource::Channel(ch)).unwrap();
        arr_mut(&mut app.state).clips[ci].track = 1;
        arr_mut(&mut app.state).clips[ci].position = 0;
        arr_mut(&mut app.state).clips[ci].length = 768;
        // Put a point right at the top (value = 1.0) in the middle of the clip to test title-bar theft.
        app.state.session.project.automation_mut(ch).unwrap().points = vec![
            AutoPoint::new(0.0, 0.2),
            AutoPoint::new(4.0, 1.0),
            AutoPoint::new(8.0, 0.2),
        ];
        run(&mut app, Cmd::TrackAutomation(1, Some(ch)));
        let mut c = os_ui::Canvas::new(1600, 900, 1.0).unwrap();

        // 1) Title bar drag works across its full width (left 12 px, bottom edge under Paint & Studio Select, above value=1.0 point).
        for (label, studio, tool, pick) in [
            ("left-title-draw", false, PlTool::Draw, 0),
            ("bottom-title-paint", false, PlTool::Paint, 1),
            ("bottom-title-select-studio", true, PlTool::Select, 1),
            ("above-top-point-draw", false, PlTool::Draw, 2),
        ] {
            app.set_design(if studio { os_theme::Design::Lemon } else { os_theme::Design::Citrus }, false);
            app.state.show_browser = false;
            app.state.z = vec![crate::app::Win::Playlist];
            app.state.playlist.tool = tool;
            app.state.playlist.last_clip = None;
            app.state.playlist.popup = None;
            app.paint(&mut c, None);
            let grid = app.pl_grid().unwrap();
            let g = PGeom::new(&app.state, grid);
            let rect = g.clip_rect(&clips(&app.state)[ci]);
            let (x, y) = match pick {
                0 => (rect.x + 12.0, rect.y + 5.0),
                1 => (rect.cx(), rect.y + TITLE_H - 1.5),
                _ => (g.x_of(384.0), rect.y + TITLE_H - 2.0),
            };
            app.mouse_move(x, y);
            app.mouse_down();
            app.mouse_move(x, g.y_of(3) + 5.0);
            app.mouse_up();
            let moved = &clips(&app.state)[ci];
            assert!(
                moved.independent_automation && moved.track == 3,
                "{label}: dragging title bar should move automation clip to track 3 (got track={}, independent={}, popup={:?})",
                moved.track,
                moved.independent_automation,
                app.state.playlist.popup.as_ref().map(|p| p.items.len()),
            );
            // Undo back to overlaid state on track 1 for the next sub-case.
            assert!(crate::history::undo(&mut app.state).is_some());
            assert!(!clips(&app.state)[ci].independent_automation && clips(&app.state)[ci].track == 1);
            assert_eq!(app.state.playlist.automation_views.get(&1), Some(&ch));
        }

        // 2) Context menu: "Move to its own track" (single Undo).
        let menu = clip_menu(&app.state, ci, 100.0, 100.0);
        let move_cmd = menu.items.iter().find(|it| it.label == "Move to its own track").map(|it| it.cmd.clone())
            .expect("overlaid automation clip menu must include 'Move to its own track'");
        assert!(menu.items.iter().all(|it| it.label != "Attach to clip track"));
        run(&mut app, move_cmd);
        let detached = &clips(&app.state)[ci];
        assert!(detached.independent_automation, "Move to its own track must set independent_automation");
        assert_ne!(detached.track, 1, "must leave track 1");
        let own_track = detached.track;
        assert_eq!(clips(&app.state)[0].track, 1, "underlying clip must stay on track 1");
        assert_eq!(app.state.playlist.automation_views.get(&1), None);
        assert_eq!(app.state.playlist.automation_owners.get(&ch), None);
        // Single Undo restores overlaid state on track 1.
        assert!(crate::history::undo(&mut app.state).is_some());
        assert!(!clips(&app.state)[ci].independent_automation && clips(&app.state)[ci].track == 1);
        assert_eq!(app.state.playlist.automation_views.get(&1), Some(&ch));
        // Redo back to own track, then test "Attach to clip track" (single Undo).
        assert!(crate::history::redo(&mut app.state).is_some());
        assert!(clips(&app.state)[ci].independent_automation && clips(&app.state)[ci].track == own_track);

        // 3) Context menu: "Attach to clip track" (single Undo).
        let menu2 = clip_menu(&app.state, ci, 100.0, 100.0);
        let attach_cmd = menu2.items.iter().find(|it| it.label == "Attach to clip track").map(|it| it.cmd.clone())
            .expect("detached automation clip menu must include 'Attach to clip track'");
        assert!(menu2.items.iter().all(|it| it.label != "Move to its own track"));
        run(&mut app, attach_cmd);
        let reattached = &clips(&app.state)[ci];
        assert!(!reattached.independent_automation && reattached.track == 1);
        assert_eq!(app.state.playlist.automation_views.get(&1), Some(&ch));
        assert_eq!(app.state.playlist.automation_owners.get(&ch), Some(&1));
        assert!(crate::history::undo(&mut app.state).is_some());
        assert!(clips(&app.state)[ci].independent_automation && clips(&app.state)[ci].track == own_track);
    }
}
