// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Mixer behaviour: track selection, mute / solo, routing and send levels, the track / options / layout menus,
//! adding / moving / deleting tracks, the effect slots that host plugins, and the tracks' audio device inputs and
//! outputs (the input / output combos, the record menu, arming).
//!
// spec: ui/mixer.md (every interaction), flp/events/mixer.md (what is stored), audio/gain-laws.md (fader law),
// audio/track-io.md (audio inputs and outputs)

use std::collections::HashMap;

use os_model::{MixerTrack, Rgb};

use crate::app::{App, State, Action, Win};
use crate::playlist::IconOwner;
use crate::control::{command::Region, edit};

/// Undo step names of the mixer's edits.
const ROUTING: &str = "Mixer routing";
const INSERT: &str = "Insert mixer track";
const SLOT: &str = "Effect slot";
use crate::knobs::KnobId;
use crate::playlist::{Cmd, EditTarget, Mark, PItem, Popup};

/// Gives every track and channel an id when one is missing, for the commands that name them.
pub fn track_ids(s: &mut State) {
    let p = &s.session.project;
    if p.mixer.iter().any(|m| m.id.is_none()) || p.channels.iter().any(|c| c.id.is_none()) {
        crate::control_ui::settle_ids(s);
    }
}

/// Mixer controls (the view registers them as `Action::Mix`). Controls that are not available yet (title-bar view
/// buttons, input pin, latency clocks, track equalizer) are greyed out with `Ui::off` instead.
pub const HARDWARE_OUTPUT_VISIBILITY: &str = "visible_mixer-hardware-output";
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MHit {
    AttachPlaylist,
    MixAssistant,
    AttachedInspector,
    AttachedLayout,
    AttachedSendLabel(u16),
    AttachedSelect(u16),
    AttachedRouting,
    AttachedChannels,
    AttachedRecord(u16),
    AttachedPiano(u16),
    PlaylistInstrument(u16),
    PlaylistInstruments(u16),
    AttachedSlot(u8,usize),
    AttachedSlotScroll(usize),
    AttachedAddSlot(usize),
    Input(u16),
    RecordingPickup(u16),
    HardwareOutput(u16),
    Disk(u16),
    /// Anywhere on a strip that is not a control.
    Strip(u16),
    Led(u16),
    /// A strip's own solo button (Studio skin): what a right click on `Led` does.
    Solo(u16),
    Lock(u16),
    Polarity(u16),
    Swap(u16),
    Effects(u16),
    StripBypass(u16),
    AllEffects,
    Headphones,
    HeadphonesToggle,
    MasterAssistant,
    MasterAssistantToggle,
    Jump(u16, Section),
    Meter(u16),
    CompProfile(u16),
    TuneLearn(u16),
    TunePower(u16),
    DriveType(u16),
    /// The ▲ "route to this track" button.
    Route(u16),
    /// The small green "^" above a send knob (removes that route).
    Unroute(u16),
    /// "+" after the last strip; title-bar "+" (after the selected track).
    Add,
    AddAfter,
    InsertBoundary(u16),
    InsertBefore(u16),
    Options,
    Layout,
    View(u8),
    /// The title bar's View waveforms and Extra volume / stereo properties buttons (Options ▸ View ▸).
    Waveforms,
    Extra,
    /// Effect slot `n` of the current track: name, ▸ arrow, LED.
    SlotName(u8),
    TrackSlot(u16,u8),
    AddSlot,
    DeleteExtraSlot,
    SlotScroll,
    SlotArrow(u8),
    SlotLed(u8),
    /// The level scale column.
    Scale,
    /// The current track's equaliser graph: a press grabs the band nearest the cursor's frequency.
    EqGraph,
    OpenEq,
    EqPosition,
    EqBypass,
    /// The current track's record-source icon, input combo and output combo (spec: audio/track-io.md §1.1).
    RecSource,
    InputCombo,
    Output,
    /// A strip's disk-record button: arms / disarms the track.
    Arm(u16),
    /// A strip's track latency clock (selects; right click: the latency menu), and the current track's input clock and
    /// track latency combo in the right panel (spec: audio/track-io.md §2.6).
    Latency(u16),
    InLatency,
    OutLatency,
}

/// Navigation only: destinations are resolved afresh so moved tracks keep working.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section { Drums, Instruments, Vocals, Effects, Buses }
impl Section {
    pub const ALL: [Self; 5] = [Self::Drums, Self::Instruments, Self::Vocals, Self::Effects, Self::Buses];
    pub fn label(self) -> &'static str {
        match self { Self::Drums=>"DRUM", Self::Instruments=>"INST", Self::Vocals=>"VOX", Self::Effects=>"FX", Self::Buses=>"BUS" }
    }
    pub(crate) const fn visibility(self) -> &'static str {
        match self {
            Self::Drums => "visible_mixer-jump-drums",
            Self::Instruments => "visible_mixer-jump-instruments",
            Self::Vocals => "visible_mixer-jump-vocals",
            Self::Effects => "visible_mixer-jump-effects",
            Self::Buses => "visible_mixer-jump-buses",
        }
    }
    pub fn target(self, s: &State) -> Option<u16> {
        let names: Vec<_> = s.project.mixer.iter().filter(|m| m.index > 0)
            .map(|m| (m.index, m.name.as_deref().unwrap_or("").trim().to_ascii_lowercase())).collect();
        let exact = match self {
            Self::Drums=>&["drums", "drum section"][..],
            Self::Instruments=>&["instruments", "instrument section"][..],
            Self::Vocals=>&["vocals", "vocal section"][..],
            Self::Effects=>&["verb long", "long reverb", "fx sends", "effects sends"][..],
            Self::Buses=>&["mix bus", "master bus", "buses", "busses"][..],
        };
        for name in exact {
            if let Some((n,_))=names.iter().find(|(_,v)|v==name) {return Some(*n);}
        }
        names.iter().filter(|(_,v)| {
            let bus=v.split_whitespace().any(|w| matches!(w,"mix"|"bus"|"buss"|"buses"|"busses"));
            if self==Self::Buses {return bus;}
            if bus {return false;}
            let words:Vec<_>=v.split(|c:char| !c.is_alphanumeric()).collect();
            match self {
                Self::Drums=>words.iter().any(|w| matches!(*w,"kick"|"snare"|"drum"|"drums"|"percussion"|"hh"|"hats"|"clap")),
                Self::Instruments=>words.iter().any(|w| matches!(*w,"synth"|"synths"|"instrument"|"instruments"|"piano"|"keys"|"guitar"|"git"|"pad"|"arp")),
                Self::Vocals=>!words.iter().any(|w|matches!(*w,"verb"|"reverb"|"delay")) && words.iter().any(|w| matches!(*w,"vox"|"vocal"|"vocals"|"backing")),
                Self::Effects=>words.iter().any(|w| matches!(*w,"verb"|"reverb"|"delay"|"slap")),
                Self::Buses=>false,
            }
        }).map(|(n,_)|*n).min()
    }
}

/// Menu commands (`Cmd::Mixer`).
#[derive(Debug, Clone, PartialEq)]
pub enum MCmd {
    AttachPlaylist,
    MixAssistant,
    MixLens,
    AttachedInspectorShow(&'static str),
    AttachedInspectorStyle(bool),
    AttachedInspectorMove(crate::attached_mixer::Section, i8),
    AttachedInspectorReset,
    AttachedSelect(u16),
    Rack(crate::rack_mixer::Command),
    CompProfile(u16,u8),
    TuneSetting(u16,u8,u16),
    ChannelLayout(u16,u8),
    Detach,
    DriveType(u16,u8),
    RecordInput(u16,Option<crate::capture::Input>),
    RecordingPoint(u16,os_model::RecordingPoint),
    InputMonitoring(u16,os_model::InputMonitoring),
    HardwareOutput(u16, Option<os_model::HardwareOutput>),
    PlaylistInput(u16,Option<crate::capture::Input>),
    PlaylistInstrument(u16,u16),
    ArmDisk(u16),
    Rename(u16),
    ToggleLock(u16),
    ToggleGroupLock(u16),
    Color(u16, Option<Rgb>),
    CustomColor(u16),
    RandomColor(u16),
    /// Gradient color...: the selected tracks, in track order, from the first one's colour to the last one's.
    GradientColor,
    Reset(u16),
    ResetRouting(u16),
    UnrouteTo(u16),
    Solo(u16),
    /// Solo with the tracks routed into it too (spec: ui/mixer-track-commands.md §5).
    AltSolo(u16),
    /// The rack's selected channels to `dst`, or (`spread`) to `dst`, `dst` + 1, … (§2).
    RouteChannels { dst: u16, spread: bool },
    /// Select ▸ (§3): the channels using the tracks, the tracks they send to, the tracks sending to them, all.
    SelectChannels(u16),
    /// Select ▸ Channels and playlist tracks routed to this track: as `SelectChannels`, and the playlist selects the
    /// first audio or instrument track linked to the tracks (spec: ui/mixer-track-commands.md §3).
    SelectChannelsTracks(u16),
    /// Assign to new Audio track(s) / Unassign from Audio track(s) on the track (the selection when it is in it).
    AssignAudio(u16),
    UnassignAudio(u16),
    SelectDest(u16),
    SelectSources(u16),
    SelectAll,
    /// Trim unused tracks (§4): delete the inserts no channel uses (`non_empty`: also those holding effects).
    Trim { non_empty: bool },
    MoveLeft(u16),
    MoveRight(u16),
    Delete(u16),
    InsertOne(u16),
    /// Insert multiple...: a box for how many tracks to insert in front of this one (`insert_many`).
    InsertMultiple(u16),
    /// File ▸ Render to wave file...: the Export form for the selected track(s)' outputs (`App::open_track_render`).
    RenderWave(u16),
    /// Route the selected tracks to `dst`: only = drop their other routes, side = sidechain (level 0).
    Route { dst: u16, only: bool, side: bool },
    QuickSidechain(u16),
    SaveEffectChain(u16),
    /// Compact or full mixer view.
    Layout(u8),
    FullSize(u8),
    InspectorLeft,
    Separator(u16),
    /// Options ▸ Cable physics: open / close the cables' debug panel (Lemon Studio's own).
    CablePhysics,
    /// General settings ▸ Animations: the level every animation reads (`crate::anim`); the cables swing from Polished
    /// up and hang still below. Kept for the next start.
    Animations(crate::anim::Level),
    /// Open audio editor: Tesla on this track (Tesla's own, as FL's Edison).
    AudioEditor(u16),
    /// Open audio editor and record: a Tesla on this track set up as an audio logger.
    AudioEditorRecord(u16),
    /// Remove all (audio editor) instances: asks first, then `RemoveTeslasNow` removes every Tesla.
    RemoveTeslas,
    RemoveTeslasNow,
    /// Effect slots of the current track.
    AddEffect(u8, usize),
    /// An empty container in place of the slot's plugin (the browser's container entry dropped without Shift,
    /// `App::drop_container_on_slot`).
    AddContainer(u8),
    OpenVisualizer(u8),
    VisualizerVideoOptions(u8),
    VisualVideo { slot: u8, vertical: bool, selection: bool },
    SlotDelete(u8),
    SlotMove(u8, i8),
    SlotRename(u8),
    /// The slot menu's Change color... (`None`: Default) and Random color, on the current track's slot.
    SlotColor(u8, Option<Rgb>),
    SlotRandomColor(u8),
    SlotView(u8),
    /// Sidechain input ▸ (Lemon Studio's own): the input of the current track a hosted plugin's sidechain bus hears,
    /// counted from 1, 0 for none (spec: audio/sidechain.md "Hosted plugins' input buses").
    SlotSidechain(u16, u8, usize),
    /// A track's audio input and output as stored (-1: none), its record source and its monitor mode (spec:
    /// audio/track-io.md §1.6).
    Input(u16, i32),
    Output(u16, i32),
    RecSource(u16, u8),
    Monitor(u16, u8),
    /// Arm selected track(s) (true) / Disarm selected track(s) for disk recording (spec: audio/track-io.md §2.5).
    Arm(u16, bool),
    /// Arm recording / Disarm recording in an audio track's options: that mixer track alone (spec: ui/playlist.md §6c).
    ArmTrack(u16, bool),
    /// Disk recording ▸ Auto-create audio clips (a program setting).
    AutoClips,
    /// Disk recording ▸ one of its other checks (`crate::disk_rec_menu::CHECKS`, by index).
    RecCheck(u8),
    /// Disk recording ▸ Format: 16Bit int, 24Bit int, 32Bit float (`prefs::REC_DEPTH`).
    RecDepth(u8),
    /// Disk recording ▸ Render armed tracks to wave file(s)... (Alt+R).
    RenderArmed,
    /// A track's input (true) or output latency setting: Reset (`None`), or Set in ms / samples / beats (the value box).
    Latency(u16, bool, Option<crate::typein::LatUnit>),
    /// Adjust position of recorded audio (input) or Delay audio output (`t`, input, on).
    LatencyCheck(u16, bool, bool),
    CreateGroup(u16),
    AutoColorGroup(u16),
    SelectGroup(u16),
    /// Dock to ▸ Left / Middle / Right (`os_model::DOCK_*`) and Allow threaded processing on or off, for the target
    /// tracks.
    Dock(u16, u8),
    Threaded(u16),
    /// Switch auto-bypass for all plugins (Options, TOOLS and the instrument rack's options menu): every plugin's Auto-
    /// bypass when silent on when one is off, all off when all are on (`switch_auto_bypass`).
    AutoBypassAll,
    /// Options ▸ Plugin delay compensation ▸ Automatic (`Project::pdc_off`; spec: audio/delay-compensation.md
    /// "Automatic").
    PdcAuto,
    /// The slot menu's Help: the slot plugin's help page (`slot_help`).
    SlotHelp(u8),
    /// Wrap in container (false) and Wrap all in container (true) on the current track's slot (`App::wrap_slot`).
    Wrap(u8, bool),
    /// The container list's entries on a member of the container in the current track's slot (`App::edit_member`), its
    /// Add effect ▸ (`App::add_member`: the effect's index in `Plugins::effects`), a member window's Replace ▸
    /// (`App::replace_member`: the member's place, the effect's index), and the list's window. A channel's container
    /// takes them as slot `container::CHANNEL` of its row in the track's place (`Cmd::SlotWin`), and instruments too:
    /// `MemberAddInst` and `MemberReplaceInst` with the instrument's index in `Plugins::available`.
    Member(u8, usize, crate::container::Op),
    MemberAdd(u8, usize),
    MemberAddInst(u8, usize),
    MemberReplace(u8, usize, usize),
    MemberReplaceInst(u8, usize, usize),
    ContainerList(u8),
    /// A member window's Rename, color and icon..., Change color... ▸ and Random color on member `.1` (its place) of the
    /// container in the current track's slot `.0`, as `Member` addresses it: the member's own name and colour, one undo
    /// step each (`crate::container::edit_own`).
    MemberRename(u8, usize),
    MemberColor(u8, usize, Option<Rgb>),
    MemberRandomColor(u8, usize),
    /// The slot menu's Scaling ▸: the hosted plugin's window at this percent, `None` = Main (`Plugins::editor_scales`).
    SlotScale(u8, Option<u16>),
    /// Options ▸ View ▸ Waveforms and Extra properties (`MixerUi::waveforms`, `MixerUi::extra`).
    ViewWaveforms,
    ViewExtra,
    /// File ▸ Save mixer track state, File ▸ Open mixer track state ▸ and Insert from state ▸ (Lemon Studio's design,
    /// `crate::mixer_state`): save track `n`'s state under its name; put a saved one on track `n` (its name and colour
    /// stay); insert a new track in front of `n` from one (with the state's name and colour).
    SaveState(u16),
    OpenState(u16, std::path::PathBuf),
    InsertState(u16, std::path::PathBuf),
}

/// What the plugin host does next tick for a mixer slot (`App::mixer_tick`).
#[derive(Debug, Clone, PartialEq)]
pub enum FxReq {
    /// `state`: the instance starts from it (a Tesla set up for recording), else from its defaults.
    Create { track: u16, slot: u8, index: usize, state: Option<Vec<u8>> },
    Toggle { track: u16, slot: u8 },
    Show { track: u16, slot: u8 },
    Delete { track: u16, slot: u8 },
    /// Slots moved inside a track or tracks moved: `map[(t, s)] = (t2, s2)`; unlisted instances are dropped.
    Remap(Vec<((u16, u8), (u16, u8))>),
}

/// Full view keeps the existing wide layout identifier.
pub const WIDE: u8 = 3;
pub const COMPACT: u8 = 0;
pub const TRADITIONAL: u8 = 10;
pub const FULL_SIZE_VISIBILITY: &str = "visible_mixer-full-size";
pub const FULL_SIZES: [(&str, f32, f32); 7] = [
    ("Standard", 84., 1.),
    ("XL", 104., 1.1),
    ("XXL", 128., 1.2),
    ("XL Wide", 160., 1.25),
    ("XL Extra Wide", 192., 1.3),
    ("XXL Wide", 224., 1.35),
    ("XXL Extra Wide", 256., 1.4),
];
pub fn full_size(s: &State) -> (&'static str, f32, f32) {
    FULL_SIZES[usize::from(s.mixer.full_size).min(FULL_SIZES.len() - 1)]
}
pub const TRADITIONAL_LAYOUTS: [&str; 8] = ["Compact", "Compact 2", "Compact alt", "Wide", "Wide 2", "Wide 3", "Wide alt", "Extra large"];
pub fn view(s: &State) -> u8 {
    if s.vintage_2005 { s.mixer.vintage_layout } else { s.mixer.layout }
}

pub fn traditional(s: &State) -> bool {
    (TRADITIONAL..TRADITIONAL + 8).contains(&view(s))
}
pub fn set_layout(s: &mut State, layout: u8) {
    if s.vintage_2005 {
        let old = crate::views::mixer::strip_width(s);
        s.mixer.vintage_layout = if layout == WIDE { WIDE } else { TRADITIONAL };
        crate::settings_file::set_flag("vintage_full_mixer", s.mixer.vintage_layout == WIDE);
        s.mixer_scroll *= crate::views::mixer::strip_width(s) / old;
        return;
    }
    set_regular_layout(s, layout);
}

pub(crate) fn set_regular_layout(s: &mut State, layout: u8) {
    let old = crate::views::mixer::strip_width(s);
    s.mixer.layout=if layout==crate::rack_mixer::VIEW{layout}else if layout==COMPACT {TRADITIONAL} else if (TRADITIONAL..TRADITIONAL+8).contains(&layout) {layout} else {WIDE};
    if (TRADITIONAL..TRADITIONAL + 8).contains(&s.mixer.layout) {
        s.mixer.traditional_layout = s.mixer.layout - TRADITIONAL;
    }
    s.mixer_scroll*=crate::views::mixer::strip_width(s)/old;
}

/// Mixer state that is not project data.
#[derive(Debug,Clone,PartialEq)]
pub struct ChannelCopy {pub track:MixerTrack,pub names:HashMap<u8,String>}

pub struct MixerUi {
    pub insertion_hover: Option<(u16,(f32,f32),std::time::Instant)>,
    pub insertion_ready: bool,
    pub mini_eq: crate::mini_eq::View,
    pub slot_scroll: HashMap<u16,usize>,
    pub slots_shown: HashMap<u16,usize>,
    pub clipboard: Option<ChannelCopy>,
    pub recording: crate::mixer_recording::Setup,
    /// Session-wide audition bypass; individual track/slot choices remain untouched.
    pub all_fx_bypassed: bool,
    pub peak_view: std::collections::BTreeSet<u16>,
    /// Selected tracks besides the current one (Ctrl+click, §2).
    pub sel: Vec<u16>,
    pub layout: u8,
    pub traditional_layout: u8,
    pub full_size: u8,
    pub vintage_layout: u8,
    pub rack_width:f32,
    pub rack_comfortable:bool,
    pub rack_min_height:std::collections::BTreeMap<u16,f32>,
    pub rack_pages:std::collections::BTreeMap<u16,(usize,usize)>,
    pub rack_auto_width:std::collections::BTreeMap<u16,f32>,
    pub rack_errors:std::collections::BTreeMap<u16,String>,
    pub(crate) strip_edit: Option<crate::strip_layout::Edit>,
    /// Slot names typed in the rename box (session only).
    pub slot_names: HashMap<(u16, u8), String>,
    /// Slot colours from the slot menu's Change color... / Random color (session only, as the names; Lemon Studio's
    /// design: drawn as a bar at the slot's left edge).
    pub slot_colors: HashMap<(u16, u8), Rgb>,
    pub pending: Vec<FxReq>,
    /// Meter state per track (`meters::Meter`), fed by `feed_meters`.
    pub meters: Vec<crate::meters::Meter>,
    /// Meter ballistics and look.
    pub meter_cfg: crate::meters::Settings,
    /// When the meters last advanced.
    pub meter_at: Option<std::time::Instant>,
    /// The last solo: the tracks it kept on and the states (track, enabled) from before the first solo, put back by
    /// unsolo when "Restore previous state after solo" is on.
    pub solo: Option<(Vec<u16>, Vec<(u16, bool)>)>,
    /// The track and effect slot the wheel last moved, and where the mouse was then (`slot_wheel`).
    pub wheel_grab: Option<(u16, u8, (f32, f32))>,
    /// View ▸ Waveforms (Lemon Studio's design, saved in `.lemon` files, `lemon_state`): each strip's meter shows its recent peaks as a waveform
    /// scrolling up, newest at the bottom; `waves` holds them per track (L, R, linear), newest last.
    pub waveforms: bool,
    pub waves: Vec<std::collections::VecDeque<[f32; 2]>>,
    /// View ▸ Extra properties (Lemon Studio's design, saved in `.lemon` files, on by default): the strips show the reverse
    /// polarity and swap buttons and the stereo separation knob.
    pub extra: bool,
    /// What drags on the selected faders keep while the selection lasts.
    pub faders: FaderGroup,
    /// The track Shift+wheel last moved, and where the mouse was then (`wheel_move`).
    pub move_grab: Option<(u16, (f32, f32))>,
}

/// What drags on selected faders keep while the selection lasts (spec: ui/mixer.md §4): each selected track's level at
/// the press that started them, which is what every fader moves from, and the pressed fader's last move. So a fader
/// stopped at the top stays there until the others have come down, and a group taken to -INF comes back as it was.
#[derive(Default)]
pub struct FaderGroup {
    levels: Vec<(u16, f64)>,
    pub moved: Option<(u16, f64)>,
    /// The value a Shift+drag gave every selected fader: it leaves the kept levels as they were (spec: ui/mixer.md §4).
    pub shifted: Option<f64>,
}

impl FaderGroup {
    /// A drag on the selected faders took the pressed one, `track`, to `v`; `same`: a Shift+drag, all of them to `v`.
    pub fn moved_to(&mut self, track: u16, v: f64, same: bool) {
        if same {
            self.shifted = Some(v);
        } else {
            (self.moved, self.shifted) = (Some((track, v)), None);
        }
    }

    /// Whether these are the levels of the tracks `sel` (sorted), with every fader where the last drag left it.
    fn holds(&self, s: &State, sel: &[u16]) -> bool {
        let level_of = |t: u16| self.levels.iter().find(|l| l.0 == t).map_or(0.0, |l| l.1);
        if let Some(v) = self.shifted {
            return self.levels.iter().map(|l| l.0).eq(sel.iter().copied()) && sel.iter().all(|&t| volume(s, t) == v);
        }
        self.levels.iter().map(|l| l.0).eq(sel.iter().copied())
            && self.levels.iter().all(|&(t, level)| {
                let left = match self.moved {
                    Some((p, v)) if p == t => v,
                    Some((p, v)) => group_fader(level, level_of(p), v),
                    None => level,
                };
                volume(s, t) == left
            })
    }
}

/// How many meter readings a waveform keeps: more than the tallest meter has pixels.
/// How many meter readings a waveform keeps: more than the tallest meter has pixels.
pub const WAVE_LEN: usize = 600;

impl Default for MixerUi {
    fn default() -> Self {
        MixerUi { insertion_hover:None,insertion_ready:false,slot_scroll: HashMap::new(), slots_shown: HashMap::new(), mini_eq: Default::default(), clipboard:None, recording: Default::default(), all_fx_bypassed: false, peak_view: Default::default(), sel: Vec::new(), layout: WIDE, traditional_layout: 3, full_size: crate::prefs::text("mixer_full_size").and_then(|s|s.parse::<u8>().ok()).filter(|i|usize::from(*i)<FULL_SIZES.len()).unwrap_or(0), vintage_layout: if crate::settings_file::flag("vintage_full_mixer", false) { WIDE } else { TRADITIONAL }, rack_comfortable:crate::prefs::text("mixer_channel_strip_comfortable").as_deref()==Some("1"),rack_width:crate::prefs::text("mixer_channel_strip_width").and_then(|v|v.parse::<u16>().ok()).map_or(128.,|v|f32::from(v.clamp(96,320))),rack_min_height:Default::default(),rack_pages:Default::default(),rack_auto_width:Default::default(),rack_errors:Default::default(), strip_edit:None, slot_names: HashMap::new(), slot_colors: HashMap::new(), pending: Vec::new(), meters: Vec::new(),
            meter_cfg: Default::default(), meter_at: None, solo: None, wheel_grab: None, waveforms: false, waves: Vec::new(), extra: true,
            faders: FaderGroup::default(), move_grab: None }
    }
}

/// Highest visible insert a channel can target; zero means Master only.
pub fn max_insert(p: &os_model::Project) -> u16 {
    max_insert_of(&p.mixer)
}

/// The names of the mixer's effect slots, by track and slot.
pub(crate) fn slot_names_of(p: &os_model::Project) -> std::collections::BTreeMap<(u16, u8), String> {
    p.mixer.iter().flat_map(|m| m.slot_names.iter().enumerate().filter_map(move |(k, n)| Some(((m.index, k as u8), n.clone()?)))).collect()
}

pub fn max_insert_of(mixer: &[MixerTrack]) -> u16 {
    mixer.len().saturating_sub(2) as u16
}

/// Inserts shown: stored tracks minus the master and the last (hidden) one (§1).
pub fn inserts(s: &State) -> u16 {
    s.project.mixer.len().saturating_sub(2) as u16
}

pub fn track(s: &State, n: u16) -> Option<&MixerTrack> {
    s.project.mixer.iter().find(|m| m.index == n)
}

pub(crate) fn track_mut(s: &mut State, n: u16) -> Option<&mut MixerTrack> {
    s.project.mixer.iter_mut().find(|m| m.index == n)
}

/// "Master", "Bus 3", or the track's own name.
pub fn name(s: &State, n: u16) -> String {
    track(s, n).and_then(|m| m.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| if n == 0 { "Master".into() } else { format!("Bus {n}") })
}

/// The current track first, then the other selected ones.
pub fn selected(s: &State) -> Vec<u16> {
    let mut v = vec![s.selected_mixer];
    v.extend(s.mixer.sel.iter().copied().filter(|&t| t != s.selected_mixer));
    v
}

pub fn is_selected(s: &State, n: u16) -> bool {
    s.selected_mixer == n || s.mixer.sel.contains(&n)
}

/// Whether track `n` is one of several selected: a press on its fader keeps the selection (spec: ui/mixer.md §2, §4).
pub fn in_group(s: &State, n: u16) -> bool {
    is_selected(s, n) && selected(s).len() > 1
}

/// A fader's value (unity when the track has none stored).
pub fn volume(s: &State, t: u16) -> f64 {
    track(s, t).and_then(|m| m.volume).unwrap_or(0.8)
}

/// The selected tracks' levels for a press on a selected fader: the ones kept since the selection was made, or the
/// faders as they are when something else has moved one since the last drag (the wheel, Ctrl+Z, automation).
pub fn group_levels(s: &mut State) -> Vec<(u16, f64)> {
    let mut sel = selected(s);
    sel.sort_unstable();
    if !s.mixer.faders.holds(s, &sel) {
        let levels = sel.iter().map(|&t| (t, volume(s, t))).collect();
        s.mixer.faders = FaderGroup { levels, moved: None, shifted: None };
    }
    s.mixer.faders.levels.clone()
}

/// Where a selected fader goes in a group drag: from `other`, its kept level, by the same number of dB as the pressed
/// fader is from its own kept level `level` at `v`, held to the fader's range. At `v` = `level` it is exactly `other`. A
/// fader at -INF stays there. Moved up from a `level` of -INF, which is no number of dB, the others go to the top, as FL's
/// do (spec: ui/mixer.md §4).
pub fn group_fader(other: f64, level: f64, v: f64) -> f64 {
    use os_engine::laws::{fader_gain, fader_of_gain};
    if v == level || other <= 0.0 {
        return other;
    }
    if level <= 0.0 {
        return 1.0;
    }
    fader_of_gain(fader_gain(other) * fader_gain(v) / fader_gain(level))
}

/// Whether track `src` sends to `dst` (route present), and at what level (fader scale, 0.8 = unity).
pub fn send(s: &State, src: u16, dst: u16) -> Option<f64> {
    let t = track(s, src)?;
    t.routes.contains(&dst).then(|| t.send_levels.iter().find(|(d, _)| *d == dst).map_or(0.8, |&(_, l)| l))
}

/// Whether any track routes into `n`.
pub fn receives(s: &State, n: u16) -> bool {
    s.project.mixer.iter().any(|m| m.index != n && m.routes.contains(&n))
}

/// The slot's shown name (renamed, else the plugin's name).
pub fn slot_name(s: &State, t: u16, slot: u8) -> Option<String> {
    let p = track(s, t)?.slots.get(usize::from(slot))?.as_ref()?;
    // The project's label first: presets and renames by hand write it (`edit::mixer::set_slot_label`), so undo carries
    // it; then a session-only name (plugin chains, the visualizer), then the plugin's own title.
    Some(
        crate::edit::mixer::slot_label(&s.session, t, slot)
            .or_else(|| s.mixer.slot_names.get(&(t, slot)).cloned())
            .unwrap_or_else(|| crate::project_plugins::slot_title(p)),
    )
}

/// The slot's colour, when it holds a plugin and was given one.
pub fn slot_color(s: &State, t: u16, slot: u8) -> Option<Rgb> {
    track(s, t)?.slots.get(usize::from(slot))?.as_ref()?;
    crate::edit::mixer::slot_color(&s.session, t, slot).or_else(|| s.mixer.slot_colors.get(&(t, slot)).copied())
}

/// The slots' session-only names and colours follow their slots: `f` says where (track, slot) goes, None drops it.
fn remap_slot_ui(s: &mut State, f: impl Fn(u16, u8) -> Option<(u16, u8)>) {
    let ui = &mut s.mixer;
    ui.slot_names = std::mem::take(&mut ui.slot_names).into_iter().filter_map(|((t, k), v)| Some((f(t, k)?, v))).collect();
    ui.slot_colors = std::mem::take(&mut ui.slot_colors).into_iter().filter_map(|((t, k), v)| Some((f(t, k)?, v))).collect();
    remap_icons(s, |o| match o {
        IconOwner::Slot(t, k) => f(t, k).map(|(t, k)| IconOwner::Slot(t, k)),
        o => Some(o),
    });
}

/// Automation and controllers follow mixer places that moved (`track` and `slot` as `target::moved` takes them; spec:
/// audio/automation.md "Targets follow moves"): the project's targets (`Project::follow_mixer_places`), the event
/// editor's, and the remote control links (`remote::follow`). A link whose place went goes.
fn follow_places(s: &mut State, track: &dyn Fn(u16) -> Option<u16>, slot: &dyn Fn(u16, u8) -> Option<(u16, u8)>) {
    s.project.follow_mixer_places(track, slot);
    if let Some(t) = os_model::target::moved(s.events.target, track, slot) {
        s.events.target = t;
    }
    crate::remote::follow(s, |l| moved_link(l, track, slot));
    // The container window follows its slot, and the palette the track a container's pick goes to; a place that goes
    // closes them.
    let (t, k) = s.container.at;
    if k != crate::container::CHANNEL {
        match slot(t, k) {
            Some(at) => s.container.at = at,
            None => s.hide(crate::app::Win::Container),
        }
    }
    if let Some(t) = s.palette.track {
        match track(t) {
            Some(n) => s.palette.track = Some(n),
            None => s.hide(crate::app::Win::PluginPalette),
        }
    }
}

/// Where remote control link target `l` goes as mixer places move (`follow_places`); `None`: its place went.
fn moved_link(l: crate::typein::Target, track: &dyn Fn(u16) -> Option<u16>, slot: &dyn Fn(u16, u8) -> Option<(u16, u8)>) -> Option<crate::typein::Target> {
    use crate::typein::Target as T;
    Some(match l {
        T::Knob(KnobId::MixPan(t)) => T::Knob(KnobId::MixPan(track(t)?)),
        T::Knob(KnobId::MixSep(t)) => T::Knob(KnobId::MixSep(track(t)?)),
        T::Knob(KnobId::Send(t, d)) => T::Knob(KnobId::Send(track(t)?, track(d)?)),
        T::Knob(KnobId::Eq(t, b, k)) => T::Knob(KnobId::Eq(track(t)?, b, k)),
        T::Knob(KnobId::SlotMix(t, k)) => {
            let (t, k) = slot(t, k)?;
            T::Knob(KnobId::SlotMix(t, k))
        }
        T::Knob(KnobId::Member(t, k, id, wet)) => {
            let (t, k) = slot(t, k)?;
            T::Knob(KnobId::Member(t, k, id, wet))
        }
        T::Fader(t) => T::Fader(track(t)?),
        T::Latency(t, input, unit) => T::Latency(track(t)?, input, unit),
        T::Param(key, i) => match crate::plugins::fx_of(key) {
            Some((t, k)) => {
                let (t, k) = slot(t, k)?;
                T::Param(crate::plugins::fx_key(t, k), i)
            }
            None => l,
        },
        T::Member(t, k, id, wet) => {
            let (t, k) = slot(t, k)?;
            T::Member(t, k, id, wet)
        }
        T::MemberParam(t, k, id, i) => {
            let (t, k) = slot(t, k)?;
            T::MemberParam(t, k, id, i)
        }
        l => l,
    })
}

/// Moves the tracks' icons as the tracks move (`m`: old index to new, `None` deleted).
fn remap_track_ui(s: &mut State, m: impl Fn(u16) -> Option<u16>) {
    remap_icons(s, |o| match o {
        IconOwner::Track(t) => m(t).map(IconOwner::Track),
        o => Some(o),
    });
}

fn remap_icons(s: &mut State, f: impl Fn(IconOwner) -> Option<IconOwner>) {
    let icons = &mut s.playlist.icons;
    *icons = std::mem::take(icons).into_iter().filter_map(|(o, i)| Some((f(o)?, i))).collect();
}

/// Forgets slot `k` of track `t`'s name and colour (a new or removed plugin).
fn forget_slot_ui(s: &mut State, t: u16, k: u8) {
    remap_slot_ui(s, |a, b| ((a, b) != (t, k)).then_some((a, b)));
}

pub(crate) const EFFECT_DRAG_VISIBILITY: &str = "visible_mixer-effect-drag";

/// Moves an effect to a visible slot and shifts the intervening slots in order.
pub(crate) fn move_effect(s: &mut State, track: u16, from: u8, to: u8) {
    if from == to || locked(s, track) || self::track(s, track).is_none() {
        return;
    }
    let user_slots: Vec<_> = (0..user_slot_capacity(s, track))
        .map(|i| visible_user_slot(s, track, i))
        .collect();
    let Some(start) = user_slots.iter().position(|&slot| slot == from) else { return };
    let Some(end) = user_slots.iter().position(|&slot| slot == to) else { return };
    let mut slots = user_slots[start.min(end)..=start.max(end)].to_vec();
    if start > end {
        slots.reverse();
    }
    crate::history::record(s, "Move mixer effect", crate::history::Snap::EffectOrder(
        track, slots.iter().rev().copied().collect(),
    ));
    rotate_effect_slots(s, track, &slots);
}

/// Rotate a range in drag order. The reversed range applies the inverse for Undo.
pub(crate) fn rotate_effect_slots(s: &mut State, track: u16, slots: &[u8]) {
    let Some((&first, rest)) = slots.split_first() else { return };
    let Some(&last) = rest.last() else { return };
    let map_slot = |slot| {
        if slot == first {
            last
        } else {
            slots.windows(2).find(|pair| pair[1] == slot).map_or(slot, |pair| pair[0])
        }
    };
    let Some(channel) = track_mut(s, track) else { return };
    for pair in slots.windows(2) {
        let a = usize::from(pair[0]);
        let b = usize::from(pair[1]);
        channel.slots.swap(a, b);
        channel.slot_on.swap(a, b);
        channel.slot_mix.swap(a, b);
        channel.slot_cpu.swap(a, b);
    }
    if let Some(strip) = &mut channel.rack_strip {
        strip.slot = map_slot(strip.slot);
    }
    let map = |t, k| Some((t, if t == track { map_slot(k) } else { k }));
    remap_slot_ui(s, map);
    follow_places(s, &Some, &map);
    let remap = slots.iter().map(|&slot| ((track, slot), (track, map_slot(slot)))).collect();
    s.mixer.pending.push(FxReq::Remap(remap));
    changed(s);
}

/// Tesla's "For" index of 5 minutes (Edison's menu: Forever, 1, 3, 5 minutes, ...), the audio logger's length.
const AUDIO_LOG_5_MINUTES: u8 = 3;

/// Whether slot `k` of track `t` holds Tesla (a project's Edison slots too; a name typed for the slot doesn't count).
fn is_tesla(s: &State, t: u16, k: u8) -> bool {
    track(s, t).and_then(|m| m.slots.get(usize::from(k))?.as_ref()).is_some_and(|p| crate::project_plugins::slot_title(p) == crate::plugins::TESLA)
}

/// Track `t`'s first Tesla slot.
fn first_tesla(s: &State, t: u16) -> Option<u8> {
    let n = track(s, t)?.slots.len() as u8;
    (0..n).find(|&k| is_tesla(s, t, k))
}

/// Every Tesla in the mixer, as (track, slot).
pub(crate) fn teslas(s: &State) -> Vec<(u16, u8)> {
    s.project.mixer.iter().flat_map(|m| (0..m.slots.len() as u8).map(move |k| (m.index, k))).filter(|&(t, k)| is_tesla(s, t, k)).collect()
}

/// The question before Remove all (audio editor) instances.
fn remove_question(n: usize) -> String {
    match n {
        1 => "Remove 1 audio editor? Its audio is lost.".into(),
        n => format!("Remove {n} audio editors? Their audio is lost."),
    }
}

/// Empties slot `k` of track `t` and drops its instance (the slot menu's Delete).
pub(crate) fn clear_slot(s: &mut State, t: u16, k: u8) {
    crate::rack_mixer::detach(s,t,k);
    crate::peak_link::remove_slot(s,t,k);
    if let Some(m) = track_mut(s, t) {
        m.slots[usize::from(k)] = None;
        m.slot_on[usize::from(k)] = true;
        m.slot_mix[usize::from(k)] = 1.0;
        m.slot_cpu[usize::from(k)] = os_model::PluginCpu::default();
    }
    forget_slot_ui(s, t, k);
    s.mixer.pending.push(FxReq::Delete { track: t, slot: k });
}

/// "Volume: 100%  0.0dB  1.00" (§4); `label` = "Volume" or "To Bus 3".
pub fn level_text(label: &str, v: f64) -> String {
    let g = os_engine::laws::fader_gain(v);
    let db = if g > 0.0 { format!("{:.1}dB", 20.0 * g.log10()) } else { "-INFdB".into() };
    format!("{label}: {:.0}%  {db}  {g:.2}", v / 0.8 * 100.0)
}

/// "Stereo separation: Original" / "40% separated" / "40% merged" (§4). A positive stored value merges towards mono
/// (spec: audio/mixer.md "Fader matrix"); which way FL's knob turns for it is not checked.
pub fn sep_text(sep: f64) -> String {
    let pct = (sep.abs() * 100.0).round();
    if pct == 0.0 {
        "Stereo separation: Original".into()
    } else if sep > 0.0 {
        format!("Stereo separation: {pct:.0}% merged")
    } else {
        format!("Stereo separation: {pct:.0}% separated")
    }
}

/// Would a route `src` -> `dst` make a loop (dst already reaches src)?
pub(crate) fn makes_loop(s: &State, src: u16, dst: u16) -> bool {
    let mut seen = vec![dst];
    let mut i = 0;
    while i < seen.len() {
        let t = seen[i];
        if t == src {
            return true;
        }
        if let Some(m) = track(s, t) {
            for &r in &m.routes {
                if !seen.contains(&r) {
                    seen.push(r);
                }
            }
        }
        i += 1;
    }
    false
}

fn valid_hardware_pair(first: u16, extra: usize) -> bool {
    first >= 2 && first % 2 == 0 && usize::from(first) <= extra
}

fn hardware_output_menu(s: &State, track_id: u16, at: (f32, f32), output: Option<(String, usize)>) -> Popup {
    let current = track(s, track_id).and_then(|track| track.hardware_output.as_ref());
    let mut items = vec![
        PItem::head("Direct hardware output"),
        PItem::new("Off", Cmd::Mixer(MCmd::HardwareOutput(track_id, None)))
            .mark(Mark::Radio(current.is_none())),
    ];
    if let Some((device, extra)) = output {
        if extra > 0 {
            items.push(PItem::head(device.clone()));
            for first in (2..=extra as u16).step_by(2) {
                let target = os_model::HardwareOutput { device: device.clone(), first };
                let checked = current == Some(&target);
                items.push(PItem::new(format!("Outputs {} / {}", first + 1, first + 2),
                    Cmd::Mixer(MCmd::HardwareOutput(track_id, Some(target)))).mark(Mark::Radio(checked)));
            }
        } else {
            items.push(PItem::head("This device exposes no additional stereo pairs"));
        }
        if current.is_some_and(|target| target.device != device || !valid_hardware_pair(target.first, extra)) {
            items.push(PItem::head("Saved output pair unavailable"));
        }
    } else {
        items.push(PItem::head("Open your audio device to detect its outputs"));
    }
    Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

fn set_hardware_output(s: &mut State, n: u16, output: Option<os_model::HardwareOutput>) {
    let Some(track) = track(s, n) else { return };
    if track.hardware_output == output { return; }
    let previous = track.hardware_output.clone();
    crate::history::record(s, "Mixer hardware output", crate::history::Snap::HardwareOutput(n, previous));
    if let Some(track) = track_mut(s, n) { track.hardware_output = output; }
    changed(s);
}

fn track_slot_is_visualizer(s: &State, channel: u16, slot: u8) -> bool {
    track(s, channel).and_then(|m| m.slots.get(slot as usize)?.as_ref())
        .is_some_and(crate::visualizer::saved_slot)
}

fn changed(s: &mut State) {
    s.piano.dirty = true;
}

/// The help page of the plugin in slot `slot` of the current track (spec: ui/plugin-window.md "Help", Lemon Studio's
/// design): a hosted plugin's own page (`os_host::Plugin::help_url`); for Lemon Studio's own plugins, the effects the
/// engine plays itself and a container, its page in the wiki. `None`: an empty slot, or a hosted plugin that names no
/// page.
pub(crate) fn slot_help(app: &App, slot: u8) -> Option<String> {
    let s = &app.state;
    let t = s.selected_mixer;
    let p = track(s, t)?.slots.get(usize::from(slot))?.as_ref()?;
    match app.plugins.hosted.get(&crate::plugins::fx_key(t, slot)) {
        Some(h) => {
            let p = h.plugin.lock().ok()?;
            let own = crate::plugins::builtin_effects().iter().chain(&crate::plugins::builtin()).any(|a| a.desc.id == p.desc().id);
            p.help_url().or_else(|| own.then(|| crate::help_links::plugin_page(&p.desc().name)))
        }
        None => {
            let own = p.name == crate::container::CONTAINER || os_engine::effects::from_slot(&p.name, &p.state, 44100).is_some();
            own.then(|| crate::help_links::plugin_page(crate::plugins::slot_label(&p.name)))
        }
    }
}

/// Scaling ▸ choices (Lemon Studio's design): Main, then these percents.
pub const SCALES: [u16; 5] = [100, 125, 150, 175, 200];

/// The slot menu's Scaling ▸ (Lemon Studio's design, saved in `.lemon` files): Main (the program's scale) or a fixed scale for
/// the hosted plugin's window and editor, radio items; greyed for an effect the engine plays itself (no editor).
fn scaling_menu(app: &App, slot: u8) -> PItem {
    let key = crate::plugins::fx_key(app.state.selected_mixer, slot);
    let now = app.plugins.editor_scales.get(&key).map(|k| (k * 100.0).round() as u16);
    let mut items = vec![PItem::new("Main", Cmd::Mixer(MCmd::SlotScale(slot, None))).mark(Mark::Radio(now.is_none()))];
    items.extend(SCALES.iter().map(|&p| PItem::new(format!("{p}%"), Cmd::Mixer(MCmd::SlotScale(slot, Some(p)))).mark(Mark::Radio(now == Some(p)))));
    let it = PItem::sub("Scaling", items);
    if app.plugins.hosted.contains_key(&key) { it } else { it.off() }
}

/// View ▸ Waveforms on or off; the waveforms start empty.
fn view_waveforms(s: &mut State) {
    s.mixer.waveforms = !s.mixer.waveforms;
    s.mixer.waves.clear();
}

/// The label of Switch auto-bypass for all plugins (mixer Options, TOOLS, the instrument rack's options menu).
pub const AUTO_BYPASS_ALL_LABEL: &str = "Switch auto-bypass for all plugins";

/// Switch auto-bypass for all plugins (spec: ui/channel-switches.md §5): every plugin's Auto-bypass when silent (the
/// mixer slots' and the plugin channels', `os_model::PluginCpu::smart_disable`) on when one is off, as the original
/// does; with all of them on, all off (Lemon Studio's choice: the original's answer there was not observed). The
/// plugins inside containers have switches of their own (`crate::container::Member::cpu`) and are switched with them.
/// No message, as in the original. Returns whether there was a plugin to switch.
pub(crate) fn switch_auto_bypass(s: &mut State) -> bool {
    let (mut members, mut off) = (0, false);
    crate::container::each_member_cpu(&mut s.project, |c| {
        members += 1;
        off |= !c.smart_disable;
    });
    let p = &mut *s.session.project;
    let slots = p.mixer.iter_mut().flat_map(|m| m.slot_cpu.iter_mut().zip(&m.slots).filter(|(_, p)| p.is_some()).map(|(c, _)| c));
    let channels = p.channels.iter_mut().filter(|c| c.kind == os_model::ChannelKind::Plugin).map(|c| &mut c.misc.cpu);
    let mut all: Vec<&mut os_model::PluginCpu> = slots.chain(channels).collect();
    if all.is_empty() && members == 0 {
        return false;
    }
    let on = off || all.iter().any(|c| !c.smart_disable);
    for c in &mut all {
        c.smart_disable = on;
    }
    crate::container::each_member_cpu(&mut s.project, |c| c.smart_disable = on);
    changed(s);
    true
}

/// Selects `n` as a click with these modifiers does (§2): plain = only it, Ctrl = add it.
pub fn select(s: &mut State, n: u16, ctrl: bool) {
    if !(ctrl && is_selected(s, n)) {
        // A selection made again, even of the same tracks, starts from the faders as they are (spec: ui/mixer.md §4).
        s.mixer.faders = FaderGroup::default();
    }
    if ctrl {
        let cur = s.selected_mixer;
        if !s.mixer.sel.contains(&cur) {
            s.mixer.sel.push(cur);
        }
        if !s.mixer.sel.contains(&n) {
            s.mixer.sel.push(n);
        }
    } else {
        s.mixer.sel.clear();
    }
    s.selected_mixer = n;
}

pub(crate) fn fader_group(s:&State,t:u16)->Vec<(u16,f64)> {
    let group=if selected(s).contains(&t){selected(s)}else{vec![t]};
    group.into_iter().filter(|&n| !locked(s, n))
        .filter_map(|n| track(s, n).map(|_| (n, s.displayed_volume(n)))).collect()
}
pub(crate) fn move_faders(s:&mut State,group:&[(u16,f64)],leader:u16,start:f64,delta:f64)->f64{
    let end=(start+delta).clamp(0.,1.);
    let gain=os_engine::laws::fader_gain;
    for &(track,value) in group {
        let level=if track==leader || start==0. && value==0. {end}
            else if start==0. || end==start {value}
            else {(0.8*(10.*gain(value)*(gain(end)/gain(start))).ln_1p()/11f64.ln()).clamp(0.,1.)};
        if let Some(m)=track_mut(s,track){m.volume=Some(level);}
    }
    end
}
pub(crate) fn snapshot_faders(s:&mut State,group:&[(u16,f64)]) {
    if let [(track, _)] = group {
        crate::history::fader(s, *track, false);
        return;
    }
    if !crate::prefs::check(&crate::prefs::UNDO_KNOB_TWEAKS) { return; }
    let snaps=group.iter().filter_map(|(n,_)|track(s,*n).map(|m|crate::history::Snap::Fader(*n,m.volume))).collect();
    crate::history::record(s,"Mixer group volume",crate::history::Snap::Several(snaps));
}

pub const LOCK_MESSAGE: &str = "A Mixer channel or group is locked. Unlock it to make changes.";
pub const GROUP_LOCK_VISIBILITY: &str = "visible_mixer-group-lock";

/// The first channel of the separator-delimited group containing this insert.
fn group_leader(s: &State, t: u16) -> Option<&MixerTrack> {
    if t == 0 || t > inserts(s) { return None; }
    s.project.mixer.iter().filter(|m| m.index > 0 && m.index <= t && m.separator).max_by_key(|m| m.index)
}

pub(crate) fn group_locked(s: &State, t: u16) -> bool {
    group_leader(s, t).is_some_and(|m| m.group_locked)
}

fn group_structure_locked(s: &State, t: u16) -> bool {
    group_locked(s, t)
        || t > 1 && track(s, t).is_some_and(|m| m.separator) && group_locked(s, t - 1)
}

fn group_shift_locked(s: &State, at: u16) -> bool {
    (at..=inserts(s)).any(|t| group_structure_locked(s, t))
}

fn toggle_group_lock(app: &mut App, t: u16) -> Option<String> {
    let leader = group_leader(&app.state, t)?;
    let (index, was) = (leader.index, leader.group_locked);
    crate::history::record(&mut app.state, "Mixer group lock", crate::history::Snap::MixerGroupLock(index, was));
    track_mut(&mut app.state, index)?.group_locked = !was;
    if !was { close_locked_editors(app); }
    app.invalidate();
    Some(format!("{} group {}", name(&app.state, index), if was { "unlocked" } else { "locked" }))
}

/// Whether manual edits to this channel are protected by either lock.
pub fn locked(s: &State, track: u16) -> bool {
    individually_locked(s, track) || group_locked(s, track)
}

pub(crate) fn individually_locked(s: &State, track: u16) -> bool {
    s.project.mixer.get(usize::from(track)).filter(|m| m.index == track)
        .or_else(|| self::track(s, track)).is_some_and(|m| m.edit_locked)
}

fn protected_routes(s: &State, t: u16) -> bool {
    locked(s, t)
        || track(s, t).is_some_and(|m| m.routes.iter().any(|&dst| locked(s, dst)))
        || s.project.mixer.iter().any(|m| m.routes.contains(&t) && locked(s, m.index))
}

pub fn locked_effect(s: &State, key: usize) -> bool {
    crate::plugins::fx_of(key).is_some_and(|(t, _)| locked(s, t))
}

pub fn locked_knob(s: &State, id: crate::knobs::KnobId) -> bool {
    use crate::knobs::KnobId::*;
    match id {
        MixPan(t) | MixSep(t) | SlotMix(t, _) | Eq(t, ..) | Strip(t, _) => locked(s, t),
        Send(src, dst) => locked(s, src) || locked(s, dst),
        _ => false,
    }
}

fn locked_hit(s: &State, hit: MHit) -> bool {
    match hit {
        MHit::Led(t) | MHit::Solo(t) | MHit::Polarity(t) | MHit::Swap(t) | MHit::Effects(t) | MHit::StripBypass(t)
        | MHit::Disk(t) | MHit::Input(t) | MHit::HardwareOutput(t) | MHit::CompProfile(t) | MHit::TuneLearn(t)
        | MHit::TunePower(t) | MHit::DriveType(t) | MHit::TrackSlot(t, _) => locked(s, t),
        MHit::Route(dst) | MHit::Unroute(dst) => locked(s, dst) || locked(s, s.selected_mixer),
        MHit::SlotName(_) | MHit::SlotArrow(_) | MHit::SlotLed(_) | MHit::AddSlot | MHit::AttachedAddSlot(_) | MHit::DeleteExtraSlot
        | MHit::EqGraph | MHit::OpenEq | MHit::EqPosition | MHit::EqBypass => locked(s, s.selected_mixer),
        MHit::MasterAssistant | MHit::MasterAssistantToggle => locked(s, 0),
        _ => false,
    }
}

pub(crate) fn locked_action(s: &State, action: &Action) -> bool {
    match *action {
        Action::Mix(hit) => locked_hit(s, hit),
        Action::Fader(t) => locked(s, t),
        Action::PlLevel(level) | Action::PlPan(level) => level.locked(s),
        Action::Knob(id) => locked_knob(s, id),
        Action::GenericValue(key, _) => locked_effect(s, key),
        _ => false,
    }
}

fn toggle_lock(app: &mut App, t: u16) -> Option<String> {
    let was = track(&app.state, t)?.edit_locked;
    crate::history::record(&mut app.state, "Mixer channel lock", crate::history::Snap::MixerLock(t, was));
    track_mut(&mut app.state, t)?.edit_locked = !was;
    if !was { close_locked_editors(app); }
    app.invalidate();
    let status = match (was, group_locked(&app.state, t)) {
        (true, true) => "individual lock removed (group remains locked)",
        (false, true) => "individually locked",
        (true, false) => "unlocked",
        (false, false) => "locked",
    };
    Some(format!("{} {status}", name(&app.state, t)))
}

pub(crate) fn close_locked_editors(app: &mut App) {
    if app.state.params.generic_editor.is_some_and(|key| locked_effect(&app.state, key)) {
        app.state.params.generic_editor = None;
    }
    #[cfg(plugin_windows)]
    {
        let keys: Vec<_> = app.plugins.hosted.keys().copied()
            .filter(|&key| locked_effect(&app.state, key)).collect();
        for key in keys {
            app.editors.close_if_open(&mut app.state.session.plugins, key);
            #[cfg(any(windows, target_os = "macos"))]
            app.editors.close_rack(&mut app.state.session.plugins, key);
            app.state.hide(Win::Hosted(key));
        }
    }
}

/// Left click (or press) on a mixer control.
pub fn hit(app: &mut App, h: MHit) -> Option<String> {
    if h==MHit::AttachedInspector{crate::workspace_visibility::toggle(crate::attached_mixer::VISIBILITY);app.invalidate();return None;}
    if let MHit::AttachedPiano(row)=h{return crate::attached_mixer::piano(app,row,false);}
    if let MHit::PlaylistInstrument(row)=h{return crate::playlist_tracks::open_instrument(app,row);}
    if let MHit::PlaylistInstruments(row)=h{return crate::playlist_tracks::instrument_menu(app,row);}
    if let MHit::AttachedSlot(k,_)=h{return hit(app,MHit::SlotName(k));}
    if let MHit::AttachedRecord(row)=h{return crate::attached_mixer::record_lane(app,row);}
    if h == MHit::MixAssistant { crate::mix_assistant::open(app); return None; }
    if h==MHit::AttachPlaylist {crate::attached_mixer::toggle(app);return None;}
    if let MHit::Lock(t) = h { return toggle_lock(app, t); }
    if locked_hit(&app.state, h) { return Some(LOCK_MESSAGE.into()); }
    if let MHit::Led(n)=h && app.alt {
        solo_with(&mut app.state,n,true);
        return None;
    }
    if let MHit::Solo(n) = h {
        solo_with(&mut app.state, n, app.alt);
        return None;
    }
    if h==MHit::MasterAssistant {crate::master_assistant::open(app,false);return None;}
    if h==MHit::MasterAssistantToggle {crate::master_assistant::open(app,true);return None;}
    if h==MHit::Headphones {crate::headphones::open(app);return None;}
    if h==MHit::HeadphonesToggle {crate::headphones::toggle(app);return None;}
    if let MHit::Jump(_, section) = h {
        if let Some(n) = section.target(&app.state) {
            app.scroll_set(crate::app::Scroll::MixerX, crate::views::mixer::channel_offset(&app.state,n));
            app.invalidate();
        }
        return None;
    }
    if let MHit::Disk(t)=h{return app.arm_mixer_disk(t);}
    let (ctrl, shift) = (app.ctrl, app.shift);
    let at = app.mouse;
    let s = &mut app.state;
    match h {
        MHit::AttachedLayout=>{let n=s.selected_mixer;let items=["Standard","Custom strip","Vox strip"].into_iter().enumerate().map(|(i,label)|PItem::new(label,Cmd::Mixer(MCmd::ChannelLayout(n,i as u8))).mark(Mark::Radio(track(s,n).is_some_and(|m|m.channel_layout==i as u8)))).collect();s.playlist.popup=Some(Popup{x:at.0,y:at.1+12.,items,sub:None,scroll:[0;2],cascade:vec![]});None},
        MHit::PlaylistInstrument(_) | MHit::PlaylistInstruments(_) | MHit::AttachedSendLabel(_) | MHit::AttachedInspector | MHit::AttachedPiano(_) | MHit::AttachPlaylist | MHit::MixAssistant | MHit::AttachedRecord(_) | MHit::AttachedSlot(..) | MHit::AttachedSlotScroll(_)=>None,
        MHit::AttachedSelect(n)=>{select(s,n,false);None},
        MHit::AttachedChannels=>{
            let items=(0..=inserts(s)).filter(|n|track(s,*n).is_some_and(|m|!m.clip_fx)).map(|n|PItem::new(format!("{n}  {}",name(s,n)),Cmd::Mixer(MCmd::AttachedSelect(n))).mark(Mark::Radio(n==s.selected_mixer))).collect();
            s.playlist.popup=Some(Popup{x:at.0,y:at.1,items,sub:None,scroll:[0;2],cascade:vec![]});None
        },
        MHit::AttachedRouting=>{
            let n=s.selected_mixer;
            let items=(0..=inserts(s)).filter(|d|*d!=n && track(s,*d).is_some_and(|m|!m.clip_fx)).map(|dst|PItem::sub(name(s,dst),vec![
                PItem::new("Send to this channel",Cmd::Mixer(MCmd::Route{dst,only:false,side:false})).mark(Mark::Check(send(s,n,dst).is_some())),
                PItem::new("Route to this channel only",Cmd::Mixer(MCmd::Route{dst,only:true,side:false})),
                PItem::new("Sidechain to this channel",Cmd::Mixer(MCmd::Route{dst,only:false,side:true})),
            ])).collect();
            s.playlist.popup=Some(Popup{x:at.0,y:at.1,items,sub:None,scroll:[0;2],cascade:vec![]});None
        },
        MHit::View(mode) => {
            set_layout(s, mode);
            None
        }
        MHit::RecordingPickup(t)=>{s.playlist.popup=Some(crate::recording_pickup::menu(s,t,at.0,at.1+10.));None}
        MHit::Input(t)=>{s.playlist.popup=Some(crate::mixer_recording::input_menu(s,t,at.0,at.1+10.));None}
        MHit::HardwareOutput(t) => {
            s.playlist.popup = Some(hardware_output_menu(s, t, at, crate::device::current_output()));
            None
        }
        MHit::Disk(_) | MHit::Headphones | MHit::HeadphonesToggle | MHit::MasterAssistant | MHit::MasterAssistantToggle=>None,
        MHit::TunePower(n)=>{
            let m=track(s,n)?;if !m.is_vocal(){return None;}let old=m.tune_enabled;
            crate::history::record(s,"Tune on/off",crate::history::Snap::TuneEnabled(n,old));
            track_mut(s,n)?.tune_enabled=!old;changed(s);None
        },
        MHit::TuneLearn(n)=>{
            static REQUEST:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(1);
            let m=track_mut(s,n)?;
            if m.is_vocal(){m.tune_learn=if m.tune_learn!=0{0}else{REQUEST.fetch_add(1,std::sync::atomic::Ordering::Relaxed).max(1)};changed(s);}
            None
        },
        MHit::Jump(..)|MHit::Solo(_)=>None,
        MHit::Strip(n) | MHit::InsertBoundary(n) => {
            if !ctrl&&is_selected(s,n){s.mixer.sel=selected(s);s.selected_mixer=n;}else{select(s,n,ctrl);}
            None
        }
        MHit::Led(n) => {
            select(s, n, ctrl);
            let m = track_mut(s, n)?;
            m.enabled = !m.enabled;
            changed(s);
            None
        }
        MHit::Polarity(n) => {
            select(s, n, ctrl);
            edit(s, "Mixer track polarity", Region::Track(n), |s| {
                let m = track_mut(s, n)?;
                m.polarity = !m.polarity;
                changed(s);
                Some(())
            })?;
            None
        }
        MHit::Swap(n) => {
            select(s, n, ctrl);
            edit(s, "Mixer track swap", Region::Track(n), |s| {
                let m = track_mut(s, n)?;
                m.swap = !m.swap;
                changed(s);
                Some(())
            })?;
            None
        }
        MHit::Route(dst) => edit(s, ROUTING, Region::Project, |s| route(s, dst, ctrl, shift)),
        MHit::DriveType(n) => {
            let now=track(s,n)?.strip[6];
            let items=os_dsp::channel_strip::DRIVE_TYPES.iter().enumerate().map(|(i,p)|PItem::new(*p,Cmd::Mixer(MCmd::DriveType(n,i as u8))).mark(Mark::Radio(now==i as u16))).collect();
            s.playlist.popup=Some(Popup{x:at.0,y:at.1,items,sub:None,scroll:[0;2], cascade: Vec::new()});
            None
        }
        MHit::CompProfile(n) => {
            let now=track(s,n)?.strip[5];
            let items=os_dsp::channel_strip::PROFILES.iter().enumerate().map(|(i,p)|PItem::new(p.name,Cmd::Mixer(MCmd::CompProfile(n,i as u8))).mark(Mark::Radio(now==i as u16))).collect();
            s.playlist.popup=Some(Popup {x:at.0,y:at.1,items,sub:None,scroll:[0;2], cascade: Vec::new()});
            None
        }
        MHit::Meter(n) => {
            select(s,n,false);
            if !s.mixer.peak_view.remove(&n) { s.mixer.peak_view.insert(n); }
            None
        }
        MHit::AllEffects => {
            if s.project.mixer.iter().all(|m| !m.slots_enabled) {
                let editable: Vec<_> = s.project.mixer.iter().filter(|m| !locked(s, m.index)).map(|m| m.index).collect();
                let snaps = s.project.mixer.iter().map(|m| crate::history::Snap::Effects(m.index, false, s.mixer.all_fx_bypassed)).collect();
                crate::history::record(s, "Enable all mixer effects", crate::history::Snap::Several(snaps));
                for t in editable {
                    if let Some(m) = track_mut(s, t) { m.slots_enabled = true; }
                }
                s.mixer.all_fx_bypassed=false;
            } else {
                crate::history::record(s, "All mixer effects bypass", crate::history::Snap::AllEffects(s.mixer.all_fx_bypassed));
                s.mixer.all_fx_bypassed = !s.mixer.all_fx_bypassed;
            }
            changed(s);
            None
        }
        MHit::StripBypass(n) => {
            let old=track(s,n)?.strip_bypassed;
            crate::history::record(s,"Mixer knobs bypass",crate::history::Snap::StripBypass(n,old));
            track_mut(s,n)?.strip_bypassed=!old;
            changed(s);
            None
        }
        MHit::Effects(n) => {
            let group=if is_selected(s,n){selected(s)}else{select(s,n,ctrl);selected(s)};let enabled=track(s,n)?.slots_enabled;let global=s.mixer.all_fx_bypassed;
            let snaps=group.iter().filter_map(|t|track(s,*t).map(|m|crate::history::Snap::Effects(*t,m.slots_enabled,global))).collect();crate::history::record(s,"Selected mixer effects",crate::history::Snap::Several(snaps));s.mixer.all_fx_bypassed=false;
            for t in group{if !locked(s,t) && let Some(m)=track_mut(s,t){m.slots_enabled=global||!enabled;}}changed(s);None
        }
        MHit::Unroute(dst) => {
            let cur = s.selected_mixer;
            edit(s, ROUTING, Region::Track(cur), |s| {
                let m = track_mut(s, cur)?;
                m.routes.retain(|&r| r != dst);
                m.send_levels.retain(|&(d, _)| d != dst);
                changed(s);
                Some(format!("{} no longer sends to {}", name(s, cur), name(s, dst)))
            })
        }
        MHit::Add => {
            let n = edit(s, INSERT, Region::Project, |s| add_undoable_track(s, None));
            Some(format!("Added {}", name(s, n)))
        }
        MHit::InsertBefore(n) => {
            if group_shift_locked(s, n) { return Some(LOCK_MESSAGE.into()); }
            if s.rec.audio {return Some("Stop the take before inserting mixer tracks".into());}
            let n=add_undoable_track(s,Some(n));
            Some(format!("Added {}",name(s,n)))
        }
        MHit::AddAfter => {
            if group_shift_locked(s, s.selected_mixer + 1) { return Some(LOCK_MESSAGE.into()); }
            let n = edit(s, INSERT, Region::Project, |s| add_undoable_track(s, Some(s.selected_mixer + 1)));
            Some(format!("Added {}", name(s, n)))
        }
        MHit::Options => {
            s.playlist.popup = Some(options_menu(s, at.0, at.1 + 10.0));
            None
        }
        MHit::Layout => {
            s.playlist.popup = Some(layout_menu(s, at.0, at.1 + 10.0));
            None
        }
        MHit::SlotScroll => None,
        MHit::AttachedAddSlot(visible) => {
            let n = s.selected_mixer;
            let count = slot_count(s,n);
            if count < user_slot_capacity(s,n) {
                s.mixer.slots_shown.insert(n,count+1);
                s.mixer.slot_scroll.insert(n,(count+1).saturating_sub(visible));
            }
            None
        }
        MHit::AddSlot => { let n=s.selected_mixer;let count=slot_count(s,n).saturating_add(1).min(user_slot_capacity(s,n));s.mixer.slots_shown.insert(n,count);s.mixer.slot_scroll.insert(n,count.saturating_sub(10)); None },
        MHit::DeleteExtraSlot => {
            let track = s.selected_mixer;
            if has_extra_slot(s, track) {
                let count = slot_count(s, track) - 1;
                s.mixer.slots_shown.insert(track, count);
                let scroll = s.mixer.slot_scroll.entry(track).or_default();
                *scroll = (*scroll).min(count - 10);
                s.mixer.wheel_grab = None;
            }
            None
        }
        MHit::TrackSlot(t,i) => {
            s.selected_mixer=t;
            if slot_name(s,t,i).is_some() {s.mixer.pending.push(FxReq::Toggle {track:t,slot:i});}
            else {s.playlist.popup=Some(effect_menu(s,i,at.0,at.1));}
            None
        }
        MHit::Waveforms => {
            view_waveforms(s);
            None
        }
        MHit::Extra => {
            s.mixer.extra = !s.mixer.extra;
            None
        }
        MHit::SlotName(i) => {
            let t = s.selected_mixer;
            if slot_name(s, t, i).is_some() {
                s.mixer.pending.push(FxReq::Toggle { track: t, slot: i });
            } else {
                effect_palette(app, i, at);
            }
            None
        }
        MHit::SlotArrow(i) => {
            let t = s.selected_mixer;
            if slot_name(s, t, i).is_some() {
                app.state.playlist.popup = Some(slot_menu(app, i, at.0, at.1));
            } else {
                effect_palette(app, i, at);
            }
            None
        }
        MHit::SlotLed(i) => toggle_slot(s, s.selected_mixer, i),
        MHit::InputCombo => {
            s.playlist.popup = input_menu(s, at.0, at.1 + 10.0);
            None
        }
        MHit::Output => {
            s.playlist.popup = Some(output_menu(s, at.0, at.1 + 10.0));
            None
        }
        MHit::RecSource => {
            s.playlist.popup = Some(record_menu(s, at.0, at.1 + 10.0));
            None
        }
        MHit::Arm(n) => {
            let on = !track(s, n)?.armed;
            app.arm_tracks(&[n], on)
        }
        MHit::Latency(n) => {
            select(s, n, ctrl);
            None
        }
        MHit::InLatency => {
            s.playlist.popup = Some(latency_menu(s, s.selected_mixer, true, at.0, at.1 + 10.0));
            None
        }
        MHit::OutLatency => {
            s.playlist.popup = Some(latency_menu(s, s.selected_mixer, false, at.0, at.1 + 10.0));
            None
        }
        MHit::Lock(_) | MHit::Scale | MHit::EqGraph | MHit::OpenEq | MHit::EqPosition | MHit::EqBypass => None,
    }
}

// ---------------------------------------------------------------------------------------------------------
// Audio inputs and outputs (spec: audio/track-io.md)

/// The record sources (event 165) with their menu names and the label under the record-source icon (§2.3).
pub const REC_SOURCES: [(&str, &str); 6] = [
    ("External input only", "EXT"),
    ("External and mixer input", "MIX"),
    ("Post effects", "FX"),
    ("Post EQ", "EQ"),
    ("Post level and panning", "LVL"),
    ("Post track", "TRK"),
];

/// The monitor modes (event 166) with their menu names.
pub const MONITOR_MODES: [(u8, &str); 3] = [(os_model::MONITOR_OFF, "Off"), (os_model::MONITOR_ARMED, "When armed"), (os_model::MONITOR_ON, "On")];

/// The device's inputs as the input menu lists them (§2.1): its stereo pairs, then each input alone, each with its
/// stored number (`device::input_source`: an ASIO driver's, else the system's input device's).
pub fn input_choices(d: Option<&crate::device::InputSource>) -> (Vec<(i32, String)>, Vec<(i32, String)>) {
    let Some(d) = d.filter(|d| !d.names.is_empty()) else { return (Vec::new(), Vec::new()) };
    let n = d.names.len();
    let name = |c: usize| d.names[c].clone();
    let pairs: Vec<(i32, String)> = (0..n / 2).map(|k| (k as i32, format!("{} - {}", name(2 * k), name(2 * k + 1)))).collect();
    let p = pairs.len() as i32;
    (pairs, (0..n).map(|c| (p + c as i32, name(c))).collect())
}

/// The device's outputs as the output menu lists them (§2.1) with their stored numbers: an ASIO driver's stereo pairs
/// (its one output by its name), else one entry, the device.
pub fn output_choices(d: Option<&crate::device::DeviceInfo>) -> Vec<(i32, String)> {
    match d {
        Some(d) if d.host == crate::device::ASIO => {
            let name = |c: usize| d.out_names.get(c).cloned().unwrap_or_else(|| format!("Out {}", c + 1));
            if d.channels == 1 {
                return vec![(0, name(0))];
            }
            (0..d.pairs()).map(|k| (k as i32, format!("{} - {}", name(2 * k), name(2 * k + 1)))).collect()
        }
        Some(d) => vec![(0, d.name.clone())],
        None => vec![(0, "Audio output".into())],
    }
}

/// What a combo shows for stored number `v` among `choices`: "(none)", the entry's name, or "(not available)" for a
/// number the device does not have.
fn choice_label(v: i32, choices: &[(i32, String)]) -> String {
    if v < 0 {
        return "(none)".into();
    }
    choices.iter().find(|c| c.0 == v).map_or_else(|| "(not available)".into(), |c| c.1.clone())
}

/// The input combo's text for track `n`, and whether the device has inputs to choose from.
pub fn input_label(s: &State, n: u16) -> (String, bool) {
    let (pairs, monos) = input_choices(crate::device::input_source().as_ref());
    let v = track(s, n).map_or(-1, |m| m.audio_in);
    let all: Vec<(i32, String)> = pairs.into_iter().chain(monos).collect();
    (choice_label(v, &all), !all.is_empty())
}

/// The output combo's text for track `n`.
pub fn output_label(s: &State, n: u16) -> String {
    let v = track(s, n).map_or(-1, |m| m.audio_out);
    choice_label(v, &output_choices(crate::device::last().as_ref()))
}

/// The input menu of the current track (§1.2): `<driver> - stereo` and its pairs, `<driver> - mono` and the inputs,
/// then "(none)". `None` when the device has no inputs.
fn input_menu(s: &State, x: f32, y: f32) -> Option<Popup> {
    let items = input_items(s, s.selected_mixer, false)?;
    Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() })
}

/// The input choices for track `t`, as its input menu lists them; `marked`: the track's current input marked (an
/// audio track's Select audio input ▸, spec: ui/playlist.md §6c). `None` when the device has no inputs.
pub fn input_items(s: &State, t: u16, marked: bool) -> Option<Vec<PItem>> {
    let d = crate::device::input_source();
    let (pairs, monos) = input_choices(d.as_ref());
    let driver = d.map(|d| d.name).unwrap_or_default();
    if pairs.is_empty() && monos.is_empty() {
        return None;
    }
    let now = track(s, t).map_or(-1, |m| m.audio_in);
    let item = |(v, name): (i32, String)| {
        let it = PItem::new(name, Cmd::Mixer(MCmd::Input(t, v)));
        if marked { it.mark(Mark::Radio(v == now)) } else { it }
    };
    let mut items = Vec::new();
    if !pairs.is_empty() {
        items.push(PItem::head(format!("{driver} - stereo")));
        items.extend(pairs.into_iter().map(item));
    }
    items.push(PItem::head(format!("{driver} - mono")));
    items.extend(monos.into_iter().map(item));
    items.extend([PItem::sep(), item((-1, "(none)".into()))]);
    Some(items)
}

/// The output menu of the current track (§1.2): an ASIO driver's `<driver> - stereo` and its pairs (a Windows device:
/// its name), then "(none)".
fn output_menu(s: &State, x: f32, y: f32) -> Popup {
    let d = crate::device::last();
    let t = s.selected_mixer;
    let mut items = Vec::new();
    if let Some(d) = d.as_ref().filter(|d| d.host == crate::device::ASIO && d.channels > 1) {
        items.push(PItem::head(format!("{} - stereo", d.name)));
    }
    items.extend(output_choices(d.as_ref()).into_iter().map(|(v, name)| PItem::new(name, Cmd::Mixer(MCmd::Output(t, v)))));
    items.extend([PItem::sep(), PItem::new("(none)", Cmd::Mixer(MCmd::Output(t, -1)))]);
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// The record-source icon's menu (§1.3): the record source, then the monitor mode, each choice marked.
fn record_menu(s: &State, x: f32, y: f32) -> Popup {
    let t = s.selected_mixer;
    let (source, monitor) = track(s, t).map_or((os_model::REC_POST_EQ, os_model::MONITOR_ARMED), |m| (m.rec_source, m.monitor));
    let mut items = vec![PItem::head("Record")];
    for (k, (label, _)) in REC_SOURCES.iter().enumerate() {
        items.push(PItem::new(*label, Cmd::Mixer(MCmd::RecSource(t, k as u8))).mark(Mark::Radio(usize::from(source) == k)));
    }
    items.push(PItem::head("Monitor external input"));
    for (v, label) in MONITOR_MODES {
        items.push(PItem::new(label, Cmd::Mixer(MCmd::Monitor(t, v))).mark(Mark::Radio(monitor == v)));
    }
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// A latency setting as the right panel's combo and the hints show it: "(none)", "12 ms", "-3.5 ms".
pub fn latency_text(ms: f32) -> String {
    if ms == 0.0 {
        return "(none)".into();
    }
    let t = format!("{ms:.2}");
    format!("{} ms", t.trim_end_matches('0').trim_end_matches('.'))
}

/// The input clock's (`input`) or the track latency combo's menu (spec: audio/track-io.md §1.1, §2.6): Reset, Set in
/// ms / samples / beats; the original's other entries are greyed (its own greyed ones checked as it shows them).
fn latency_menu(s: &State, t: u16, input: bool, x: f32, y: f32) -> Popup {
    use crate::typein::LatUnit;
    let now = track(s, t).map_or(0.0, |m| if input { m.latency_in } else { m.latency_out });
    let set = |label: &'static str, u: LatUnit| PItem::new(label, Cmd::Mixer(MCmd::Latency(t, input, Some(u))));
    let reset = PItem::new("Reset", Cmd::Mixer(MCmd::Latency(t, input, None)));
    let mut items = vec![
        PItem::head(format!("{} latency: {}", if input { "Input" } else { "Track" }, latency_text(now))),
        if now == 0.0 { reset.off() } else { reset },
        set("Set in ms...", LatUnit::Ms),
        set("Set in samples...", LatUnit::Samples),
        set("Set in beats...", LatUnit::Beats),
    ];
    if input {
        let on = track(s, t).is_some_and(|m| m.adjust_recorded);
        items.extend([
            PItem::sep(),
            PItem::new("Adjust position of recorded audio", Cmd::Mixer(MCmd::LatencyCheck(t, true, !on))).mark(Mark::Check(on)),
        ]);
    } else {
        let on = track(s, t).is_some_and(|m| m.delay_output);
        let delay = PItem::new("Delay audio output", Cmd::Mixer(MCmd::LatencyCheck(t, false, !on))).mark(Mark::Check(on));
        items.extend([
            PItem::sub("Set from", vec![PItem::not_yet("(nothing to set it from)")]),
            PItem::sep(),
            if t == 0 { delay.off() } else { delay },
            PItem::head("Bypass track latency compensation"),
            PItem::not_yet("Never").mark(Mark::Radio(true)),
            PItem::not_yet("Always").mark(Mark::Radio(false)),
            PItem::not_yet("When recording or not playing").mark(Mark::Radio(false)),
        ]);
    }
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Sets track `t`'s input (`input`) or output latency setting, in ms: one undo step, "Track latency"; playback takes it
/// at once (delay compensation works it out again).
pub(crate) fn set_latency(s: &mut State, t: u16, input: bool, ms: f32) {
    if track(s, t).is_none_or(|m| (if input { m.latency_in } else { m.latency_out }) == ms) {
        return;
    }
    edit(s, LATENCY, Region::Track(t), |s| {
        if let Some(m) = track_mut(s, t) {
            if input {
                m.latency_in = ms;
            } else {
                m.latency_out = ms;
            }
        }
        changed(s);
    });
    s.message = Some(format!("{} - {} latency: {}", name(s, t), if input { "Input" } else { "Track" }, latency_text(ms)));
}

/// Turns track `t`'s Adjust position of recorded audio (`input`) or Delay audio output on or off: one undo step, "Track
/// latency", saved with the project (event 236 flags 0x8000 / 0x4000); playback takes it at once.
pub fn set_latency_check(s: &mut State, t: u16, input: bool, on: bool) {
    if track(s, t).is_none_or(|m| (if input { m.adjust_recorded } else { m.delay_output }) == on) {
        return;
    }
    edit(s, LATENCY, Region::Track(t), |s| {
        if let Some(m) = track_mut(s, t) {
            if input {
                m.adjust_recorded = on;
            } else {
                m.delay_output = on;
            }
        }
        changed(s);
    });
    let what = if input { "Adjust position of recorded audio" } else { "Delay audio output" };
    s.message = Some(format!("{} - {what}: {}", name(s, t), if on { "on" } else { "off" }));
}

/// The undo step of a latency setting.
pub const LATENCY: &str = "Track latency";

/// Track `t` takes its input alone (the External input question's Yes).
pub(crate) fn external_only(s: &mut State, t: u16) {
    if let Some(m) = track_mut(s, t) {
        m.rec_source = os_model::REC_EXTERNAL;
        changed(s);
    }
}

/// Sets one of track `t`'s input, output, record source or monitor mode (`f`) as an undoable edit, unless it is so
/// already.
fn set_io(s: &mut State, t: u16, f: impl Fn(&mut MixerTrack)) -> bool {
    let Some(m) = track(s, t) else { return false };
    let mut after = m.clone();
    f(&mut after);
    if after == *m {
        return false;
    }
    crate::history::track_io(s, t);
    if let Some(m) = track_mut(s, t) {
        f(m);
    }
    changed(s);
    true
}

// The equaliser graph `g` spans the frequency knob's range left to right (10 Hz .. 16 kHz) and ±18 dB over its
// half-height less 4 px (spec: ui/mixer.md §8).

/// The frequency position 0..1 at `x`.
pub fn eq_graph_pos(g: os_ui::Rect, x: f32) -> f32 {
    ((x - g.x - 1.0) / (g.w - 2.0)).clamp(0.0, 1.0)
}

/// The gain at `y`, in dB.
pub fn eq_graph_db(g: os_ui::Rect, y: f32) -> f32 {
    ((g.cy() - y) / (g.h / 2.0 - 4.0) * 18.0).clamp(-18.0, 18.0)
}

/// The band of the current track a press at `x` tweaks: the one whose frequency is nearest.
pub fn eq_band_at(s: &State, g: os_ui::Rect, x: f32) -> u8 {
    let p = eq_graph_pos(g, x);
    let settings = crate::mini_eq::settings(s, s.selected_mixer);
    (0..7).min_by(|&a, &b| (settings.bands[a].freq-p as f64).abs().total_cmp(&(settings.bands[b].freq-p as f64).abs())).unwrap_or(0) as u8
}

pub fn eq_graph_hint(s: &State, g: os_ui::Rect, x: f32) -> String {
    let hz = os_engine::effects::eq::freq_hz(eq_graph_pos(g,x) as f64);
    format!("{hz:.0}Hz  Tweak band {}",eq_band_at(s,g,x)+1)
}


/// Right click on a mixer control. Returns false when it is not handled here (knob menus).
pub fn right(app: &mut App, h: MHit) -> bool {
    if let MHit::AttachedRecord(row)=h{app.state.message=crate::playlist_tracks::input_menu(app,row);return true;}
    if let MHit::PlaylistInstrument(row)|MHit::PlaylistInstruments(row)=h{app.state.message=crate::playlist_tracks::instrument_menu(app,row);return true;}
    if h == MHit::AttachedInspector {
        let items = attached_inspector_items(&app.state);
        app.state.playlist.popup = Some(Popup {
            x: app.mouse.0, y: app.mouse.1+12., items, sub: None, scroll: [0;2], cascade: Vec::new(),
        });
        app.invalidate();
        return true;
    }
    if let MHit::AttachedPiano(row)=h{app.state.message=crate::attached_mixer::piano(app,row,true);app.invalidate();return true;}
    if let MHit::AttachedSlot(k,_)=h{return right(app,MHit::SlotName(k));}
    if locked_hit(&app.state, h) { app.state.message = Some(LOCK_MESSAGE.into()); return true; }
    if let MHit::TrackSlot(t,i)=h {
        app.state.selected_mixer=t;
        let menu=if slot_name(&app.state,t,i).is_some(){slot_menu(app,i,app.mouse.0,app.mouse.1)}else{effect_menu(&app.state,i,app.mouse.0,app.mouse.1)};
        app.state.playlist.popup=Some(menu);
        return true;
    }
    let at = app.mouse;
    let s = &mut app.state;
    match h {
        MHit::TuneLearn(n)=>s.playlist.popup=Some(tune_menu(s,n,at.0,at.1,false)),
        MHit::Input(t)|MHit::Disk(t)=>s.playlist.popup=Some(crate::mixer_recording::input_menu(s,t,at.0,at.1+10.)),
        MHit::HardwareOutput(t) => s.playlist.popup = Some(hardware_output_menu(s, t, at, crate::device::current_output())),
        MHit::AttachedRecord(row)=>{if let Some(n)=crate::attached_mixer::owner(s,row){s.playlist.popup=Some(crate::mixer_recording::input_menu(s,n,at.0,at.1+10.));}},
        MHit::Lock(n) => {
            let mut items = vec![channel_lock_item(s, n)];
            items.extend(group_lock_item(s, n));
            s.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
        }
        MHit::Strip(n) => {
            if !is_selected(s, n) {
                select(s, n, false);
            }
            s.playlist.popup = Some(track_menu(s, n, at.0, at.1));
        }
        MHit::Add => s.playlist.popup = Some(track_menu(s, s.selected_mixer, at.0, at.1)),
        MHit::Arm(n) => app.choose_rec_file(n),
        MHit::Led(n) | MHit::Solo(n) => solo(s, n),
        MHit::Route(dst) => {
            let items = vec![
                PItem::new("Route to this track", Cmd::Mixer(MCmd::Route { dst, only: false, side: false })),
                PItem::new("Route to this track only", Cmd::Mixer(MCmd::Route { dst, only: true, side: false })),
                PItem::sep(),
                PItem::new("Quick Sidechain", Cmd::Mixer(MCmd::QuickSidechain(dst))),
                PItem::new("Sidechain to this track", Cmd::Mixer(MCmd::Route { dst, only: false, side: true })),
                PItem::new("Sidechain to this track only", Cmd::Mixer(MCmd::Route { dst, only: true, side: true })),
            ];
            s.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
        }
        // The slot's plugin menu, like a left click (spec: ui/plugin-menu.md §1).
        MHit::SlotArrow(i) => {
            let t = s.selected_mixer;
            if slot_name(s, t, i).is_some() {
                app.state.playlist.popup = Some(slot_menu(app, i, at.0, at.1));
            } else {
                effect_palette(app, i, at);
            }
        }
        MHit::SlotScroll => {},
        MHit::AddSlot => { let n=s.selected_mixer;let count=slot_count(s,n).saturating_add(1).min(user_slot_capacity(s,n));s.mixer.slots_shown.insert(n,count);s.mixer.slot_scroll.insert(n,count.saturating_sub(10)); },
        MHit::SlotName(i) => {
            let t = s.selected_mixer;
            if slot_name(s, t, i).is_some() {
                s.mixer.pending.push(FxReq::Show { track: t, slot: i });
            } else {
                effect_palette(app, i, at);
            }
        }
        MHit::SlotLed(i) => {
            // Solo the slot: the track's other slots are bypassed (§7).
            let t = s.selected_mixer;
            edit(s, SLOT, Region::Track(t), |s| {
                if let Some(m) = track_mut(s, t) {
                    let only = (0..64).filter(|k|*k!=10).all(|k| m.slot_on[k] == (k == usize::from(i)));
                    for k in (0..64).filter(|k|*k!=10) {
                        m.slot_on[k] = only || k == usize::from(i);
                    }
                    changed(s);
                }
            });
        }
        MHit::Polarity(n) | MHit::Swap(n) => select(s, n, false),
        MHit::Latency(n) => {
            select(s, n, false);
            s.playlist.popup = Some(latency_menu(s, n, false, at.0, at.1));
        }
        MHit::InLatency => s.playlist.popup = Some(latency_menu(s, s.selected_mixer, true, at.0, at.1)),
        MHit::OutLatency => s.playlist.popup = Some(latency_menu(s, s.selected_mixer, false, at.0, at.1)),
        _ => return false,
    }
    true
}

/// Middle click: rename a filled slot (§7).
pub fn middle(app: &mut App, h: MHit) -> bool {
    if locked_hit(&app.state, h) { app.state.message = Some(LOCK_MESSAGE.into()); return true; }
    if let MHit::SlotName(i) = h {
        let t = app.state.selected_mixer;
        if slot_name(&app.state, t, i).is_some() {
            let at = app.mouse;
            crate::playlist::start_edit(&mut app.state, EditTarget::SlotName(t, i), at);
            return true;
        }
    }
    false
}

/// The wheel over effect slot `slot` of the current track (§7): what the slot holds, an effect or nothing, trades places
/// with its neighbour, one slot per notch, up for `notches` > 0. While the mouse stays still, more notches move the
/// same slot, which has left the cursor.
pub fn slot_wheel(app: &mut App, slot: u8, notches: i32) {
    let at = app.mouse;
    let t = app.state.selected_mixer;
    let mut slot = match app.state.mixer.wheel_grab {
        Some((gt, g, m)) if gt == t && m == at => g,
        _ => slot,
    };
    let d: i8 = if notches > 0 { -1 } else { 1 };
    for _ in 0..notches.unsigned_abs() {
        let to = visible_user_slot_index(&app.state,t,slot) as i32 + i32::from(d);
        if !(0..user_slot_capacity(&app.state,t) as i32).contains(&to) {
            break;
        }
        run(app, MCmd::SlotMove(slot, d));
        slot = visible_user_slot(&app.state,t,to as usize);
    }
    app.state.mixer.wheel_grab = Some((t, slot, at));
}

fn start_rename(s: &mut State, n: u16, at: (f32, f32)) {
    if locked(s, n) {
        s.message = Some(LOCK_MESSAGE.into());
    } else {
        crate::playlist::start_edit(s, EditTarget::MixerName(n), at);
    }
}

/// The group track `n` is in (spec: ui/mixer.md §6.1): the inserts from the nearest one at or before it with Separator
/// on up to the next one with it; `None` before the first separator, and for the master.
pub fn group(s: &State, n: u16) -> Option<std::ops::RangeInclusive<u16>> {
    let last = inserts(s);
    if n == 0 || n > last {
        return None;
    }
    let sep = |t: u16| track(s, t).is_some_and(|m| m.separator);
    let first = (1..=n).rev().find(|&t| sep(t))?;
    let end = (n + 1..=last).find(|&t| sep(t)).map_or(last, |t| t - 1);
    Some(first..=end)
}

/// Create group..., Enter in its name box: names track `n` (an empty box keeps its name) and turns Separator on
/// for the first target track and for the track after the last one, as one undo step (spec: ui/mixer.md §6.1).
pub fn create_group(s: &mut State, n: u16, text: &str) {
    let tg: Vec<u16> = targets(s, n).into_iter().filter(|&t| t > 0).collect();
    let (Some(&a), Some(&b)) = (tg.iter().min(), tg.iter().max()) else { return };
    let last = inserts(s);
    let def = format!("Bus {n}");
    let name = text.trim().to_string();
    crate::control::edit(s, "Create group", Region::Project, |s| {
        if let Some(m) = track_mut(s, n).filter(|_| !name.is_empty()) {
            m.name = (name != def).then_some(name);
        }
        for t in [a, b + 1].into_iter().filter(|&t| t <= last) {
            if let Some(m) = track_mut(s, t) {
                m.separator = true;
            }
        }
    });
}

pub(crate) fn rename_track(s: &mut State, n: u16, text: &str) {
    if locked(s, n) { return; }
    let Some(track) = track(s, n) else { return };
    let default = if n == 0 { "Master".to_owned() } else { format!("Bus {n}") };
    let text = text.trim();
    let name = (!text.is_empty() && text != default).then(|| text.to_owned());
    if track.name == name { return; }
    let old_name = track.name.clone();
    crate::history::record(s, "Rename mixer track", crate::history::Snap::TrackName(n, old_name));
    if let Some(track) = track_mut(s, n) { track.name = name; }
}

pub(crate) fn set_track_color(s: &mut State, n: u16, color: Option<Rgb>) {
    let tracks = targets(s, n);
    if tracks.iter().any(|&t| locked(s, t)) { return; }
    let changes: Vec<_> = tracks.into_iter().filter_map(|t| {
        let old = track(s, t)?.color;
        (old != color).then_some((t, old))
    }).collect();
    if changes.is_empty() { return; }
    crate::history::record(s, "Mixer track color", crate::history::Snap::Several(
        changes.iter().map(|&(t, old)| crate::history::Snap::TrackColor(t, old)).collect(),
    ));
    for (t, _) in changes {
        if let Some(track) = track_mut(s, t) { track.color = color; }
    }
}

/// Right click on a LED (§3): solo, or back to all on when it already is the only one audible.
pub fn solo(s: &mut State, n: u16) {
    solo_with(s, n, false);
}

/// Whether the solo in effect is `n`'s own, for its strip's solo button.
pub fn soloed(s: &State, n: u16) -> bool {
    s.mixer.solo.as_ref().is_some_and(|(keep, _)| {
        audible_set(s, keep) && [false, true].into_iter().any(|alt| *keep == solo_keep(s, n, alt))
    })
}

/// The tracks a solo of `n` leaves on: it, the tracks it sends to and, for `alt`, the tracks sending into it.
fn solo_keep(s: &State, n: u16, alt: bool) -> Vec<u16> {
    let group=if is_selected(s,n){selected(s)}else{vec![n]};
    let mut keep=Vec::new();for t in group{keep.extend(reach(s,t,true));if alt{keep.extend(reach(s,t,false));}}
    keep.sort_unstable();keep.dedup();
    keep.push(0);
    keep
}

/// Solo `n` with the tracks it sends to (down to the master) and, for `alt`, the tracks sending into it; back to
/// all on when exactly that set is already the audible one (spec: ui/mixer-track-commands.md §5), or, with "Restore
/// previous state after solo" on, to the states from before the first solo (a solo moved to another track keeps them;
/// spec: ui/settings-choices.md "Miscellaneous").
pub fn solo_with(s: &mut State, n: u16, alt: bool) {
    if locked(s, n) { return; }
    let keep = solo_keep(s, n, alt);
    s.session.control.settle(&mut s.session.project);
    let soloed = audible_set(s, &keep);
    // A solo still in effect (the last solo's set, untouched since) keeps the states saved when it started.
    let in_solo = s.mixer.solo.as_ref().is_some_and(|(k, _)| audible_set(s, k));
    let before = match &s.mixer.solo {
        Some((_, b)) if in_solo => b.clone(),
        _ => s.project.mixer.iter().map(|m| (m.index, m.enabled)).collect(),
    };
    let back = soloed && in_solo && crate::prefs::check(&crate::prefs::RESTORE_AFTER_SOLO);
    let enabled = |track| if back {
        before.iter().find(|b| b.0 == track).is_none_or(|b| b.1)
    } else {
        soloed || keep.contains(&track)
    };
    // Locked tracks retain their saved mute state. Their temporary solo mask is
    // applied to the playback copy, so they cannot veto solo on another track.
    let locked_tracks: Vec<_> = s.project.mixer.iter().filter(|m| locked(s, m.index)).map(|m| m.index).collect();
    for m in &mut s.project.mixer {
        if !locked_tracks.contains(&m.index) { m.enabled = enabled(m.index); }
    }
    s.mixer.solo = (!soloed).then_some((keep, before));
    changed(s);
}

/// The audible state includes temporary audition of locked tracks.
pub fn audible(s: &State, n: u16) -> bool {
    if locked(s, n) && let Some((keep, _)) = &s.mixer.solo {
        return n == 0 || keep.contains(&n);
    }
    track(s, n).is_none_or(|m| m.enabled)
}

/// The tracks on besides the master are exactly `keep`.
fn audible_set(s: &State, keep: &[u16]) -> bool {
    s.project.mixer.iter().all(|m| m.index == 0 || keep.contains(&m.index) == audible(s, m.index))
}

/// `n` and every track it reaches through sends (`down`), or every track reaching it (`!down`).
fn reach(s: &State, n: u16, down: bool) -> Vec<u16> {
    let mut seen = vec![n];
    let mut i = 0;
    while i < seen.len() {
        let t = seen[i];
        let next: Vec<u16> = if down {
            track(s, t).map(|m| m.routes.clone()).unwrap_or_default()
        } else {
            s.project.mixer.iter().filter(|m| m.routes.contains(&t)).map(|m| m.index).collect()
        };
        for r in next {
            if !seen.contains(&r) {
                seen.push(r);
            }
        }
        i += 1;
    }
    seen
}

/// Names track `t` after channel row `r` and gives it the channel's colour (spec: ui/mixer-track-commands.md §1,
/// §2). The master keeps its name.
fn name_after(s: &mut State, t: u16, r: usize) {
    if t == 0 {
        return;
    }
    let nm = crate::rack::channel_name(s, r);
    let col = s.project.channels.get(r).and_then(|c| c.color);
    if let Some(m) = track_mut(s, t) {
        m.name = Some(nm);
        if col.is_some() {
            m.color = col;
        }
    }
}

/// The rack's selected channels (the piano roll's channel when none is selected), in rack order.
fn selected_channels(s: &State) -> Vec<usize> {
    let n = s.project.channels.len();
    let rows: Vec<usize> = s.rack.sel.iter().copied().filter(|&r| r < n).collect();
    if rows.is_empty() && s.selected_channel < n { vec![s.selected_channel] } else { rows }
}

/// Channel routing ▸ (spec: ui/mixer-track-commands.md §2): the selected channels go to `dst` (named after the first),
/// or one per track from `dst` on (`spread`; channels past the last insert stay). `dst` becomes the current track.
pub fn route_channels(s: &mut State, dst: u16, spread: bool) -> Option<String> {
    let rows = selected_channels(s);
    let first = *rows.first()?;
    let max = inserts(s);
    let mut moved = 0;
    for (k, &r) in rows.iter().enumerate() {
        let t = if spread { dst + k as u16 } else { dst };
        if t > max {
            break;
        }
        if locked(s, t) || locked(s, s.project.channels[r].mixer_track) { continue; }
        s.project.channels[r].mixer_track = t;
        if spread || k == 0 {
            name_after(s, t, r);
        }
        moved += 1;
    }
    if moved == 0 && (locked(s, dst) || rows.iter().any(|&r| locked(s, s.project.channels[r].mixer_track))) {
        return Some(LOCK_MESSAGE.into());
    }
    s.mixer.sel.clear();
    s.selected_mixer = dst;
    changed(s);
    Some(if moved == 1 {
        format!("Routed {} to {}", crate::rack::channel_name(s, first), name(s, dst))
    } else {
        format!("Routed {moved} channels")
    })
}

/// Route to free mixer track (spec: ui/mixer-track-commands.md §1): a channel alone on its insert keeps it, the others
/// move to the lowest insert no channel uses (a new track when none is free); the track is named after the channel
/// and becomes the current one.
pub fn route_free(s: &mut State, rows: &[usize]) -> Option<String> {
    let mut last = None;
    for &r in rows {
        let Some(cur) = s.project.channels.get(r).map(|c| c.mixer_track) else { continue };
        if locked(s, cur) { continue; }
        let alone = cur != 0 && cur <= inserts(s) && !s.project.channels.iter().enumerate().any(|(i, c)| i != r && c.mixer_track == cur);
        let t = if alone {
            cur
        } else {
            match (1..=inserts(s)).find(|t| !locked(s, *t) && !s.project.channels.iter().any(|c| c.mixer_track == *t)) {
                Some(t) => t,
                None => add_track(s, None),
            }
        };
        s.project.channels[r].mixer_track = t;
        name_after(s, t, r);
        last = Some((r, t));
    }
    let (r, t) = last?;
    s.mixer.sel.clear();
    s.selected_mixer = t;
    changed(s);
    Some(if rows.len() == 1 {
        format!("Routed {} to {}", crate::rack::channel_name(s, r), name(s, t))
    } else {
        format!("Routed {} channels to free tracks", rows.len())
    })
}

/// Select ▸ Tracks this one is routed to / Tracks routed to this one (spec: ui/mixer-track-commands.md §3), for every
/// track the command acts on. The first found becomes the current track.
fn select_linked(s: &mut State, n: u16, down: bool) -> Option<String> {
    let tg = targets(s, n);
    let mut found: Vec<u16> = Vec::new();
    for m in &s.project.mixer {
        let hit = if down { tg.iter().any(|&t| track(s, t).is_some_and(|x| x.routes.contains(&m.index))) } else { m.routes.iter().any(|r| tg.contains(r)) };
        if hit && !tg.contains(&m.index) {
            found.push(m.index);
        }
    }
    let Some(&first) = found.first() else { return Some("No tracks to select".into()) };
    s.selected_mixer = first;
    s.mixer.sel = found;
    None
}

/// The inserts Trim unused tracks deletes (spec: ui/mixer-track-commands.md §4, §6): no channel uses them and (unless
/// `non_empty`) they hold no effect; a track a kept track sends to stays. Master is always kept.
pub fn trim_list(s: &State, non_empty: bool) -> Vec<u16> {
    let n = inserts(s);
    let last_protected = (1..=n).rev().find(|&t| group_structure_locked(s, t)).unwrap_or(0);
    let mut gone: Vec<u16> = (last_protected + 1..=n)
        .filter(|&t| !s.project.channels.iter().any(|c| c.mixer_track == t))
        .filter(|&t| track(s, t).is_none_or(|m| {
            m.hardware_output.is_none() && (non_empty || m.slots.iter().all(Option::is_none))
        }))
        .collect();
    loop {
        let fed: Vec<u16> = gone
            .iter()
            .copied()
            .filter(|&t| s.project.mixer.iter().any(|m| !gone.contains(&m.index) && m.index != t && m.routes.contains(&t)))
            .collect();
        if fed.is_empty() {
            break;
        }
        gone.retain(|t| !fed.contains(t));
    }
    gone
}

/// Deletes the tracks in `gone`: the others close up in order, channels and sends follow them, the mixer gets
/// shorter (spec: ui/mixer-track-commands.md §4).
#[allow(dead_code)]
fn remove_tracks(s: &mut State, gone: &[u16]) -> Option<String> {
    if gone.iter().any(|&t| protected_routes(s, t) || group_shift_locked(s, t)) { return Some(LOCK_MESSAGE.into()); }
    if gone.is_empty() {
        return Some("No unused mixer tracks".into());
    }
    let mut new_of = std::collections::HashMap::new();
    let mut k = 0u16;
    for m in &s.project.mixer {
        if !gone.contains(&m.index) {
            new_of.insert(m.index, k);
            k += 1;
        }
    }
    let m = |t: u16| new_of.get(&t).copied();
    s.mixer.recording.inputs=std::mem::take(&mut s.mixer.recording.inputs).into_iter().filter_map(|(t,i)|Some((m(t)?,i))).collect();
    s.mixer.recording.armed=s.mixer.recording.armed.iter().copied().filter_map(m).collect();
    for &t in gone {
        for slot in 0..64 {
            s.mixer.pending.push(FxReq::Delete { track: t, slot });
        }
    }
    let mut map = Vec::new();
    for (&o, &n) in &new_of {
        if o != n {
            map.extend((0..64u8).map(|slot| ((o, slot), (n, slot))));
        }
    }
    s.mixer.pending.push(FxReq::Remap(map));
    let old = std::mem::take(&mut s.project.mixer);
    s.project.mixer = old
        .into_iter()
        .filter_map(|t| {
            let index = m(t.index)?;
            let routes = t.routes.iter().filter_map(|&r| m(r)).collect();
            let send_levels = t.send_levels.iter().filter_map(|&(d, l)| m(d).map(|d| (d, l))).collect();
            Some(MixerTrack { index, routes, send_levels, ..t })
        })
        .collect();
    s.project.mixer.sort_by_key(|t| t.index);
    for c in s.project.channels.iter_mut() {
        c.mixer_track = m(c.mixer_track).unwrap_or(0);
    }
    // Audio tracks follow their mixer track; one whose track goes is unassigned (spec: ui/playlist.md §6c).
    s.project.remap_link_mixers(m);
    follow_places(s, &m, &|t, k| Some((m(t)?, k)));
    s.selected_mixer = m(s.selected_mixer).unwrap_or(1).min(inserts(s));
    s.mixer.sel = s.mixer.sel.iter().filter_map(|&t| m(t)).collect();
    remap_slot_ui(s, |t, k| Some((m(t)?, k)));
    remap_track_ui(s, &m);
    changed(s);
    Some(format!("Removed {} unused mixer track(s)", gone.len()))
}

/// Routes the selected tracks to `dst` (§5): a normal route at unity, a sidechain at level 0, `only` drops their
/// other routes.
pub fn route(s: &mut State, dst: u16, only: bool, side: bool) -> Option<String> {
    if locked(s, dst) { return Some(LOCK_MESSAGE.into()); }
    let mut msg = None;
    for src in selected(s) {
        if src == dst || src == 0 {
            continue;
        }
        if locked(s, src) || only && track(s, src).is_some_and(|m| m.routes.iter().any(|&t| locked(s, t))) {
            msg = Some(LOCK_MESSAGE.into());
            continue;
        }
        if makes_loop(s, src, dst) {
            msg = Some(format!("Can't route {} to {}: it would make a loop", name(s, src), name(s, dst)));
            continue;
        }
        let m = track_mut(s, src)?;
        if only {
            m.routes.clear();
            m.send_levels.clear();
        }
        if !m.routes.contains(&dst) {
            m.routes.push(dst);
            m.routes.sort_unstable();
        }
        m.send_levels.retain(|&(d, _)| d != dst);
        if side {
            m.send_levels.push((dst, 0.0));
        }
    }
    changed(s);
    msg
}

/// Appends a track (`at` = None) or inserts one before `at`, shifting the later ones; selects it. Returns its number.
fn add_undoable_track(s:&mut State,at:Option<u16>)->u16 {
    let previous=s.selected_mixer;
    let selection=s.mixer.sel.clone();
    let n=add_track(s,at);
    crate::history::record(s,"Insert mixer track",crate::history::Snap::MixerInsert{n,count:1,remove:true,previous,selection});
    s.mixer.insertion_hover=None;s.mixer.insertion_ready=false;
    n
}

pub(crate) const INSERT_MULTIPLE_VISIBILITY: &str = "visible_mixer-insert-multiple";

pub struct InsertTracks {
    pub after: u16,
    pub max: u16,
    pub field: crate::dialog::Field,
}

impl InsertTracks {
    pub fn count(&self) -> Option<u16> {
        self.field.text.parse().ok().filter(|n| (1..=self.max).contains(n))
    }
}

fn insert_capacity(app: &App, after: u16) -> Result<u16, String> {
    let s = &app.state;
    if app.audio_rec.is_some() || s.rec.recording() || !s.mixer.recording.live.is_empty() {
        return Err("Stop recording before inserting mixer tracks".into());
    }
    if after > inserts(s) || track(s, after).is_none() {
        return Err("Choose an existing Mixer channel".into());
    }
    if group_shift_locked(s, after + 1) {
        return Err(LOCK_MESSAGE.into());
    }
    let max = os_model::target::MAX_MIXER_INSERT.saturating_sub(inserts(s));
    if max == 0 {
        return Err("The Mixer has reached its insert limit".into());
    }
    Ok(max)
}

fn ask_insert_tracks(app: &mut App, after: u16) -> Option<String> {
    let max = match insert_capacity(app, after) {
        Ok(max) => max,
        Err(message) => return Some(message),
    };
    let mut field = crate::dialog::Field::default();
    field.set("1");
    field.select_all();
    app.show_form(crate::dialog::Body::MixerInsert(InsertTracks { after, max, field }));
    None
}

pub(crate) fn confirm_insert_tracks(app: &mut App, after: u16, count: u16) {
    let max = match insert_capacity(app, after) {
        Ok(max) => max,
        Err(message) => { app.say(message); return; }
    };
    if !(1..=max).contains(&count) {
        app.say(format!("Enter a track count from 1 to {max}"));
        return;
    }
    let s = &mut app.state;
    let previous = s.selected_mixer;
    let selection = s.mixer.sel.clone();
    let n = insert_tracks(s, Some(after + 1), count);
    crate::history::record(s, "Insert mixer tracks", crate::history::Snap::MixerInsert {
        n, count, remove: true, previous, selection,
    });
    s.mixer.insertion_hover = None;
    s.mixer.insertion_ready = false;
    app.say(if count == 1 { "Inserted 1 Mixer track".into() } else { format!("Inserted {count} Mixer tracks") });
    app.invalidate();
}

pub(crate) fn undo_insert(s: &mut State, n: u16, count: u16) {
    let len = s.project.mixer.len() as u16;
    let end = n + count;
    if n == 0 || end > inserts(s) + 1 { return; }
    for track in n..end {
        for slot in 0..64 {
            s.mixer.pending.push(FxReq::Delete { track, slot });
        }
    }
    s.mixer.slot_names.retain(|(t, _), _| !(n..end).contains(t));
    let shift = |t| if (end..len).contains(&t) { t - count } else { t };
    renumber(s, &shift, end, len, n..end);
    s.project.mixer.truncate(usize::from(len - count));
    changed(s);
}

pub fn add_track(s: &mut State, at: Option<u16>) -> u16 {
    insert_tracks(s, at, 1)
}

pub(crate) fn insert_tracks(s: &mut State, at: Option<u16>, count: u16) -> u16 {
    let last = inserts(s) + 1;
    let n = at.unwrap_or(last).clamp(1, last);
    // Appending after a locked final group must keep the new inserts outside it.
    let new_section = n == last && group_locked(s, last - 1);
    // Temporarily add the tracks at the end, then move the whole block in one
    // permutation so sidechain ports can account for the new master inputs.
    let len = s.project.mixer.len() as u16;
    s.project.mixer.extend((len..len + count).map(|index| {
        let mut track = MixerTrack::new(index);
        track.slots_enabled = false;
        track.separator = new_section && index == len;
        track
    }));
    let shift = |t| {
        if (len..len + count).contains(&t) { n + (t - len) }
        else if (n..len).contains(&t) { t + count }
        else { t }
    };
    renumber(s, &shift, n, len + count, 0..0);
    s.mixer.sel.clear();
    if count > 1 {
        s.mixer.sel.extend(n..n + count);
    }
    s.selected_mixer = n;
    changed(s);
    n
}

/// The most tracks one Insert multiple... adds (Lemon Studio's choice).
pub const INSERT_MAX: u16 = 100;

/// Insert multiple... (the track menu): `text` read as a count (1 to `INSERT_MAX`) of new tracks inserted in front of
/// track `n`, as Insert one inserts one, in one undo step; the first new one becomes current. Spec: the original's
/// manual says its insert entry asks how many tracks to insert in front of the selected one; the box is Lemon
/// Studio's (ui/mixer-track-commands.md §6).
pub fn insert_many(s: &mut State, n: u16, text: &str) -> Option<String> {
    let Ok(k) = text.trim().parse::<u16>() else { return Some(format!("Insert multiple: \"{}\" is not a number", text.trim())) };
    let k = k.clamp(1, INSERT_MAX);
    edit(s, INSERT, Region::Project, |s| {
        for _ in 0..k {
            add_track(s, Some(n));
        }
    });
    Some(format!("Inserted {k} mixer track{}", if k == 1 { "" } else { "s" }))
}

/// Renumbers the touched range, excluding removed tracks from sidechain destinations.
fn renumber(s: &mut State, m: &dyn Fn(u16) -> u16, from: u16, to: u16, removed: std::ops::Range<u16>) {
    s.mixer.recording.inputs=std::mem::take(&mut s.mixer.recording.inputs).into_iter().filter(|(t,_)|!removed.contains(t)).map(|(t,i)|(m(t),i)).collect();
    s.mixer.recording.armed=s.mixer.recording.armed.iter().copied().filter(|t|!removed.contains(t)).map(m).collect();
    if let Some(c)=&mut s.mixer.clipboard {
        c.track.index=m(c.track.index);
        for r in &mut c.track.routes {*r=m(*r);}
        for (r,_) in &mut c.track.send_levels {*r=m(*r);}
    }
    let retarget=|id:u32| {
        use os_model::target::{self as t,Target::*};
        match t::decode(id) {
            MixerVolume(n)=>t::mixer(m(n),t::MIXER_VOLUME),MixerPan(n)=>t::mixer(m(n),t::MIXER_PAN),
            MixerSeparation(n)=>t::mixer(m(n),t::MIXER_SEPARATION),
            MixerEq(n,b,k)=>t::mixer(m(n),[t::EQ_GAIN,t::EQ_FREQ,t::EQ_WIDTH][k as usize]+b),
            MixerStrip(n,k)=>t::strip(m(n),k),MixerSend(n,d)=>t::send(m(n),m(d)),
            SlotOn(n,k)=>t::slot(m(n),k,t::SLOT_ON),SlotMix(n,k)=>t::slot(m(n),k,t::SLOT_MIX),
            SlotParam(n,k,p)=>t::slot_param(m(n),k,p),_=>id,
        }
    };
    // Automations, pattern controls and init controls follow in `follow_places` below; peak links are the fork's own.
    for l in &mut s.project.peak_links {l.source=m(l.source);l.target=retarget(l.target);}
    let old: Vec<MixerTrack> = s.project.mixer.clone();
    for t in &old {
        if t.index >= from && t.index < to {
            let n = m(t.index);
            if let Some(dst) = s.project.mixer.iter_mut().find(|x| x.index == n) {
                *dst = MixerTrack { index: n, ..t.clone() };
            }
        }
    }
    for t in s.project.mixer.iter_mut() {
        for r in t.routes.iter_mut() {
            *r = m(*r);
        }
        for (d, _) in t.send_levels.iter_mut() {
            *d = m(*d);
        }
        t.routes.retain(|&r| r != t.index);
    }
    // Port choices are ordinals of the incoming tracks. Preserve the chosen source after sorting changes.
    for t in &mut s.project.mixer {
        let Some(was)=old.iter().find(|o| !removed.contains(&o.index) && m(o.index)==t.index) else {continue};
        let before:Vec<_>=old.iter().filter(|o|o.index!=was.index && o.routes.contains(&was.index)).map(|o|o.index).collect();
        let mut after:Vec<_>=before.iter().copied().filter(|n| !removed.contains(n)).map(m).collect();after.sort_unstable();
        for slot in t.slots.iter_mut().flatten() {
            if slot.name == crate::plugins::EQ_FILE_NAME {
                use os_engine::effects::eq::routed::{set_sidechain_port, sidechain_port};
                let port = sidechain_port(&slot.state);
                if let Some(source) = port.checked_sub(1).and_then(|k| before.get(k)) {
                    let new_port = after.iter().position(|&n| n == m(*source)).map_or(0, |k| k + 1);
                    set_sidechain_port(&mut slot.state, new_port);
                }
            }
            if slot.name==os_flp::wrapper::WRAPPER {
                for (bus,port) in os_flp::wrapper::input_ports(&slot.state).into_iter().enumerate() {
                    if port>0 {if let Some(src)=before.get(port as usize-1) {if let Some(index)=after.iter().position(|t|*t==m(*src)) {
                        if let Some(state)=os_flp::wrapper::set_input_port(&slot.state,bus,index as i32+1){slot.state=state;}
                    }}}
                }
            }
        }
    }
    for c in s.project.channels.iter_mut() {
        c.mixer_track = m(c.mixer_track);
    }
    for a in &mut s.project.arrangements {
        for t in &mut a.tracks {t.comp=t.comp.map(m);t.attached_mixer=t.attached_mixer.filter(|n|!removed.contains(n)).map(m);}
        a.attached_hidden.retain_mut(|n| if removed.contains(n) { false } else { *n=m(*n); true });
    }
    s.project.remap_link_mixers(|t| Some(m(t)));
    follow_places(s, &|t| Some(m(t)), &|t, k| Some((m(t), k)));
    s.selected_mixer = m(s.selected_mixer);
    s.mixer.sel = s.mixer.sel.iter().map(|&t| m(t)).collect();
    remap_slot_ui(s, |t, k| Some((m(t), k)));
    remap_track_ui(s, |t| Some(m(t)));
    let mut map = Vec::new();
    for t in &old {
        for k in 0..64u8 {
            map.push(((t.index, k), (m(t.index), k)));
        }
    }
    s.mixer.pending.push(FxReq::Remap(map));
    changed(s);
}

/// Move one insert without changing its identity, routing, effects or automation.
pub fn reorder(s: &mut State, from: u16, to: u16, remember: bool) {
    if from == 0 || to == 0 || from == to || from > inserts(s) || to > inserts(s) { return; }
    if s.rec.audio || s.rec.recording() || !s.mixer.recording.live.is_empty() { s.message=Some("Stop recording before moving mixer tracks".into()); return; }
    if remember && (from.min(to)..=from.max(to)).any(|t| group_structure_locked(s, t)) {
        s.message = Some(LOCK_MESSAGE.into());
        return;
    }
    if remember {
        crate::history::record(s,"Move mixer track",crate::history::Snap::MixerMove {
            from:to,to:from,arrangements:s.project.arrangements.clone(),lanes:s.project.instrument_lanes.clone(),
        });
    }
    let m=|t:u16| if t==from {to} else if from<to && t>from && t<=to {t-1} else if from>to && t>=to && t<from {t+1} else {t};
    renumber(s,&m,from.min(to),from.max(to)+1,0..0);
    if remember { sync_playlist_order(s,from.min(to),from.max(to)); }
}

/// Shift+wheel over track `n`'s strip: it becomes the only selected track and moves one place per notch, left for
/// `notches` > 0, as Move left / right do. While the mouse stays still, more notches move the same track, which has left
/// the cursor.
pub fn wheel_move(app: &mut App, n: u16, notches: i32) {
    let at = app.mouse;
    let n = match app.state.mixer.move_grab {
        Some((g, m)) if m == at => g,
        _ => n,
    };
    if n == 0 {
        return;
    }
    select(&mut app.state, n, false);
    for _ in 0..notches.unsigned_abs() {
        let now = app.state.selected_mixer;
        app.state.message = run(app, if notches > 0 { MCmd::MoveLeft(now) } else { MCmd::MoveRight(now) });
    }
    app.state.mixer.move_grab = Some((app.state.selected_mixer, at));
}

/// Stable block movement of the selected inserts, retaining routing and plugin identity.
pub fn reorder_selected(s:&mut State,from:u16,to:u16){
    if locked(s, from) || selected(s).into_iter().any(|t| locked(s, t)) { return; }
 if from==0||to==0||from>inserts(s)||to>inserts(s)||s.rec.audio||s.rec.recording()||!s.mixer.recording.live.is_empty(){return;}
 let mut group=if is_selected(s,from){selected(s)}else{vec![from]};group.retain(|t|*t>0&&*t<=inserts(s));group.sort_unstable();group.dedup();let group_len=group.len();if group.contains(&to){return;}
 let mut order:Vec<_>=(1..=inserts(s)).filter(|t|!group.contains(t)).collect();let Some(at)=order.iter().position(|t|*t==to)else{return};let at=at+usize::from(to>from);order.splice(at..at,group);
 if order.iter().enumerate().any(|(i, &t)| usize::from(t) != i + 1 && group_structure_locked(s, t)) {
    s.message = Some(LOCK_MESSAGE.into());
    return;
 }
 let arrangements=s.project.arrangements.clone();let lanes=s.project.instrument_lanes.clone();
 let mut current:Vec<_>=(1..=inserts(s)).collect();let mut moves=Vec::new();let(mut lo,mut hi)=(inserts(s),1);
 for i in 0..order.len(){if current[i]==order[i]{continue;}let j=current.iter().position(|t|*t==order[i]).unwrap();let(a,b)=((j+1)as u16,(i+1)as u16);moves.push((b,a));reorder(s,a,b,false);let v=current.remove(j);current.insert(i,v);lo=lo.min(a.min(b));hi=hi.max(a.max(b));}
 if !moves.is_empty(){sync_playlist_order(s,lo,hi);moves.reverse();crate::history::record(s,if group_len>1{"Move selected mixer tracks"}else{"Move mixer track"},crate::history::Snap::MixerMoves{moves,arrangements,lanes});}
}

/// Reorder linked rows as whole groups. Mixed-instrument rows and unrelated rows stay in place.
fn sync_playlist_order(s:&mut State,lo:u16,hi:u16) {
    if crate::attached_mixer::active(s){return;}
    use os_model::ClipSource;
    let project = &mut *s.session.project;
    for arr in &mut project.arrangements {
        let mut blocks:Vec<(usize,usize,Option<u16>)>=Vec::new();
        let mut start=0;
        while start<arr.tracks.len() {
            let mut end=start+1;
            while end<arr.tracks.len() && arr.tracks[end].grouped {end+=1;}
            let mut routes=std::collections::BTreeSet::new();
            if let Some(t)=arr.tracks[start].comp {routes.insert(t);}
            for c in arr.clips.iter().filter(|c|usize::from(c.track)>=start && usize::from(c.track)<end) {
                match c.source {
                    ClipSource::Channel(ch)=>{if let Some(ch)=project.channels.iter().find(|v|v.index==ch){routes.insert(ch.mixer_track);}},
                    ClipSource::Pattern(n)=>{if let Some(p)=project.patterns.iter().find(|p|p.number==n){for note in &p.notes {if let Some(ch)=project.channels.iter().find(|c|c.index==note.channel){routes.insert(ch.mixer_track);}}}},
                }
            }
            for lane in project.instrument_lanes.iter().filter(|v|v.1==arr.number && usize::from(v.2)==start) {
                if let Some(ch)=project.channels.iter().find(|c|c.index==lane.0) {routes.insert(ch.mixer_track);}
            }
            let route=if routes.len()==1 {routes.first().copied().filter(|t|*t>=lo&&*t<=hi)} else {None};
            blocks.push((start,end,route));start=end;
        }
        let mut linked:Vec<_>=blocks.iter().copied().filter(|b|b.2.is_some()).collect();
        linked.sort_by_key(|b|b.2);
        let mut linked=linked.into_iter();
        let mut order=Vec::new();
        for b in &blocks {let b=if b.2.is_some(){linked.next().unwrap()}else{*b};order.extend(b.0..b.1);}
        let old=arr.tracks.clone();let mut map=vec![0u16;old.len()];
        for (new,&old_row) in order.iter().enumerate(){map[old_row]=new as u16;arr.tracks[new]=os_model::PlaylistTrack{number:new as u32+1,..old[old_row].clone()};}
        for c in &mut arr.clips {if let Some(&row)=map.get(c.track as usize){c.track=row;}}
        for lane in project.instrument_lanes.iter_mut().filter(|v|v.1==arr.number){if let Some(&row)=map.get(lane.2 as usize){lane.2=row;}}
    }
    s.playlist.sel.clear();
}

/// Swaps track `n` with its neighbour (`d` = -1 left, +1 right), §6.1 Move left / right.
fn move_track(s:&mut State,n:u16,d:i32)->Option<String>{let group=if is_selected(s,n){selected(s)}else{vec![n]};let edge=if d<0{*group.iter().filter(|t|**t>0).min().unwrap_or(&n)}else{*group.iter().max().unwrap_or(&n)};let to=edge as i32+d;if to>=1&&to<=inserts(s)as i32{reorder_selected(s,n,to as u16);}None}

/// Deletes track `n`: later tracks move one left, a default track is added at the end (§6.1 Delete).
pub(crate) fn delete_track(s: &mut State, n: u16) -> Option<String> {
    if protected_routes(s, n) || group_shift_locked(s, n) { return Some(LOCK_MESSAGE.into()); }
    if n == 0 || n > inserts(s) {
        return Some("The master track can't be deleted".into());
    }
    let label = name(s, n);
    let len = s.project.mixer.len() as u16;
    // Drop the track's slots and routes into it, then close the gap.
    for t in s.project.mixer.iter_mut() {
        t.routes.retain(|&r| r != n);
        t.send_levels.retain(|&(d, _)| d != n);
    }
    for c in s.project.channels.iter_mut().filter(|c| c.mixer_track == n) {
        c.mixer_track = 0;
    }
    s.project.remap_link_mixers(|t| (t != n).then_some(t));
    for k in 0..64 {
        s.mixer.pending.push(FxReq::Delete { track: n, slot: k });
    }
    remap_slot_ui(s, |t, k| (t != n).then_some((t, k)));
    remap_track_ui(s, |t| (t != n).then_some(t));
    // The hidden last track stays last; the default track comes before it (spec: flp/events/mixer.md "The last track").
    let hidden = len - 1;
    let m = move |t: u16| if t > n && t < hidden { t - 1 } else { t };
    let retained:Vec<_>=s.project.peak_links.iter().copied().filter(|l|l.source!=n && crate::peak_link::mixer_target(l.target)!=Some(n)).collect();
    crate::peak_link::restore_removed(s,&retained);s.project.peak_links=retained;
    for l in &mut s.project.peak_links{l.source=m(l.source);l.target=crate::peak_link::remap_target(l.target,&m);}
    let old = s.project.mixer.clone();
    for t in &old {
        if t.index > n && t.index < hidden {
            if let Some(dst) = s.project.mixer.iter_mut().find(|x| x.index == t.index - 1) {
                *dst = MixerTrack { index: t.index - 1, ..t.clone() };
            }
        }
    }
    if let Some(last) = s.project.mixer.iter_mut().find(|x| x.index == hidden - 1) {
        *last = MixerTrack::new(hidden - 1);
    }
    for t in s.project.mixer.iter_mut() {
        for r in t.routes.iter_mut() {
            *r = m(*r);
        }
        for (d, _) in t.send_levels.iter_mut() {
            *d = m(*d);
        }
    }
    for c in s.project.channels.iter_mut() {
        c.mixer_track = m(c.mixer_track);
    }
    s.project.remap_link_mixers(|t| Some(m(t)));
    follow_places(s, &|t| (t != n).then(|| m(t)), &|t, k| (t != n).then(|| (m(t), k)));
    for a in &mut s.project.arrangements {
        for t in &mut a.tracks {t.attached_mixer=t.attached_mixer.filter(|v|*v!=n).map(m);}
        a.attached_hidden.retain_mut(|v| if *v==n { false } else { *v=m(*v); true });
    }
    let mut map = Vec::new();
    for t in n + 1..hidden {
        for k in 0..64u8 {
            map.push(((t, k), (t - 1, k)));
        }
    }
    s.mixer.pending.push(FxReq::Remap(map));
    remap_slot_ui(s, |t, k| Some((m(t), k)));
    remap_track_ui(s, |t| Some(m(t)));
    s.mixer.sel.clear();
    s.selected_mixer = n.min(inserts(s)).max(1);
    changed(s);
    Some(format!("Deleted {label}"))
}
// ML Studio's insert deletion, used by Trim; AQUILA keeps `delete_track` for Delete and the control API.
include!("mixer_delete.rs");

fn reset_blocked(s: &State, tracks: &[u16]) -> bool {
    locked(s, 0) || tracks.iter().any(|&t| protected_routes(s, t) || group_structure_locked(s, t))
}

fn ask_reset_tracks(app: &mut App, tracks: Vec<u16>) -> Option<String> {
    use crate::dialog::{Answer, Kind, Msg, Then, spans};
    let entry = &crate::messages::RESET_MIXER_TRACKS;
    if !crate::messages::on(entry) {
        return reset_tracks(app, &tracks);
    }
    let target = if tracks.len() == 1 {
        name(&app.state, tracks[0])
    } else {
        format!("{} selected Mixer tracks", tracks.len())
    };
    let mut msg = Msg::new(
        Kind::Warning,
        "Reset Mixer tracks",
        spans(&["Reset ", &target, " to default?\nThis removes all effects from the affected tracks."]),
        &[Answer::Ok, Answer::Cancel],
        Then::ResetMixerTracks(tracks),
    );
    msg.focus = 1;
    msg.remember = Some((entry, false));
    app.show_msg(msg);
    None
}

pub(crate) fn reset_tracks(app: &mut App, tracks: &[u16]) -> Option<String> {
    use crate::history::{self, Snap};
    if reset_blocked(&app.state, tracks) {
        return Some(LOCK_MESSAGE.into());
    }
    if app.audio_rec.is_some() || app.state.rec.recording() || !app.state.mixer.recording.live.is_empty() {
        return Some("Stop recording before resetting Mixer tracks".into());
    }
    app.mixer_tick();
    app.params_tick();
    app.store_builtin_states();
    let mut saved = app.state.project.clone();
    if let Err(error) = crate::project_plugins::store_mixer_slots(&mut saved, &app.plugins, tracks) {
        return Some(error);
    }
    let s = &mut app.state;
    let mut snaps = vec![Snap::PeakLinks(s.project.peak_links.clone())];
    for &t in tracks {
        let mut old = channel_copy(s, t)?;
        old.track = saved.mixer.iter().find(|m| m.index == t)?.clone();
        snaps.push(Snap::MixerChannel(Box::new(old)));
    }
    history::record(s, "Reset Mixer tracks to default", Snap::Several(snaps));
    for &t in tracks {
        // Use the same cleanup as deleting a slot, including pending plugin instances and controller links.
        for slot in 0..64 {
            clear_slot(s, t, slot);
        }
        if let Some(track) = track_mut(s, t) {
            *track = MixerTrack { origin: track.origin, ..MixerTrack::new(t) };
        }
    }
    changed(s);
    app.mixer_tick();
    app.invalidate();
    Some(if tracks.len() == 1 { "Reset 1 Mixer track".into() } else { format!("Reset {} Mixer tracks", tracks.len()) })
}

// ---------------------------------------------------------------------------------------------------------
// Menus

const COLORS: [(&str, u32); 8] = [
    ("Red", 0xc8504a),
    ("Orange", 0xd0803c),
    ("Yellow", 0xc8b44a),
    ("Green", 0x5a9c4a),
    ("Teal", 0x3c8c88),
    ("Blue", 0x4a78b4),
    ("Purple", 0x8a5aa0),
    ("Grey", 0x7a8288),
];

/// Change color... ▸: Default, then the palette.
pub(crate) fn color_items(cmd: impl Fn(Option<Rgb>) -> Cmd) -> Vec<PItem> {
    let mut items = vec![PItem::new("Default", cmd(None))];
    items.extend(COLORS.iter().map(|&(l, c)| PItem::new(l, cmd(Some(Rgb::new((c >> 16) as u8, (c >> 8) as u8, c as u8))))));
    items
}

/// Track menu (right click on a strip), §6.1.
pub fn track_menu(s: &State, n: u16, x: f32, y: f32) -> Popup {
    crate::menu_layout::Menu::MixerTrack.popup(default_track_menu(s, n, x, y))
}

fn channel_lock_item(s: &State, n: u16) -> PItem {
    let label = match (individually_locked(s, n), group_locked(s, n)) {
        (true, true) => "Remove individual channel lock",
        (false, true) => "Set individual channel lock",
        (true, false) => "Unlock channel",
        (false, false) => "Lock channel",
    };
    PItem::new(label, Cmd::Mixer(MCmd::ToggleLock(n)))
}

fn group_lock_item(s: &State, n: u16) -> Option<PItem> {
    let leader = group_leader(s, n)?;
    (leader.group_locked || crate::workspace_visibility::shown(GROUP_LOCK_VISIBILITY)).then(|| PItem::new(
        if leader.group_locked { "Unlock Group" } else { "Lock Group" },
        Cmd::Mixer(MCmd::ToggleGroupLock(leader.index)),
    ))
}

pub(crate) fn default_track_menu(s: &State, n: u16, x: f32, y: f32) -> Popup {
    let mut items = vec![PItem::head(format!("Mixer track ({})", name(s, n)))];
    let lock_visible = crate::workspace_visibility::shown("visible_mixer-channel-lock");
    if individually_locked(s, n) || lock_visible {
        items.push(channel_lock_item(s, n));
    }
    // A hidden padlock must still leave a way to unlock a saved group.
    if !lock_visible && group_locked(s, n) {
        items.extend(group_lock_item(s, n));
    }
    items.extend(track_items(s, n));
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

fn track_items(s: &State, n: u16) -> Vec<PItem> {
    let mx = |c: MCmd| Cmd::Mixer(c);
    let mut colors = color_items(|c| mx(MCmd::Color(n, c)));
    colors.push(PItem::new("Custom color...", mx(MCmd::CustomColor(n))));
    let t = track(s, n);
    let dock = t.map_or(os_model::DOCK_MIDDLE, |m| m.dock);
    let _dock_items: Vec<PItem> = [(os_model::DOCK_LEFT, "Left"), (os_model::DOCK_MIDDLE, "Middle"), (os_model::DOCK_RIGHT, "Right")]
        .into_iter()
        .map(|(d, label)| PItem::new(label, mx(MCmd::Dock(n, d))).mark(Mark::Radio(dock == d)))
        .collect();
    // Greyed outside a group, as the original's Auto color group.
    let grouped = group(s, n).is_some();
    let in_group = |it: PItem| if grouped { it } else { it.off() };
    let mut items = Vec::new();
    if crate::workspace_visibility::shown(INSERT_MULTIPLE_VISIBILITY) {
        items.push(PItem::new("Insert Multiple Tracks", mx(MCmd::InsertMultiple(n))));
    }
    items.extend([
        PItem::new("Rename...", mx(MCmd::Rename(n))).key("F2"),
        PItem::new("Save effect chain…", mx(MCmd::SaveEffectChain(n))),
        PItem::sub("Change color...", colors),
        PItem::new("Rename, color and icon...", mx(MCmd::Rename(n))).key("F2"),
        PItem::new("Random color", mx(MCmd::RandomColor(n))),
        if is_selected(s, n) && selected(s).len() > 1 { PItem::new("Gradient color...", mx(MCmd::GradientColor)) } else { PItem::not_yet("Gradient color...") },
        PItem::sub("Change icon...", crate::playlist::icon_items(s, crate::playlist::TRACK_ICON_KEY + usize::from(n))),
        {
            let tg = targets(s, n);
            let it = PItem::new("Assign to new Audio track(s)", mx(MCmd::AssignAudio(n)));
            if crate::track_links::can_assign_audio(s, &tg) { it } else { it.off() }
        },
        {
            let tg = targets(s, n);
            let it = PItem::new("Unassign from Audio track(s)", mx(MCmd::UnassignAudio(n)));
            if crate::track_links::can_unassign_audio(s, &tg) { it } else { it.off() }
        },
        PItem::sep(),
        PItem::new(if targets(s,n).len()>1{"Solo selected tracks"}else{"Solo"},mx(MCmd::Solo(n))),
        PItem::new("Reset selected track(s) to default", mx(MCmd::Reset(n))),
        PItem::new("Reset selected track(s) routing", mx(MCmd::ResetRouting(n))),
        {
            let item=PItem::new("Delete selected insert(s)",mx(MCmd::Delete(n))).key("Delete");
            if targets(s,n).iter().any(|&t|t>0 && t<=inserts(s)){item}else{item.off()}
        },
        PItem::sep(),
        PItem::new("Alt solo selected track(s)", mx(MCmd::AltSolo(n))).key("Alt+S"),
        PItem::new("Unroute tracks routed to the selected track(s)", mx(MCmd::UnrouteTo(n))),
        PItem::sub(
            "Channel routing",
            vec![
                PItem::new("Route selected channels to this track", mx(MCmd::RouteChannels { dst: n, spread: false })).key("Ctrl+L"),
                PItem::new("Route selected channels starting from this track", mx(MCmd::RouteChannels { dst: n, spread: true })).key("Shift+Ctrl+L"),
            ],
        ),
        track_routing(s, n),
        PItem::sub(
            "Select",
            vec![
                PItem::new("Channels routed to this track", mx(MCmd::SelectChannels(n))).key("Alt+L"),
                PItem::new("Channels and playlist tracks routed to this track", mx(MCmd::SelectChannelsTracks(n))),
                PItem::sep(),
                PItem::new("Tracks this one is routed to", mx(MCmd::SelectDest(n))),
                PItem::new("Tracks routed to this one", mx(MCmd::SelectSources(n))).key("Ctrl+Alt+L"),
                PItem::sep(),
                in_group(PItem::new("Group", mx(MCmd::SelectGroup(n)))),
                PItem::new("All", mx(MCmd::SelectAll)).key("Ctrl+A"),
            ],
        ),
        PItem::sep(),
        insert_only(n, PItem::new("Separator", mx(MCmd::Separator(n))).mark(Mark::Check(has_separator(s, n)))),
        insert_only(n, PItem::new("Create group...", mx(MCmd::CreateGroup(n)))),
        in_group(PItem::new("Auto color group", mx(MCmd::AutoColorGroup(n)))),
        PItem::sub("Channel Strip mixer",crate::rack_mixer::menu(s,n)),
        PItem::sub("Channel layout",["Standard (FL-style)","Custom strip","Vox (Custom + DS)"].iter().enumerate().map(|(i,label)| {
            let item=PItem::new(*label,mx(MCmd::ChannelLayout(n,i as u8))).mark(Mark::Radio(track(s,n).is_some_and(|m|m.channel_layout==i as u8)));
            if n==0 {item.off()}else{item}
        }).collect()),
        PItem::sub("Dock to", vec![PItem::not_yet("Left"), PItem::not_yet("Middle"), PItem::not_yet("Right")]),
        PItem::sep(),
        PItem::new("Move left", mx(MCmd::MoveLeft(n))).key("Alt+Left"),
        PItem::new("Move right", mx(MCmd::MoveRight(n))).key("Alt+Right"),
        PItem::new("Delete", mx(MCmd::Delete(n))).key("Del"),
        PItem::new("Insert one", mx(MCmd::InsertOne(n))),
        // Hidden with ML Studio's Insert Multiple Tracks entry (its visibility switch).
        if crate::workspace_visibility::shown(INSERT_MULTIPLE_VISIBILITY) { PItem::new("Insert multiple...", mx(MCmd::InsertMultiple(n))) } else { PItem::not_yet("Insert multiple...") },
        PItem::sub("Insert from state", state_items(|p| mx(MCmd::InsertState(n, p)))),
        PItem::sep(),
        PItem::sub(
            "File",
            vec![
                PItem::sub("Open mixer track state", state_items(|p| mx(MCmd::OpenState(n, p)))),
                PItem::new("Save mixer track state", mx(MCmd::SaveState(n))),
                PItem::sep(),
                PItem::new("Render to wave file...", mx(MCmd::RenderWave(n))),
            ],
        ),
        PItem::new("Open audio editor", mx(MCmd::AudioEditor(n))).key("Ctrl+E"),
        PItem::new("Open audio editor and record", mx(MCmd::AudioEditorRecord(n))).key("Shift+E"),
        PItem::not_yet("Compensate for master latency").mark(Mark::Check(false)),
        PItem::new("Allow threaded processing", mx(MCmd::Threaded(n))).mark(Mark::Check(track(s, n).is_none_or(|m| m.threaded))),
    ]);
    items
}

/// The saved mixer track states, one entry each running `cmd` with its file; a greyed "(no saved states)" without any.
fn state_items(cmd: impl Fn(std::path::PathBuf) -> Cmd) -> Vec<PItem> {
    let v: Vec<PItem> = crate::mixer_state::list().into_iter().map(|(name, p)| PItem::new(name, cmd(p))).collect();
    if v.is_empty() { vec![PItem::not_yet("(no saved states)")] } else { v }
}

/// Puts the saved state in `path` on track `n` (`named`: with its name and colour); the track's old effects go.
fn open_state(s: &mut State, n: u16, path: &std::path::Path, named: bool) -> Option<String> {
    let Some(st) = crate::mixer_state::load(path) else { return Some(format!("Couldn't read the mixer track state {}", path.display())) };
    for k in 0..10u8 {
        if track(s, n).is_some_and(|m| m.slots[usize::from(k)].is_some()) {
            clear_slot(s, n, k);
        }
    }
    if let Some(m) = track_mut(s, n) {
        st.apply(m, named);
    }
    changed(s);
    let file = path.file_stem().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    Some(format!("{} takes the mixer track state \"{file}\"", name(s, n)))
}

/// Entries that do not apply to the master (its strip is fixed and starts no group).
fn insert_only(n: u16, it: PItem) -> PItem {
    if n == 0 { it.off() } else { it }
}

/// Track routing ▸ (Lemon Studio's design; greyed in the original's menu as captured, its entries not seen): the ▲ menu's
/// four entries (spec: ui/mixer.md §5) for the other selected tracks into track `n`. Greyed when no other track is
/// selected (the master never sends).
fn track_routing(s: &State, n: u16) -> PItem {
    let mx = |only, side| Cmd::Mixer(MCmd::Route { dst: n, only, side });
    let items = vec![
        PItem::new("Route selected tracks to this track", mx(false, false)),
        PItem::new("Route selected tracks to this track only", mx(true, false)),
        PItem::sep(),
        PItem::new("Sidechain selected tracks to this track", mx(false, true)),
        PItem::new("Sidechain selected tracks to this track only", mx(true, true)),
    ];
    let it = PItem::sub("Track routing", items);
    if is_selected(s, n) && selected(s).iter().any(|&t| t != n && t != 0) { it } else { it.off() }
}

/// Trim unused tracks ▸ (spec: ui/mixer-track-commands.md §6): each choice with the number of tracks it deletes.
fn trim_items(s: &State) -> Vec<PItem> {
    [(false, "Unlinked tracks only"), (true, "Unlinked and non-empty tracks")]
        .into_iter()
        .map(|(non_empty, label)| {
            let k = trim_list(s, non_empty).len();
            let it = PItem::new(format!("{label} ({k})"), Cmd::Mixer(MCmd::Trim { non_empty }));
            if k == 0 { it.off() } else { it }
        })
        .collect()
}

/// Mixer options (title-bar ▸), §6.2: its own items, then the track menu's.
pub fn options_menu(s: &State, x: f32, y: f32) -> Popup {
    crate::menu_layout::Menu::Mixer.popup(default_options_menu(s, x, y))
}

fn attached_inspector_items(s: &State) -> Vec<PItem> {
    use crate::{attached_mixer, workspace_visibility};
    let order = s.playlist.inspector_layouts.get(attached_mixer::prefers_full_strip()).order();
    let visibility = attached_mixer::INSPECTOR_VISIBILITY.iter().map(|&(label,key)| {
        PItem::new(label, Cmd::Mixer(MCmd::AttachedInspectorShow(key))).mark(Mark::Check(workspace_visibility::shown(key)))
    }).collect();
    let reorder = order.iter().enumerate().map(|(i, &section)| {
        let mut moves = Vec::new();
        if i > 0 {
            moves.push(PItem::new("Move up", Cmd::Mixer(MCmd::AttachedInspectorMove(section,-1))));
        }
        if i+1 < order.len() {
            moves.push(PItem::new("Move down", Cmd::Mixer(MCmd::AttachedInspectorMove(section,1))));
        }
        PItem::sub(section.label(), moves)
    }).collect();
    vec![
        PItem::sub("Inspector style", [("Traditional", false), ("Full channel strip", true)]
            .into_iter().map(|(label, full)| PItem::new(label, Cmd::Mixer(MCmd::AttachedInspectorStyle(full)))
                .mark(Mark::Radio(attached_mixer::prefers_full_strip() == full))).collect()),
        PItem::sub("Show in inspector", visibility),
        PItem::sub("Section order", reorder),
        PItem::new("Reset inspector layout", Cmd::Mixer(MCmd::AttachedInspectorReset)),
    ]
}

pub(crate) fn default_options_menu(s: &State, x: f32, y: f32) -> Popup {
    let mut items = vec![
        PItem::head("Options"),
        PItem::new("Inspector on left", Cmd::Mixer(MCmd::InspectorLeft)).mark(Mark::Check(inspector_left())),
        PItem::sub("Attached inspector layout", attached_inspector_items(s)),
        PItem::sub("Disk recording", vec![PItem::new("Auto-create audio clips", Cmd::Mixer(MCmd::AutoClips)).mark(Mark::Check(crate::prefs::check(&crate::prefs::AUTO_AUDIO_CLIPS)))]),
        PItem::sub("Plugin delay compensation", vec![PItem::new("Automatic", Cmd::Mixer(MCmd::PdcAuto)).mark(Mark::Check(!s.project.pdc_off))]),
        // The current track's own controls (Lemon Studio's design, ui/mixer.md §6.1; spec: ui/remote-control.md §6).
        PItem::new("Link all parameters...", Cmd::Remote(crate::remote::RCmd::LinkTrack(s.selected_mixer))),
        PItem::sub(
            "View",
            vec![
                PItem::new("Waveforms", Cmd::Mixer(MCmd::ViewWaveforms)).key("Alt+W").mark(Mark::Check(s.mixer.waveforms)),
                PItem::new("Extra properties", Cmd::Mixer(MCmd::ViewExtra)).mark(Mark::Check(s.mixer.extra)),
            ],
        ),
        PItem::new(if crate::attached_mixer::active(s){"Detach from Playlist"}else{"Attach to Playlist"},Cmd::Mixer(MCmd::AttachPlaylist)),
        PItem::new("Detached",Cmd::Mixer(MCmd::Detach)).mark(Mark::Check(s.native_detached.contains(&Win::Mixer))),
        PItem::sep(),
        PItem::sub("Trim unused tracks", trim_items(s)),
        PItem::new(AUTO_BYPASS_ALL_LABEL, Cmd::Mixer(MCmd::AutoBypassAll)),
        PItem::new("Remove all (audio editor) instances", Cmd::Mixer(MCmd::RemoveTeslas)),
        // The cable physics debug panel, hidden from users; uncomment to tune the cables again.
        // PItem::new("Cable physics (debug)...", Cmd::Mixer(MCmd::CablePhysics)).mark(Mark::Check(s.cables.borrow().debug)),
        PItem::head(format!("Mixer track ({})", name(s, s.selected_mixer))),
    ];
    if crate::workspace_visibility::shown(crate::mix_assistant::VISIBILITY) {
        items.insert(8, PItem::new("Mix Assistant…", Cmd::Mixer(MCmd::MixAssistant)));
    }
    items.push(PItem::new("Mix Lens…", Cmd::Mixer(MCmd::MixLens)));
    items.extend(track_items(s, s.selected_mixer));
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// The compact and full views also available on the mixer toolbar.
pub fn layout_menu(s: &State, x: f32, y: f32) -> Popup {
    if view(s) == WIDE {
        let items = FULL_SIZES.iter().enumerate().map(|(i, (label, _, _))|
            PItem::new(*label, Cmd::Mixer(MCmd::FullSize(i as u8)))
                .mark(Mark::Radio(usize::from(s.mixer.full_size) == i))).collect();
        return Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() };
    }
    if s.vintage_2005 {
        return Popup { x, y, items: vec![
            PItem::new("Vintage compact mixer", Cmd::Mixer(MCmd::Layout(TRADITIONAL))).mark(Mark::Radio(view(s) == TRADITIONAL)),
            PItem::new("Full Original mixer — vintage", Cmd::Mixer(MCmd::Layout(WIDE))).mark(Mark::Radio(view(s) == WIDE)),
        ], sub: None, scroll: [0; 2], cascade: Vec::new() };
    }
    let mut items = vec![PItem::new("Channel Strip mixer",Cmd::Mixer(MCmd::Layout(crate::rack_mixer::VIEW)))];
    if traditional(s) {
        for (i,label) in TRADITIONAL_LAYOUTS.iter().enumerate() {
            items.push(PItem::new(*label,Cmd::Mixer(MCmd::Layout(TRADITIONAL+i as u8))).mark(Mark::Radio(s.mixer.layout==TRADITIONAL+i as u8)));
        }
    } else {
        for (mode,label) in [(WIDE,"Full"),(TRADITIONAL+s.mixer.traditional_layout,"Traditional FL-style")] {
            items.push(PItem::new(label,Cmd::Mixer(MCmd::Layout(mode))).mark(Mark::Radio(s.mixer.layout==mode)));
        }
    }
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Empty slot: the effect list (§7.1), the plugin menu for this slot (spec: ui/plugin-menu.md).
pub fn effect_menu(s: &State, slot: u8, x: f32, y: f32) -> Popup {
    let mut items = vec![PItem::not_yet("Plugin database").key(crate::shortcuts::menu_key("Plugin database", "Shift+F8")), PItem::sep()];
    if crate::visualizer::visible() {
        items.push(PItem::new(crate::visualizer::LABEL, Cmd::Mixer(MCmd::OpenVisualizer(slot))));
    }
    items.extend(crate::plugin_menu::items(s, crate::plugin_menu::Target::Fx(Some(slot)), false));
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Empty slot: the effect list (§7.1), the plugin palette for this slot at the click (spec: ui/plugin-menu.md §1, §6;
/// its footer has the Plugin library).
fn effect_palette(app: &mut App, slot: u8, at: (f32, f32)) {
    app.open_plugin_palette(crate::plugin_menu::Target::Fx(Some(slot)), at, None);
}

/// Filled slot ▸ (§7.2).
pub fn slot_menu(app: &App, slot: u8, x: f32, y: f32) -> Popup {
    crate::menu_layout::Menu::MixerSlot.popup(default_slot_menu(&app.state, Some(app), slot, x, y))
}

/// The filled slot menu; without the app (the menu layout editor) the entries that need its plugins stay off.
pub(crate) fn default_slot_menu(s: &State, app: Option<&App>, slot: u8, x: f32, y: f32) -> Popup {
    let mx = |c: MCmd| Cmd::Mixer(c);
    let replace = crate::plugin_menu::items(s, crate::plugin_menu::Target::Fx(Some(slot)), true);
    // CPU: the plugin's switches, as in its window menu (spec: ui/plugin-window.md "CPU", audio/auto-bypass.md).
    let key = crate::plugins::fx_key(s.selected_mixer, slot);
    let cpu = crate::playlist::plugin_cpu(s, key).unwrap_or_default();
    let items = vec![
        PItem::sub("Replace", replace),
        PItem::new("Delete...", mx(MCmd::SlotDelete(slot))),
        PItem::sep(),
        // Lemon Studio's Patcher, slice 1 (`crate::container`).
        PItem { enabled: app.is_some_and(|a| crate::container::can_wrap(a, slot, false)), ..PItem::new(crate::container::WRAP, mx(MCmd::Wrap(slot, false))) },
        PItem { enabled: app.is_some_and(|a| crate::container::can_wrap(a, slot, true)), ..PItem::new(crate::container::WRAP_ALL, mx(MCmd::Wrap(slot, true))) },
        PItem::head("Presets"),
        PItem::sub("Presets", vec![PItem::not_yet("(none)")]),
        PItem::not_yet("Browse presets"),
        PItem::not_yet("Save preset as..."),
        PItem::new("Add to favourites", Cmd::Browser(crate::browser::BCmd::Star(crate::plugins::fx_key(s.selected_mixer, slot)))),
        PItem::not_yet("Display preset name in preset selector").mark(Mark::Check(true)),
        PItem::head("A/B compare"),
        PItem::not_yet("Copy to B"),
        PItem::not_yet("Swap A / B"),
        PItem::head("Parameters"),
        // As the plugin window menu's: the link box over the plugin's parameters.
        PItem::new("Link all parameters...", Cmd::Remote(crate::remote::RCmd::LinkAll(crate::plugins::fx_key(s.selected_mixer, slot)))),
        PItem::new("Show all parameters", Cmd::Param(crate::params::PCmd::Browse(crate::plugins::fx_key(s.selected_mixer, slot)))),
        PItem::sub("Sidechain input", sidechain_items(s, s.selected_mixer, slot)),
        PItem::head("CPU"),
        PItem::new("Allow threaded processing", Cmd::PluginCpu(key, false)).mark(Mark::Check(cpu.threaded)),
        PItem::new("Auto-bypass when silent", Cmd::PluginCpu(key, true)).mark(Mark::Check(cpu.smart_disable)),
        PItem::sep(),
        PItem::new("Move up", mx(MCmd::SlotMove(slot, -1))),
        PItem::new("Move down", mx(MCmd::SlotMove(slot, 1))),
        PItem::sep(),
        PItem::new("View editor", mx(MCmd::SlotView(slot))).mark(Mark::Check(false)),
        PItem::new("Rename, color and icon...", mx(MCmd::SlotRename(slot))).key("F2"),
        // Lemon Studio's design (session only, as the slot's name): the track menu's colours, for the slot.
        PItem::sub("Change color...", color_items(|c| mx(MCmd::SlotColor(slot, c)))),
        PItem::new("Random color", mx(MCmd::SlotRandomColor(slot))),
        // Lemon Studio's design (session only): drawn before the slot's name and on its plugin window.
        PItem::sub("Change icon...", crate::playlist::icon_items(s, crate::plugins::fx_key(s.selected_mixer, slot))),
        PItem::sep(),
        app.map_or_else(|| PItem::not_yet("Scaling"), |a| scaling_menu(a, slot)),
        PItem::new("Help", mx(MCmd::SlotHelp(slot))),
    ];
    let mut items = items;
    if crate::visualizer_video::available() && track_slot_is_visualizer(s, s.selected_mixer, slot) {
        items.insert(0, PItem::new("Export visualizer video...", mx(MCmd::VisualizerVideoOptions(slot))));
    }
    // A container's members, listed (slice 1 gives them no windows of their own).
    if let Some(list) = crate::container::list_items(s, slot) {
        items.insert(3, PItem::sub("Container", list));
    }
    let mut menu = Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() };
    if let Some(app) = app {
        crate::presets::fill_window_menu(app, crate::plugins::fx_key(s.selected_mixer, slot), &mut menu);
    }
    menu
}

/// The tracks routed into track `n`, in track order: its inputs, numbered from 1 (spec: audio/sidechain.md "Settings").
pub fn inputs(s: &State, n: u16) -> Vec<u16> {
    mixer_inputs(&s.project, n)
}

fn mixer_inputs(p: &os_model::Project, n: u16) -> Vec<u16> {
    let mut ins: Vec<u16> = p.mixer.iter().filter(|m| m.index != 0 && m.index != n && m.routes.contains(&n)).map(|m| m.index).collect();
    ins.sort_unstable();
    ins
}

fn slot_sidechain(s: &State, t: u16, slot: u8) -> usize {
    crate::project_plugins::slot_ports(&s.project, usize::from(t), usize::from(slot)).1
}

pub(crate) const SIDECHAIN_SOURCE_VISIBILITY: &str = "visible_effect-sidechain-source";

/// Sidechain input ▸: "None" and the current track's inputs by name, the slot's choice marked.
pub fn sidechain_items(s: &State, t:u16, slot: u8) -> Vec<PItem> {
    let now = slot_sidechain(s, t, slot);
    let mut items = vec![PItem::new("None", Cmd::Mixer(MCmd::SlotSidechain(t, slot, 0))).mark(Mark::Radio(now == 0))];
    for (i, n) in inputs(s, t).into_iter().enumerate() {
        items.push(PItem::new(format!("{}. {}", i + 1, name(s, n)), Cmd::Mixer(MCmd::SlotSidechain(t, slot, i + 1))).mark(Mark::Radio(now == i + 1)));
    }
    items
}

// ---------------------------------------------------------------------------------------------------------
// Commands

pub fn run(app: &mut App, c: MCmd) -> Option<String> {
    let s = &app.state;
    let blocked = match c {
        MCmd::Color(t, _) | MCmd::CustomColor(t) | MCmd::RandomColor(t) => targets(s, t).into_iter().any(|t| locked(s, t)),
        MCmd::Rename(t) | MCmd::MoveLeft(t) | MCmd::MoveRight(t) | MCmd::ChannelLayout(t, _)
        | MCmd::SlotSidechain(t, ..) | MCmd::RecordInput(t, _) | MCmd::HardwareOutput(t, _) => locked(s, t),
        MCmd::Separator(t) => locked(s, t) || group_structure_locked(s, t),
        MCmd::InsertOne(t) => group_shift_locked(s, t.max(1)),
        MCmd::Reset(t) => reset_blocked(s, &targets(s, t)),
        MCmd::ResetRouting(t) | MCmd::UnrouteTo(t) =>
            targets(s, t).into_iter().any(|t| protected_routes(s, t))
                || matches!(c, MCmd::ResetRouting(_)) && locked(s, 0),
        MCmd::Solo(t) | MCmd::AltSolo(t) | MCmd::TuneSetting(t, ..) | MCmd::DriveType(t, _)
        | MCmd::CompProfile(t, _) | MCmd::ArmDisk(t) | MCmd::AudioEditor(t)
        | MCmd::AudioEditorRecord(t) => locked(s, t),
        MCmd::OpenVisualizer(_) | MCmd::AddEffect(..) | MCmd::SlotDelete(_) | MCmd::SlotMove(..) | MCmd::SlotRename(_)
        | MCmd::SlotView(_) => locked(s, s.selected_mixer),
        _ => false,
    };
    if blocked { return Some(LOCK_MESSAGE.into()); }
    if let MCmd::ToggleLock(t) = c { return toggle_lock(app, t); }
    if let MCmd::ToggleGroupLock(t) = c { return toggle_group_lock(app, t); }
    if let MCmd::Rack(c)=c{return crate::rack_mixer::run(app,c);}
    if app.audio_rec.is_some()&&matches!(c,MCmd::MoveLeft(_)|MCmd::MoveRight(_)|MCmd::Delete(_)|MCmd::InsertOne(_)|MCmd::Trim{..}){return Some("Stop the take before moving or removing mixer tracks".into());}
    match c {
        MCmd::MixAssistant => { crate::mix_assistant::open(app); return None; }
        MCmd::MixLens => { crate::mix_lens::open(app); return None; }
        MCmd::InsertMultiple(after) => return ask_insert_tracks(app, after),
        MCmd::Reset(n) => return ask_reset_tracks(app, targets(s, n)),
        MCmd::QuickSidechain(dst)=>return crate::quick_sidechain::run(app,dst),
        MCmd::SaveEffectChain(track) => return crate::plugin_picker::chains::capture(app, track),
        MCmd::AttachPlaylist=>{crate::attached_mixer::toggle(app);return None;},
        MCmd::Detach=>{app.act(Action::DetachWin(Win::Mixer));return None;},
        MCmd::VisualizerVideoOptions(slot) => {
            crate::visualizer_video::options(app, slot);
            return None;
        }
        MCmd::VisualVideo { slot, vertical, selection } => {
            crate::visualizer_video::choose_file(app, slot, vertical, selection);
            return None;
        }
        MCmd::OpenVisualizer(slot) => {
            crate::visualizer::open(app, app.state.selected_mixer, slot);
            return None;
        }
        MCmd::RecordingPoint(t,p)=>return crate::recording_pickup::change(app,t,Some(p),None),
        MCmd::InputMonitoring(t,m)=>return crate::recording_pickup::change(app,t,None,Some(m)),
        MCmd::RecordInput(t,i)=>return app.set_mixer_input(t,i),
        MCmd::PlaylistInput(row,i)=>return crate::playlist_tracks::set_input(app,row,i),
        MCmd::PlaylistInstrument(row,id)=>return crate::playlist_tracks::choose_instrument(app,row,id),
        MCmd::ArmDisk(t)=>return app.arm_mixer_disk(t),
        _=>{}
    }
    // AQUILA: Delete keeps its own track deletion (undo restores colours and icons; automation follows); Trim uses ML Studio's.
    if let MCmd::Trim{non_empty}=c {return delete_inserts(app,trim_list(&app.state,non_empty));}
    if let MCmd::SlotScale(slot, pct) = c {
        let key = crate::plugins::fx_key(app.state.selected_mixer, slot);
        app.editors.set_editor_scale(&mut app.state.session.plugins, key, pct.map(|p| f32::from(p) / 100.0));
        return None;
    }
    // A track's state takes its effects' settings from their instances.
    if let MCmd::SaveState(n) = c {
        let mut proj = app.state.project.clone();
        crate::project_plugins::store_hosted(&mut proj, &app.plugins);
        let m = proj.mixer.iter().find(|m| m.index == n)?;
        return Some(match crate::mixer_state::save(&crate::mixer_state::TrackState::of(m), &name(&app.state, n)) {
            Ok(p) => format!("Saved the mixer track state \"{}\"", p.file_stem().unwrap_or_default().to_string_lossy()),
            Err(e) => format!("Couldn't save the mixer track state: {e}"),
        });
    }
    if let MCmd::SlotHelp(slot) = c {
        let topic = track(&app.state, app.state.selected_mixer)
            .and_then(|track| track.slots.get(usize::from(slot))?.as_ref())
            .and_then(|effect| crate::help_links::plugin_topic(&crate::project_plugins::slot_title(effect)));
        if let Some(topic) = topic {
            crate::help::open_topic(app, topic);
            return None;
        }
        let name = slot_name(&app.state, app.state.selected_mixer, slot).unwrap_or_default();
        return Some(match slot_help(app, slot) {
            Some(url) => {
                crate::help_links::open(&url);
                format!("Opening {url}")
            }
            None => format!("{name} has no help page"),
        });
    }
    // Wrap in container and Wrap all in container: one step, with the remote control links they move (`App::wrap_slot`).
    if let MCmd::Wrap(slot, all) = c {
        crate::container::store_members(&mut app.state.session.project, &app.state.session.plugins);
        return app.wrap_slot(slot, all);
    }
    // The commands that change the project are one undo step each (spec: roadmap/control-plane.md).
    let step = match &c {
        // A plain colour records its own step (`set_track_color`).
        MCmd::RandomColor(_) | MCmd::GradientColor | MCmd::AutoColorGroup(_) => Some("Mixer track color"),
        MCmd::Separator(_) => Some("Mixer track separator"),
        MCmd::Dock(..) => Some("Mixer track docking"),
        MCmd::Threaded(_) => Some("Mixer track threading"),
        MCmd::AutoBypassAll => Some("Auto-bypass for all plugins"),
        MCmd::PdcAuto => Some("Plugin delay compensation"),
        MCmd::Reset(_) => Some("Mixer track reset"),
        MCmd::ResetRouting(_) | MCmd::UnrouteTo(_) | MCmd::Route { .. } | MCmd::RouteChannels { .. } => Some(ROUTING),
        MCmd::Trim { .. } | MCmd::Delete(_) => Some("Delete mixer track"),
        // The original's History names (spec: ui/one-click-recording.md §1).
        MCmd::AssignAudio(_) => Some(crate::track_links::ASSIGN_AUDIO),
        MCmd::UnassignAudio(_) => Some(crate::track_links::UNASSIGN_AUDIO),
        // Move left / right: the move records its own step (`reorder_selected`).
        MCmd::InsertOne(_) => Some(INSERT),
        MCmd::AddEffect(..) | MCmd::AddContainer(_) => Some("Add effect"),
        MCmd::SlotDelete(_) => Some("Remove effect"),
        MCmd::SlotMove(..) => Some("Move effect"),
        MCmd::SlotColor(..) | MCmd::SlotRandomColor(..) => Some("Effect slot color"),
        MCmd::Member(_, _, crate::container::Op::Up | crate::container::Op::Down) => Some(crate::container::MOVE),
        MCmd::Member(_, _, crate::container::Op::Remove) => Some(crate::container::REMOVE),
        MCmd::MemberAdd(..) => Some(crate::container::ADD),
        MCmd::MemberAddInst(..) => Some(crate::container::ADD_INSTRUMENT),
        MCmd::MemberReplace(..) | MCmd::MemberReplaceInst(..) => Some(crate::container::REPLACE),
        MCmd::RemoveTeslasNow => Some("Remove audio editors"),
        MCmd::OpenState(..) => Some("Open mixer track state"),
        MCmd::InsertState(..) => Some(INSERT),
        _ => None,
    };
    if let Some(name) = step {
        // The containers' members as their windows left them: what the step keeps and an undo brings back.
        if matches!(c, MCmd::Member(..) | MCmd::MemberAdd(..) | MCmd::MemberAddInst(..) | MCmd::MemberReplace(..) | MCmd::MemberReplaceInst(..)) {
            crate::container::store_members(&mut app.state.session.project, &app.state.session.plugins);
        }
        // Deleting tracks moves the interface's own slot names, colours and track icons: the step keeps them as they
        // were, so its undo puts them back (`follow::RackView`).
        let moves_tracks = matches!(c, MCmd::Trim { .. } | MCmd::Delete(_));
        let (before, newest) = (crate::follow::RackView::now(&app.state), app.state.session.history.newest_id());
        let r = crate::control::edit_app(app, name, Region::Project, |app| run_now(app, c));
        if let Some(id) = app.state.session.history.newest_id().filter(|&id| moves_tracks && Some(id) != newest) {
            app.state.rack_views.insert(id, before);
        }
        return r;
    }
    // A slot's sidechain input is the track's own (its slot's saved state).
    if let MCmd::SlotSidechain(..) = c {
        let t = app.state.selected_mixer;
        return crate::control::edit_app(app, "Sidechain input", Region::Track(t), |app| run_now(app, c));
    }
    run_now(app, c)
}

fn run_now(app: &mut App, c: MCmd) -> Option<String> {
    let at = app.mouse;
    let s = &mut app.state;
    // Colour changes are one undo step through edit_app in run.
    let msg = match c {
        MCmd::HardwareOutput(track, output) => {
            if let Some(output) = &output
                && !crate::device::current_output().is_some_and(|(device, extra)| {
                    output.device == device && valid_hardware_pair(output.first, extra)
                })
            {
                return Some("That output pair is unavailable on the current device".into());
            }
            set_hardware_output(s, track, output);
            None
        }
        MCmd::AttachedSelect(n)=>{select(s,n,false);None},
        MCmd::RecordingPoint(..)|MCmd::InputMonitoring(..)|MCmd::RecordInput(..)|MCmd::PlaylistInput(..)|MCmd::PlaylistInstrument(..)|MCmd::ArmDisk(_)|MCmd::ToggleLock(_)|MCmd::ToggleGroupLock(_)=>None,
        MCmd::TuneSetting(n,k,v)=>{
            if !(1..=3).contains(&k) {return None;}
            let old=track(s,n)?.tune;
            crate::history::record(s,"Vocal tuning",crate::history::Snap::Tune(n,old));
            let m=track_mut(s,n)?;m.tune[k as usize]=v.min(match k{1=>11,2=>12,_=>1});m.tune_learn=0;
            changed(s);None
        },
        MCmd::DriveType(n,p) => {
            let old=track(s,n)?.strip[6];
            crate::history::record(s,"Drive type",crate::history::Snap::DriveType(n,old));
            track_mut(s,n)?.strip[6]=u16::from(p.min(3));
            changed(s);
            None
        }
        MCmd::AttachPlaylist | MCmd::MixAssistant | MCmd::MixLens | MCmd::Rack(_) | MCmd::Detach | MCmd::QuickSidechain(_) | MCmd::SaveEffectChain(_) => None,
        MCmd::ChannelLayout(n,p) => {
            if n==0 {return None;}
            let old=track(s,n)?.channel_layout;
            crate::history::record(s,"Channel layout",crate::history::Snap::ChannelLayout(n,old));
            track_mut(s,n)?.channel_layout=p.min(2);changed(s);None
        }
        MCmd::CompProfile(n,p) => {
            let old=track(s,n)?.strip[5];
            crate::history::record(s,"Compressor profile",crate::history::Snap::StripProfile(n,old));
            track_mut(s,n)?.strip[5]=u16::from(p.min(5));
            changed(s);
            None
        }
        MCmd::Rename(n) => {
            start_rename(s, n, at);
            None
        }
        MCmd::Color(n, col) => {
            set_track_color(s, n, col);
            None
        }
        MCmd::CustomColor(n) => {
            crate::patterns::open_name_box(s, crate::patterns::BoxTarget::MixerTrack(n), crate::patterns::box_at_mouse(at));
            if let Some(popup) = &mut s.pat_ui.name_box { popup.palette = true; }
            None
        }
        MCmd::RandomColor(n) => {
            for t in targets(s, n) {
                let c = crate::patterns::random_color(u64::from(t).wrapping_mul(0x9e37_79b9) ^ u64::from(rand_seed()));
                if let Some(m) = track_mut(s, t) {
                    m.color = Some(c);
                }
            }
            None
        }
        MCmd::GradientColor => {
            let mut t = selected(s);
            t.sort_unstable();
            if let (Some(&a), Some(&b)) = (t.first(), t.last()) {
                let (a, b) = (track(s, a).and_then(|m| m.color), track(s, b).and_then(|m| m.color));
                for (c, &n) in crate::rack::gradient_colors(a, b, t.len()).into_iter().zip(&t) {
                    if let Some(m) = track_mut(s, n) {
                        m.color = Some(c);
                    }
                }
            }
            None
        }
        MCmd::AudioEditor(n) => {
            app.audio_editor(n, false);
            return None;
        }
        MCmd::AudioEditorRecord(n) => {
            app.audio_logger(n);
            return None;
        }
        MCmd::RemoveTeslas => return app.ask_remove_teslas(),
        MCmd::Input(t, v) => {
            // An input chosen where there was none arms the track and asks whether to record it alone (§1.4).
            let fresh = track(s, t).is_some_and(|m| m.audio_in < 0 && v >= 0);
            let ask = fresh && track(s, t).is_some_and(|m| m.rec_source != os_model::REC_EXTERNAL);
            if set_io(s, t, |m| m.audio_in = v) {
                if fresh {
                    if let Some(m) = app.arm_tracks(&[t], true) {
                        app.state.message = Some(m);
                    }
                }
                if ask {
                    app.ask_external(t);
                }
            }
            return None;
        }
        MCmd::Output(t, v) => {
            set_io(s, t, |m| m.audio_out = v);
            None
        }
        MCmd::RecSource(t, v) => {
            set_io(s, t, |m| m.rec_source = v);
            None
        }
        MCmd::Monitor(t, v) => {
            set_io(s, t, |m| m.monitor = v);
            None
        }
        MCmd::RemoveTeslasNow => {
            let gone = teslas(s);
            for &(t, k) in &gone {
                if !locked(s, t) { clear_slot(s, t, k); }
            }
            changed(s);
            Some(match gone.len() {
                1 => "Removed 1 audio editor".into(),
                n => format!("Removed {n} audio editors"),
            })
        }
        MCmd::Reset(_) | MCmd::InsertMultiple(_) => None,
        MCmd::ResetRouting(n) => {
            for t in targets(s, n).into_iter().filter(|&t| t != 0) {
                if let Some(m) = track_mut(s, t) {
                    m.routes = vec![0];
                    m.send_levels.clear();
                }
            }
            changed(s);
            None
        }
        MCmd::UnrouteTo(n) => {
            let tg = targets(s, n);
            for m in s.project.mixer.iter_mut() {
                m.routes.retain(|r| !tg.contains(r));
                m.send_levels.retain(|(d, _)| !tg.contains(d));
            }
            changed(s);
            None
        }
        MCmd::Solo(n) => {
            solo(s, n);
            None
        }
        MCmd::Arm(n, on) => {
            let tg = targets(s, n);
            app.arm_tracks(&tg, on)
        }
        MCmd::ArmTrack(t, on) => app.arm_tracks(&[t], on),
        MCmd::Latency(t, input, None) => {
            set_latency(s, t, input, 0.0);
            None
        }
        MCmd::Latency(t, input, Some(u)) => {
            crate::typein::open(s, crate::typein::Target::Latency(t, input, u), at);
            None
        }
        MCmd::Separator(n) => {
            let on = !track(s, n).is_some_and(|m| m.separator);
            for t in targets(s, n).into_iter().filter(|&t| t > 0) {
                if let Some(m) = track_mut(s, t) {
                    m.separator = on;
                }
            }
            None
        }
        MCmd::LatencyCheck(t, input, on) => {
            set_latency_check(s, t, input, on);
            None
        }
        MCmd::CreateGroup(n) => {
            crate::playlist::start_edit(s, EditTarget::MixerGroup(n), at);
            None
        }
        MCmd::AutoColorGroup(n) => {
            if let Some(g) = group(s, n) {
                if let Some(c) = track(s, *g.start()).and_then(|m| m.color) {
                    for t in g {
                        if let Some(m) = track_mut(s, t) {
                            m.color = Some(c);
                        }
                    }
                }
            }
            None
        }
        MCmd::SelectGroup(n) => {
            let Some(g) = group(s, n) else { return Some("Not in a group".into()) };
            s.selected_mixer = n;
            s.mixer.sel = g.collect();
            None
        }
        MCmd::Dock(n, d) => {
            for t in targets(s, n).into_iter().filter(|&t| t > 0) {
                if let Some(m) = track_mut(s, t) {
                    m.dock = d.min(os_model::DOCK_RIGHT);
                }
            }
            None
        }
        MCmd::Threaded(n) => {
            let on = !track(s, n).is_none_or(|m| m.threaded);
            for t in targets(s, n) {
                if let Some(m) = track_mut(s, t) {
                    m.threaded = on;
                }
            }
            changed(s);
            None
        }
        MCmd::AutoBypassAll => {
            switch_auto_bypass(s);
            None
        }
        // Answered in `run`.
        MCmd::SlotHelp(_) | MCmd::SlotScale(..) | MCmd::SaveState(_) => None,
        MCmd::OpenState(n, p) => open_state(s, n, &p, false),
        MCmd::InsertState(n, p) => {
            let n = add_track(s, Some(n.max(1)));
            open_state(s, n, &p, true)
        }
        MCmd::PdcAuto => {
            s.project.pdc_off = !s.project.pdc_off;
            changed(s);
            Some(format!("Automatic plugin delay compensation {}", if s.project.pdc_off { "off" } else { "on" }))
        }
        MCmd::ViewWaveforms => {
            view_waveforms(s);
            None
        }
        MCmd::ViewExtra => {
            s.mixer.extra = !s.mixer.extra;
            None
        }
        MCmd::AutoClips => {
            let on = crate::prefs::toggle(&crate::prefs::AUTO_AUDIO_CLIPS);
            Some(format!("Auto-create audio clips {}", if on { "on" } else { "off" }))
        }
        MCmd::RecCheck(i) => crate::disk_rec_menu::toggle(i),
        MCmd::RecDepth(i) => crate::disk_rec_menu::set_depth(i),
        MCmd::RenderArmed => return crate::disk_rec_menu::render_armed(app),
        MCmd::AltSolo(n) => {
            solo_with(s, n, true);
            None
        }
        MCmd::RouteChannels { dst, spread } => route_channels(s, dst, spread),
        MCmd::SelectChannels(n) => {
            let tg = targets(s, n);
            let rows: std::collections::BTreeSet<usize> =
                s.project.channels.iter().enumerate().filter(|(_, c)| tg.contains(&c.mixer_track)).map(|(i, _)| i).collect();
            let k = rows.len();
            s.rack.sel = rows;
            Some(format!("Selected {k} channel(s)"))
        }
        MCmd::SelectChannelsTracks(n) => {
            let tg = targets(s, n);
            let rows: std::collections::BTreeSet<usize> =
                s.project.channels.iter().enumerate().filter(|(_, c)| tg.contains(&c.mixer_track)).map(|(i, _)| i).collect();
            let k = rows.len();
            s.rack.sel = rows;
            let tracks = crate::track_links::tracks_routed_to(s, &tg);
            if let Some(&t) = tracks.first() {
                s.playlist.track = t;
            }
            Some(format!("Selected {k} channel(s) and {} playlist track(s)", tracks.len()))
        }
        MCmd::AssignAudio(n) => {
            let tg = targets(s, n);
            crate::track_links::assign_audio(s, &tg)
        }
        MCmd::UnassignAudio(n) => {
            let tg = targets(s, n);
            crate::track_links::unassign_audio(s, &tg)
        }
        MCmd::SelectDest(n) => select_linked(s, n, true),
        MCmd::SelectSources(n) => select_linked(s, n, false),
        MCmd::SelectAll => {
            s.mixer.sel = s.project.mixer.iter().map(|m| m.index).filter(|&t| t <= inserts(s)).collect();
            s.mixer.faders = FaderGroup::default();
            None
        }
        MCmd::Trim { .. } => unreachable!(),
        MCmd::MoveLeft(n) => move_track(s, n, -1),
        MCmd::MoveRight(n) => move_track(s, n, 1),
        MCmd::Delete(n) => delete_track(s, n),
        MCmd::InsertOne(n) => {
            let n = add_track(s, Some(n.max(1)));
            Some(format!("Inserted {}", name(s, n)))
        }
        MCmd::InsertMultiple(n) => {
            crate::playlist::start_edit(s, EditTarget::MixerInsert(n.max(1)), at);
            if let Some(e) = s.playlist.edit.as_mut() {
                e.sel = true;
            }
            Some("How many tracks to insert: type a number, Enter inserts them".into())
        }
        MCmd::RenderWave(n) => {
            let tracks = targets(s, n);
            app.open_track_render(tracks);
            return None;
        }
        MCmd::Route { dst, only, side } => route(s, dst, only, side),
        MCmd::FullSize(index) => {
            if usize::from(index) >= FULL_SIZES.len() { return None; }
            let old_width = full_size(s).1;
            s.mixer.full_size = index;
            s.mixer_scroll *= full_size(s).1 / old_width;
            crate::prefs::set_text("mixer_full_size", &index.to_string());
            None
        },
        MCmd::Layout(mode) => {
            set_layout(s, mode);
            None
        },
        MCmd::Separator(n) => {
            let mut names: Vec<String> = crate::prefs::text("mixer_separators").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
            let key = name(s, n);
            let enabled = !has_separator(s, n);
            names.retain(|v| v != &key);
            if let Some(track) = s.project.mixer.get_mut(usize::from(n)) {
                track.separator = enabled;
                s.piano.dirty = true;
            }
            crate::prefs::set_text("mixer_separators", &serde_json::to_string(&names).unwrap_or_default());
            None
        }
        MCmd::InspectorLeft => {
            crate::prefs::set_text("mixer_inspector_left", if inspector_left() { "false" } else { "true" });
            Some("Mixer inspector position saved".into())
        }
        MCmd::AttachedInspectorShow(key) => {
            crate::workspace_visibility::toggle(key);
            None
        }
        MCmd::AttachedInspectorStyle(full) => {
            crate::settings_file::set_flag(crate::attached_mixer::FULL_INSPECTOR_SETTING, full);
            None
        }
        MCmd::AttachedInspectorMove(section, delta) => {
            let full = crate::attached_mixer::prefers_full_strip();
            s.playlist.inspector_layouts.get_mut(full).move_section(section,delta);
            s.playlist.inspector_layouts.save(full);
            None
        }
        MCmd::AttachedInspectorReset => {
            let full = crate::attached_mixer::prefers_full_strip();
            *s.playlist.inspector_layouts.get_mut(full) = Default::default();
            s.playlist.inspector_layouts.save(full);
            None
        }
        MCmd::CablePhysics => {
            let c = s.cables.get_mut();
            c.debug = !c.debug;
            None
        }
        MCmd::Animations(l) => {
            crate::anim::set_level(l);
            crate::anim::save(l);
            s.cables.get_mut().animate(crate::anim::cables_swing(l));
            // Everything restyles at once (menus' borders, what animates): the whole window repaints.
            app.invalidate();
            None
        }
        MCmd::OpenVisualizer(_) | MCmd::VisualizerVideoOptions(_) | MCmd::VisualVideo { .. } => None,
        MCmd::AddEffect(slot, index) => {
            let t = s.selected_mixer;
            let Some(nm) = s.session.plugins.effects.get(index).map(|a| a.desc.name.clone()) else { return None };
            crate::rack_mixer::detach(s,t,slot);
            crate::peak_link::remove_slot(s,t,slot);
            if let Some(m) = track_mut(s, t) {
                m.slots[usize::from(slot)] = Some(crate::plugins::new_slot(&nm));
                m.slots_enabled = true;
                m.slot_on[usize::from(slot)] = true;
                m.slot_mix[usize::from(slot)] = 1.0;
                m.slot_cpu[usize::from(slot)] = os_model::PluginCpu::default();
            }
            forget_slot_ui(s, t, slot);
            if user_slot_index(slot)>=9 {s.mixer.slot_scroll.insert(t,user_slot_index(slot).saturating_sub(8));}
            s.mixer.pending.push(FxReq::Create { track: t, slot, index, state: None });
            changed(s);
            None
        }
        MCmd::AddContainer(slot) => {
            // The slot's instance goes as a replaced effect's does; the container plays from the next tick
            // (`App::sync_containers`).
            let t = s.selected_mixer;
            clear_slot(s, t, slot);
            if let Some(m) = track_mut(s, t) {
                m.slots[usize::from(slot)] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: crate::container::CONTAINER.into(), state: crate::container::encode(&[]) });
            }
            changed(s);
            None
        }
        MCmd::SlotDelete(slot) => {
            clear_slot(s, s.selected_mixer, slot);
            changed(s);
            None
        }
        // `run` makes it a step of its own.
        MCmd::Wrap(..) => None,
        MCmd::Member(slot, i, op) => {
            let msg = app.edit_member(slot, i, op);
            changed(&mut app.state);
            msg
        }
        MCmd::MemberAdd(slot, index) | MCmd::MemberAddInst(slot, index) => {
            let msg = app.add_member(slot, index, matches!(c, MCmd::MemberAddInst(..)));
            changed(&mut app.state);
            msg
        }
        MCmd::MemberReplace(slot, i, index) | MCmd::MemberReplaceInst(slot, i, index) => {
            let msg = app.replace_member(slot, i, index, matches!(c, MCmd::MemberReplaceInst(..)));
            changed(&mut app.state);
            msg
        }
        MCmd::MemberRename(slot, i) => {
            let t = s.selected_mixer;
            if let Some(m) = crate::container::members(s, t, slot).and_then(|l| l.get(i).cloned()) {
                crate::playlist::start_edit(s, EditTarget::MemberName(t, slot, m.id), at);
            }
            None
        }
        MCmd::MemberColor(slot, i, c) => {
            let t = s.selected_mixer;
            if let Some(m) = crate::container::members(s, t, slot).and_then(|l| l.get(i).cloned()) {
                crate::container::edit_own(s, t, slot, m.id, crate::container::COLOR, |m| m.color = c);
            }
            None
        }
        MCmd::MemberRandomColor(slot, i) => {
            let t = s.selected_mixer;
            if let Some(m) = crate::container::members(s, t, slot).and_then(|l| l.get(i).cloned()) {
                let seed = (u64::from(t) << 16 | u64::from(slot) << 8 | u64::from(m.id)).wrapping_mul(0x9e37_79b9) ^ u64::from(rand_seed());
                let c = crate::patterns::random_color(seed);
                crate::container::edit_own(s, t, slot, m.id, crate::container::COLOR, |m| m.color = Some(c));
            }
            None
        }
        MCmd::ContainerList(slot) => {
            crate::container::show(s, s.selected_mixer, slot);
            None
        }
        MCmd::SlotMove(slot, d) => {
            let t = s.selected_mixer;
            let o = visible_user_slot_index(s,t,slot) as i32 + i32::from(d);
            if !(0..user_slot_capacity(s,t) as i32).contains(&o) {
                return None;
            }
            let destination = visible_user_slot(s, t, o as usize);
            rotate_effect_slots(s, t, &[slot, destination]);
            None
        }
        MCmd::SlotColor(slot, c) => {
            let t = s.selected_mixer;
            crate::edit::mixer::set_slot_color(&mut s.session, t, slot, c);
            match c {
                Some(c) => s.mixer.slot_colors.insert((t, slot), c),
                None => s.mixer.slot_colors.remove(&(t, slot)),
            };
            None
        }
        MCmd::SlotRandomColor(slot) => {
            let t = s.selected_mixer;
            let c = crate::patterns::random_color((u64::from(t) << 8 | u64::from(slot)).wrapping_mul(0x9e37_79b9) ^ u64::from(rand_seed()));
            crate::edit::mixer::set_slot_color(&mut s.session, t, slot, Some(c));
            s.mixer.slot_colors.insert((t, slot), c);
            None
        }
        MCmd::SlotRename(slot) => {
            let t = s.selected_mixer;
            crate::playlist::start_edit(s, EditTarget::SlotName(t, slot), at);
            None
        }
        MCmd::SlotView(slot) => {
            let t = s.selected_mixer;
            s.mixer.pending.push(FxReq::Toggle { track: t, slot });
            None
        }
        MCmd::SlotSidechain(t, slot, port) => {
            let sources = inputs(s, t);
            if [slot_sidechain(s, t, slot), port].into_iter()
                .filter_map(|p| sources.get(p.checked_sub(1)?))
                .any(|&src| group_locked(s, src))
            {
                return Some(LOCK_MESSAGE.into());
            }
            if crate::project_plugins::set_slot_sidechain(&mut s.session.project, &s.session.plugins, t, slot, port) {
                changed(s);
                None
            } else {
                Some("This effect has no sidechain input".into())
            }
        }
    };
    app.invalidate();
    msg
}

/// Tracks a "selected track(s)" command acts on: the selection when `n` is in it, else `n` alone.
fn targets(s: &State, n: u16) -> Vec<u16> {
    if is_selected(s, n) { selected(s) } else { vec![n] }
}

fn rand_seed() -> u32 {
    crate::clip_colors::clock() as u32
}

/// Keys while the mixer is in front (§2): F2 rename, Del delete, Alt+Left / Right move, S solo, Alt+S alt solo,
pub(crate) fn channel_copy(s:&State,n:u16)->Option<ChannelCopy> {
    Some(ChannelCopy {track:track(s,n)?.clone(),names:s.mixer.slot_names.iter().filter_map(|(&(t,k),v)|(t==n).then(||(k,v.clone()))).collect()})
}

pub(crate) fn put_channel(s:&mut State,c:ChannelCopy) {
    let n=c.track.index;
    if let Some(dst)=track_mut(s,n) {*dst=c.track;} else {return;}
    s.mixer.slot_names.retain(|(t,_),_|*t!=n);
    for (k,v) in c.names {s.mixer.slot_names.insert((n,k),v);}
    for slot in 0..64 {s.mixer.pending.push(FxReq::Delete{track:n,slot});}
    changed(s);
}

fn copy_channel(app:&mut App,n:u16)->Option<String> {
    app.mixer_tick();
    app.params_tick();
    app.store_builtin_states();
    let mut project=app.state.project.clone();
    if let Err(e)=crate::project_plugins::store_hosted(&mut project,&app.plugins){return Some(e);}
    let mut copied=channel_copy(&app.state,n)?;
    copied.track=project.mixer.iter().find(|t|t.index==n)?.clone();
    app.state.mixer.clipboard=Some(copied);
    Some(format!("Copied {} including effects and routing",name(&app.state,n)))
}

fn paste_channel(app:&mut App,n:u16)->Option<String> {
    if protected_routes(&app.state, n) || group_structure_locked(&app.state, n) { return Some(LOCK_MESSAGE.into()); }
    if app.state.rec.audio {return Some("Stop the take before pasting a mixer channel".into());}
    let Some(mut c)=app.state.mixer.clipboard.clone() else {return Some("Copy a mixer channel first (Ctrl+C)".into());};
    if n==0 {return Some("Paste onto an insert channel, not the master".into());}
    if c.track.routes.iter().any(|&dst| locked(&app.state, dst)) { return Some(LOCK_MESSAGE.into()); }
    c.track.edit_locked = false;
    c.track.group_locked = false;
    if c.track.routes.iter().any(|&dst|dst==n || makes_loop(&app.state,n,dst)) {
        return Some("Cannot paste this routing here: it would create a feedback loop".into());
    }
    app.mixer_tick();app.store_builtin_states();
    if let Err(e)=crate::project_plugins::store_hosted(&mut app.state.session.project,&app.state.session.plugins){return Some(e);}
    let old=channel_copy(&app.state,n)?;
    c.track.index=n;c.track.origin=old.track.origin;
    c.track.runtime_id=MixerTrack::new(n).runtime_id;
    crate::history::record(&mut app.state,"Paste mixer channel",crate::history::Snap::MixerChannel(Box::new(old)));
    put_channel(&mut app.state,c);
    app.mixer_tick();app.sync_effects();app.sync_wrapped();app.sync_native();
    Some(format!("Pasted channel settings, effects and routing into {}",name(&app.state,n)))
}

/// Ctrl+L / Shift+Ctrl+L route the selected channels, Alt+L / Ctrl+Alt+L / Ctrl+A select (spec:
/// ui/mixer-track-commands.md).
pub fn key(app: &mut App, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
    use winit::keyboard::{Key, NamedKey};
    let n = app.state.selected_mixer;
    let letter = |c: &str, l: &str| c.eq_ignore_ascii_case(l);
    if ctrl {
        let msg = match key {
            Key::Character(c) if letter(c,"c") && !alt && !app.shift => copy_channel(app,n),
            Key::Character(c) if letter(c,"v") && !alt && !app.shift => paste_channel(app,n),
            Key::Character(c) if letter(c, "l") && alt => run(app, MCmd::SelectSources(n)),
            Key::Character(c) if letter(c, "l") => {
                let spread = app.shift;
                run(app, MCmd::RouteChannels { dst: n, spread })
            }
            Key::Character(c) if letter(c, "a") && !alt => run(app, MCmd::SelectAll),
            _ => return false,
        };
        if msg.is_some() {
            app.state.message = msg;
        }
        app.invalidate();
        return true;
    }
    let msg = match key {
        Key::Character(c) if alt && letter(c, "s") => run(app, MCmd::AltSolo(n)),
        Key::Character(c) if alt && letter(c, "l") => run(app, MCmd::SelectChannels(n)),
        Key::Character(c) if alt && letter(c, "w") => run(app, MCmd::ViewWaveforms),
        // Disk recording: Alt+R renders the armed tracks, Shift+Alt+R the selected ones (spec: audio/disk-recording.md §2).
        Key::Character(c) if alt && letter(c, "r") && app.shift => run(app, MCmd::RenderWave(n)),
        Key::Character(c) if alt && letter(c, "r") => run(app, MCmd::RenderArmed),
        Key::Named(NamedKey::F2) => run(app, MCmd::Rename(n)),
        Key::Named(NamedKey::Delete) => run(app, MCmd::Delete(n)),
        Key::Named(NamedKey::ArrowLeft) if alt => run(app, MCmd::MoveLeft(n)),
        Key::Named(NamedKey::ArrowRight) if alt => run(app, MCmd::MoveRight(n)),
        Key::Named(NamedKey::ArrowLeft) => {
            if n > 0 {
                select(&mut app.state, n - 1, false);
            }
            None
        }
        Key::Named(NamedKey::ArrowRight) => {
            if n < inserts(&app.state) {
                select(&mut app.state, n + 1, false);
            }
            None
        }
        Key::Character(c) if c.eq_ignore_ascii_case("s") && !alt => run(app, MCmd::Solo(n)),
        _ => return false,
    };
    if msg.is_some() {
        app.state.message = msg;
    }
    app.invalidate();
    true
}

/// New peaks from the audio thread: meters rise, fall and hold by elapsed time (`meters::step`). True while any meter
/// is still moving.
pub fn feed_meters(s: &mut State, peaks: &[[f32; 2]], vu: Option<&[[f32; 2]]>) -> Vec<u16> {
    let now = std::time::Instant::now();
    // Long gaps (the app was idle) count as one frame, so a meter does not vanish in a single step.
    let dt = s.mixer.meter_at.map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
    s.mixer.meter_at = Some(now);
    let m = &mut s.mixer.meters;
    if m.len() < peaks.len() {
        m.resize(peaks.len(), Default::default());
    }
    let mut moving = false;
    let mut changed = Vec::new();
    for (i, v) in m.iter_mut().enumerate() {
        let before = (v.db, v.hold, v.vu);
        let p = peaks.get(i).copied().unwrap_or([0.0; 2]);
        moving |= crate::meters::step(v, p, dt, &s.mixer.meter_cfg);
        if let Some(level) = vu.and_then(|levels| levels.get(i)) {
            v.vu = *level;
            v.vu_idle = 0.0;
        } else {
            v.vu_idle += dt;
            if v.vu_idle > 0.1 {
                for level in &mut v.vu {
                    *level *= (-dt / 0.065).exp();
                    if *level < 1e-6 { *level = 0.0; }
                }
            }
        }
        moving |= v.active();
        if before != (v.db, v.hold, v.vu) {
            changed.push(i as u16);
        }
    }
    // View ▸ Waveforms: one reading per meter step; the waveforms keep scrolling until they have gone quiet.
    if s.mixer.waveforms {
        let w = &mut s.mixer.waves;
        w.resize_with(peaks.len().max(w.len()), Default::default);
        for (i, wave) in w.iter_mut().enumerate() {
            let p = peaks.get(i).copied().unwrap_or([0.0; 2]);
            wave.push_back(p.map(f32::abs));
            if wave.len() > WAVE_LEN {
                wave.pop_front();
            }
        }
        moving |= w.iter().any(|wave| wave.iter().any(|p| p[0] > 1e-5 || p[1] > 1e-5));
    }
    if !moving {
        s.mixer.meter_at = None;
    }
    changed
}

impl App {
    /// Mixer slot work on the UI thread (`plugin_tick`): create / open / close / drop hosted effect instances.
    pub(crate) fn mixer_tick(&mut self) {
        self.mixer_requests();
        self.sync_containers();
    }

    fn mixer_requests(&mut self) {
        let reqs = std::mem::take(&mut self.state.mixer.pending);
        if reqs.is_empty() {
            return;
        }
        let mut relink = false;
        // Creates waiting for a native plugin's first check (`Plugins::effect_ready`); a newer request for the same
        // slot replaces a waiting one.
        let mut waiting: Vec<FxReq> = Vec::new();
        let mut done = false;
        for r in reqs {
            if let FxReq::Create { track, slot, .. } | FxReq::Delete { track, slot } = r {
                waiting.retain(|w| !matches!(*w, FxReq::Create { track: t, slot: s, .. } if (t, s) == (track, slot)));
            }
            if let FxReq::Create { index, .. } = r {
                if !self.plugins.effect_ready(index) {
                    let name = self.plugins.effects.get(index).map(|a| a.desc.name.clone()).unwrap_or_default();
                    let msg = format!("Trying {name} before its first load...");
                    if self.state.message.as_deref() != Some(msg.as_str()) {
                        self.state.message = Some(msg);
                        done = true;
                    }
                    waiting.push(r);
                    continue;
                }
            }
            done = true;
            match r {
                FxReq::Create { track, slot, index, state } => match self.plugins.create_effect(track, slot, index, state.as_deref()) {
                    Ok(_) => {
                        self.state.session.plugins.added(&self.state.session.settings, crate::plugins::fx_key(track, slot));
                        relink = true;
                        self.open_fx(track, slot);
                    }
                    Err(e) => {
                        if let Some(m) = track_mut(&mut self.state, track) {
                            m.slots[usize::from(slot)] = None;
                        }
                        self.state.message = Some(format!("Effect: {e}"));
                    }
                },
                FxReq::Toggle { track, slot } => {
                    let key = crate::plugins::fx_key(track, slot);
                    if !self.editors.close_if_open(&mut self.state.session.plugins, key) {
                        self.open_fx(track, slot);
                    }
                }
                FxReq::Show { track, slot } => self.open_fx(track, slot),
                FxReq::Delete { track, slot } => {
                    let key = crate::plugins::fx_key(track, slot);
                    if self.plugins.hosted.contains_key(&key) {
                        // Kept for an undo that brings the slot back (`control::host`).
                        self.plugins.keep(key);
                        self.plugins.drop_key(key);
                        self.state.params.remap(|k| (k != key).then_some(k));
                        relink = true;
                    }
                }
                FxReq::Remap(map) => {
                    let slot_at = |t, k| map.iter().find(|(a, _)| *a == (t, k)).map_or((t, k), |&(_, b)| b);
                    self.plugins.remap_fx(&|t, k| Some(slot_at(t, k)));
                    for request in &mut waiting {
                        if let FxReq::Create { track, slot, .. } = request {
                            (*track, *slot) = slot_at(*track, *slot);
                        }
                    }
                    self.state.params.remap(|key| match crate::plugins::fx_of(key) {
                        Some(at) => Some(map.iter().find(|(a, _)| *a == at).map_or(at, |&(_, b)| b)).map(|(t, k)| crate::plugins::fx_key(t, k)),
                        None => Some(key),
                    });
                    relink = true;
                }
            }
        }
        waiting.append(&mut self.state.mixer.pending);
        self.state.mixer.pending = waiting;
        if relink {
            self.transport.set_effects(self.plugins.effects());
            self.state.piano.dirty = true;
        }
        if done {
            self.invalidate();
        }
    }

    /// Tesla on track `t`: the toolbar's audio editor button puts it on the master, as FL opens Edison there (spec:
    /// plugins/tesla/requests.md #5); the track menu's "Open audio editor" on that track. It shows the track's first
    /// Tesla, adding one when it has none; `new` (the button's right click) always adds one, in the first free slot.
    /// An added Tesla is an "Add effect" step, as FL's Edison is one ("insert effect plugin").
    pub(crate) fn audio_editor(&mut self, t: u16, new: bool) {
        if !new {
            if let Some(k) = first_tesla(&self.state, t) {
                self.state.mixer.pending.push(FxReq::Show { track: t, slot: k });
                return self.invalidate();
            }
        }
        crate::control::edit_app(self, "Add effect", Region::Project, |app| app.add_tesla(t, None));
    }

    /// Open audio editor and record: a Tesla on track `t` set up as an audio logger, as FL's quick load sets Edison
    /// (spec: plugins/tesla/README.md "Recording into Tesla from AQUILA"): records on the host's play, for 5
    /// minutes, appended, slaved to the transport, armed.
    pub(crate) fn audio_logger(&mut self, t: u16) {
        crate::control::edit_app(self, "Add effect", Region::Project, |app| app.tesla_for_recording(t, |s| {
            s.rec.when = tesla::state::WHEN_ON_PLAY;
            s.rec.max = AUDIO_LOG_5_MINUTES;
            s.rec.append = true;
            s.rec.slave = true;
            s.rec.armed = true;
        }));
    }

    /// A Tesla on track `t` to record into (spec: plugins/tesla/README.md "Recording into Tesla from AQUILA"):
    /// the track's first Tesla when it holds no sample, else a new one in the first free slot, so no audio or undo
    /// history is touched. `set` changes its state (the empty one is reloaded with it, a new one starts from it) and
    /// its window is shown. False when there is no Tesla to use (the message says why).
    pub(crate) fn tesla_for_recording(&mut self, t: u16, set: impl FnOnce(&mut tesla::state::Saved)) -> bool {
        use tesla::state::{from_plugin_state, plugin_state, Saved};
        let empty = first_tesla(&self.state, t).and_then(|k| {
            let key = crate::plugins::fx_key(t, k);
            let saved = self.plugins.state(key).and_then(|b| from_plugin_state(&b)).filter(|s| s.sample.is_empty())?;
            Some((k, key, saved))
        });
        let saved = match empty {
            Some((k, key, mut saved)) => {
                set(&mut saved);
                if self.plugins.set_state(key, &plugin_state(&saved)) {
                    self.plugins.mark_edited(key);
                    self.state.mixer.pending.push(FxReq::Show { track: t, slot: k });
                    changed(&mut self.state);
                    self.invalidate();
                    return true;
                }
                saved
            }
            None => {
                let mut saved = Saved::default();
                set(&mut saved);
                saved
            }
        };
        self.add_tesla(t, Some(plugin_state(&saved)))
    }

    /// A new Tesla in track `t`'s first free slot, starting from `state` when given; false (with a message) when
    /// Tesla is missing or the track is full.
    pub(crate) fn add_tesla(&mut self, t: u16, state: Option<Vec<u8>>) -> bool {
        use crate::plugins::TESLA;
        let s = &mut self.state;
        let Some(index) = s.session.plugins.effect_index(TESLA) else {
            s.message = Some(format!("{TESLA} is not available"));
            self.invalidate();
            return false;
        };
        let Some(k) = track(s, t).and_then(|m| m.slots.iter().enumerate().find(|(k,s)|*k!=10&&s.is_none()).map(|(k,_)|k)) else {
            s.message = Some("No free effect slot on this track".into());
            self.invalidate();
            return false;
        };
        let m = track_mut(s, t).expect("the track");
        m.slots[k] = Some(crate::plugins::new_slot(TESLA));
        // Match Add Effect so a fresh editor is processed even on a track whose FX were off.
        m.slots_enabled = true;
        m.slot_on[k] = true;
        m.slot_mix[k] = 1.0;
        m.slot_cpu[k] = os_model::PluginCpu::default();
        forget_slot_ui(s, t, k as u8);
        s.mixer.pending.push(FxReq::Create { track: t, slot: k as u8, index, state });
        changed(s);
        self.invalidate();
        true
    }

    /// Remove all (audio editor) instances (spec: plugins/tesla/README.md "Recording into Tesla from AQUILA"):
    /// asks first, since removed slots can't be brought back yet; with none, says so.
    /// The External input question for track `t` (spec: audio/track-io.md §1.4), unless Remember my choice answered it.
    pub(crate) fn ask_external(&mut self, t: u16) {
        use crate::dialog::{spans, Answer, Kind, Msg, Then};
        // Settings ▸ Recording's External input question: Ask, Switch to External input only, Keep the record source.
        match crate::prefs::index(&crate::prefs::EXTERNAL_INPUT) {
            1 => external_only(&mut self.state, t),
            2 => {}
            _ => {
                let text = "You've selected an external input. Do you want to switch to External input only to avoid recording internal audio on this track?";
                let mut m = Msg::new(Kind::Question, "External input", spans(&[text]), &[Answer::Yes, Answer::No], Then::ExtInput(t));
                m.remember = Some((&crate::messages::EXT_INPUT, false));
                self.show_msg(m);
            }
        }
    }

    pub(crate) fn ask_remove_teslas(&mut self) -> Option<String> {
        let n = teslas(&self.state).len();
        if n == 0 {
            return Some("No audio editors in the mixer".into());
        }
        let (x, y) = self.mouse;
        let items = vec![
            PItem::head(remove_question(n)),
            PItem::new("Remove", Cmd::Mixer(MCmd::RemoveTeslasNow)),
            PItem::new("Cancel", Cmd::Nothing),
        ];
        self.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
        self.invalidate();
        None
    }

    pub(crate) fn open_fx(&mut self, track: u16, slot: u8) {
        if locked(&self.state, track) { self.state.message = Some(LOCK_MESSAGE.into()); return; }
        if let Some(source) = self.state.project.mixer.iter().find(|m| m.index == track)
            .and_then(|m| m.slots.get(usize::from(slot))?.as_ref())
            .and_then(crate::ara::link_source)
        {
            if let Some(message) = crate::ara::open_link(self, source) { self.state.message = Some(message); }
            return;
        }
        let key = crate::plugins::fx_key(track, slot);
        // A container: its list's window.
        if crate::container::members(&self.state, track, slot).is_some() {
            crate::container::show(&mut self.state, track, slot);
            return;
        }
        if !self.plugins.hosted.contains_key(&key) {
            if track_slot_is_visualizer(&self.state, track, slot) {
                crate::visualizer::open(self, track, slot);
                return;
            }
            self.state.message = Some("This slot's plugin is not hosted (no AQUILA version of it yet)".into());
            return;
        }
        #[cfg(not(plugin_windows))]
        {
            self.state.message = Some(crate::app::off_text(crate::app::PLUGIN_WINDOWS));
        }
        #[cfg(plugin_windows)]
        {
            if crate::ml_patch::open(self,key){return;}
            if self.open_generic_editor(key){return;}
            let info = fx_info(&self.state.project, &self.state.mixer, key);
            match info.map(|i| self.editors.open_window(&mut self.state.session.plugins, key, i)) {
                Some(Ok(())) => {
                    self.state.raise(crate::app::Win::Hosted(key));
                    self.select_window_track(key);
                }
                Some(Err(e)) => {
                    let message = format!("{}: {e}", slot_name(&self.state, track, slot).unwrap_or_default());
                    if let Some(path) = os_paths::user_file("plugin-window-error.txt") {
                        let _ = std::fs::write(path, &message);
                    }
                    self.state.message = Some(format!("Plugin: {message}"));
                }
                None => {}
            }
        }
    }

    /// Sample settings preserve mixer navigation for routing drags. Other linked plugin windows select their
    /// mixer track as clicking that insert would, scrolled into view; a channel on the master selects the master
    /// (spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and Startup project").
    #[cfg_attr(not(plugin_windows), allow(dead_code))]
    pub(crate) fn select_window_track(&mut self, key: usize) {
        if crate::plugins::fx_of(key).is_none()
            && self.state.project.channels.get(key).is_some_and(|c| c.kind.is_sampler()) {
            return;
        }
        if !crate::prefs::check(&crate::prefs::AUTO_SELECT_LINKED) {
            return;
        }
        let s = &self.state;
        let track = match crate::plugins::fx_of(key) {
            Some((t, _)) => Some(t),
            None => s.project.channels.get(key).map(|c| c.mixer_track),
        };
        let Some(t) = track.filter(|t| s.project.mixer.iter().any(|m| m.index == *t)) else { return };
        self.reveal_mixer_track(t);
    }

    pub(crate) fn reveal_mixer_track(&mut self, t: u16) {
        select(&mut self.state, t, false);
        // The master strip is fixed; an insert scrolls into the mixer's last painted view.
        if let Some(bar) = self.bar(crate::app::Scroll::MixerX).filter(|_| t > 0) {
            let (left, w) = crate::views::mixer::channel_span(&self.state, t);
            let scroll = self.state.mixer_scroll;
            if left < scroll {
                self.scroll_set(crate::app::Scroll::MixerX, left);
            } else if left + w > scroll + bar.view {
                self.scroll_set(crate::app::Scroll::MixerX, left + w - bar.view);
            }
        }
        self.invalidate();
    }
}

/// Shared by the Mixer and the host frame, without changing the selected insert.
pub(crate) fn toggle_slot(s: &mut State, t: u16, k: u8) -> Option<String> {
    if locked(s, t) { return Some(LOCK_MESSAGE.into()); }
    let on = *track(s, t)?.slot_on.get(usize::from(k))?;
    crate::history::record(s, "Effect bypass", crate::history::Snap::SlotEnabled(t, k, on));
    track_mut(s, t)?.slot_on[usize::from(k)] = !on;
    s.params.record_values.push((os_model::target::slot(t,k,os_model::target::SLOT_ON),format!("{} - Slot {} enabled",name(s,t),k+1),f64::from(!on)));
    changed(s);
    None
}

/// The plugin frame's title for a mixer slot: "Name (Insert N)" / "(Master)" (§7).
#[cfg(plugin_windows)]
pub fn fx_info(p: &os_model::Project, ui: &MixerUi, key: usize) -> Option<crate::plugin_window::ChannelInfo> {
    let (t, k) = crate::plugins::fx_of(key)?;
    let m = p.mixer.iter().find(|m| m.index == t)?;
    // As `slot_name`: the project's label, a session-only name, then the plugin's title.
    let name = m.slot_names.get(usize::from(k)).cloned().flatten()
        .or_else(|| ui.slot_names.get(&(t, k)).cloned())
        .or_else(|| m.slots.get(usize::from(k))?.as_ref().map(crate::project_plugins::slot_title))?;
    let sidechain = if crate::workspace_visibility::shown(SIDECHAIN_SOURCE_VISIBILITY) {
        crate::project_plugins::slot_ports(p, usize::from(t), usize::from(k)).1.checked_sub(1)
            .and_then(|input| {
                let source = *mixer_inputs(p, t).get(input)?;
                let label = p.mixer.iter().find(|track| track.index == source)
                    .and_then(|track| track.name.as_deref()).filter(|name| !name.is_empty())
                    .map_or_else(|| format!("Bus {source}"), str::to_owned);
                Some(format!("{}. {label}", input + 1))
            })
    } else {
        None
    };
    Some(crate::plugin_window::ChannelInfo {
        misc: None,
        icon: None,
        sidechain,
        name,
        target: m.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| if t == 0 { "Master".into() } else { format!("Bus {t}") }),
        enabled: m.slot_on[usize::from(k)],
        volume: 0.8,
        pan: 0.0,
        pitch_cents: 0,
        range: 2,
        track: t,
        max_track: t,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The track menu entry `label` (searched in the submenus too): whether it is enabled, its command and its mark.
    fn track_entry(a: &App, n: u16, label: &str) -> (bool, Cmd, Mark) {
        let items = track_items(&a.state, n);
        let all = items.iter().chain(items.iter().flat_map(|i| i.children.iter()));
        let found = all.filter(|i| i.label == label && !i.head).last().unwrap_or_else(|| panic!("no entry {label}"));
        (found.enabled, found.cmd.clone(), found.mark)
    }

    /// spec: ui/mixer.md §6.1 "Group, Layout and CPU entries": Separator toggles on the targets, one undo step; a group
    /// runs from a separator to the next; Create group... names the track and puts separators around the selection;
    /// Auto color group gives the group its first track's colour; Select ▸ Group selects it.
    #[test]
    fn group_entries_set_separators_and_act_on_the_group() {
        let mut a = app();
        assert_eq!(track_entry(&a, 3, "Separator"), (true, Cmd::Mixer(MCmd::Separator(3)), Mark::Check(false)));
        assert!(!track_entry(&a, 0, "Separator").0, "not on the master");
        assert!(!track_entry(&a, 3, "Auto color group").0, "no group yet");
        assert!(!track_entry(&a, 3, "Group").0, "Select ▸ Group: no group yet");
        assert_eq!(track_entry(&a, 3, "Compensate for master latency"), (false, Cmd::NotYet("Compensate for master latency"), Mark::Check(false)));
        let steps = a.state.history.at();
        run(&mut a, MCmd::Separator(3));
        assert!(track(&a.state, 3).unwrap().separator);
        assert_eq!(a.state.history.at(), steps + 1);
        assert_eq!(track_entry(&a, 3, "Separator").2, Mark::Check(true));
        assert_eq!((group(&a.state, 2), group(&a.state, 3), group(&a.state, 16)), (None, Some(3..=16), Some(3..=16)));
        crate::history::undo(&mut a.state);
        assert!(!track(&a.state, 3).unwrap().separator);

        // Create group... on 5 with 5 to 7 selected: the name box, then Enter.
        select(&mut a.state, 5, false);
        select(&mut a.state, 6, true);
        select(&mut a.state, 7, true);
        select(&mut a.state, 5, true);
        run(&mut a, MCmd::CreateGroup(5));
        let e = a.state.playlist.edit.as_ref().expect("the name box");
        assert_eq!((e.target, e.text.as_str()), (EditTarget::MixerGroup(5), ""));
        a.state.playlist.edit.as_mut().unwrap().text = "Drums".into();
        let steps = a.state.history.at();
        crate::playlist::commit_edit(&mut a.state);
        assert_eq!(name(&a.state, 5), "Drums");
        let seps: Vec<u16> = (1..=inserts(&a.state)).filter(|&t| track(&a.state, t).unwrap().separator).collect();
        assert_eq!(seps, vec![5, 8]);
        assert_eq!(group(&a.state, 6), Some(5..=7));
        assert_eq!(a.state.history.at(), steps + 1, "one step");

        // Auto color group: the first track's colour over the group; Select ▸ Group.
        let red = Rgb::new(200, 0, 0);
        track_mut(&mut a.state, 5).unwrap().color = Some(red);
        select(&mut a.state, 6, false);
        assert!(track_entry(&a, 6, "Auto color group").0);
        run(&mut a, MCmd::AutoColorGroup(6));
        let col = |a: &App, n: u16| track(&a.state, n).unwrap().color;
        assert_eq!((col(&a, 5), col(&a, 6), col(&a, 7), col(&a, 8)), (Some(red), Some(red), Some(red), None));
        assert_eq!(track_entry(&a, 6, "Group").1, Cmd::Mixer(MCmd::SelectGroup(6)));
        run(&mut a, MCmd::SelectGroup(6));
        assert_eq!((a.state.selected_mixer, a.state.mixer.sel.clone()), (6, vec![5, 6, 7]));
        // Esc in the name box changes nothing.
        run(&mut a, MCmd::CreateGroup(12));
        a.state.playlist.edit = None;
        assert!(!track(&a.state, 12).unwrap().separator);
    }


    /// The slot menu's Presets section works as in the plugin's window menu: the list, Browse presets and Save preset
    /// as... on the slot's plugin (§7.2).
    #[test]
    fn slot_menu_presets_act_on_the_slot() {
        let mut app = App::new(None);
        app.state.selected_mixer = 2;
        let key = crate::plugins::fx_key(2, 3);
        let m = slot_menu(&app, 3, 0.0, 0.0);
        let cmd = |label: &str| m.items.iter().find(|i| i.label == label && !i.head).map(|i| (i.enabled, i.cmd.clone())).unwrap();
        assert_eq!(cmd("Browse presets"), (true, Cmd::Preset(crate::presets::PCmd::Browse(key))));
        assert_eq!(cmd("Save preset as..."), (true, Cmd::Preset(crate::presets::PCmd::SaveAs(key))));
        let p = m.items.iter().find(|i| i.label == "Presets" && !i.head).unwrap();
        assert!(p.enabled, "a submenu of the plugin's presets (empty here: no plugin is hosted)");
    }

    #[test]
    fn workflow_effect_bypass_preserves_selection_locks_and_undo() {
        let mut a=app();
        a.state.selected_mixer=2;
        let before=a.state.project.clone();
        toggle_slot(&mut a.state,1,0);
        let after=a.state.project.clone();
        assert_eq!(a.state.selected_mixer,2);
        assert_eq!(track(&a.state,1).unwrap().slot_on[0],!before.mixer.iter().find(|m|m.index==1).unwrap().slot_on[0]);
        assert_eq!(track(&a.state,2),before.mixer.iter().find(|m|m.index==2));
        crate::history::undo(&mut a.state).unwrap();assert_eq!(a.state.project,before);
        crate::history::redo(&mut a.state).unwrap();assert_eq!(a.state.project,after);
        track_mut(&mut a.state,1).unwrap().edit_locked=true;
        let before=a.state.project.clone();let steps=a.state.history.done();
        assert_eq!(toggle_slot(&mut a.state,1,0),Some(LOCK_MESSAGE.into()));
        assert_eq!(a.state.project,before);assert_eq!(a.state.history.done(),steps);
    }

    #[test]
    fn mixer_track_menu_renames_and_applies_custom_color_with_undo() {
        use winit::keyboard::{Key, NamedKey};
        let mut a = app();
        let before = a.state.project.clone();
        let menu = track_menu(&a.state, 3, 0.0, 0.0);
        let rename = menu.items.iter().find(|item| item.cmd == Cmd::Mixer(MCmd::Rename(3))).unwrap();
        crate::playlist::run(&mut a, rename.cmd.clone());
        a.state.playlist.edit.as_mut().unwrap().text = "Lead vocal".into();
        crate::playlist::commit_edit(&mut a.state);
        assert_eq!(name(&a.state, 3), "Lead vocal");
        let color = menu.items.iter().flat_map(|item| &item.children)
            .find(|item| item.cmd == Cmd::Mixer(MCmd::CustomColor(3))).unwrap();
        crate::playlist::run(&mut a, color.cmd.clone());
        crate::patterns::hit(&mut a.state, crate::patterns::Hit::EditSwatch(0));
        a.state.pat_ui.name_box.as_mut().unwrap().custom.as_mut().unwrap().1=crate::theme_adjust::hsv(os_ui::Color::rgb(0x237BCD));
        crate::patterns::key(&mut a.state, &Key::Named(NamedKey::Enter), false);
        assert_eq!(track(&a.state, 3).unwrap().color, Some(Rgb::new(0x23, 0x7B, 0xCD)));
        assert_eq!(crate::history::undo(&mut a.state).as_deref(), Some("Mixer track color"));
        assert_eq!(crate::history::undo(&mut a.state).as_deref(), Some("Rename mixer track"));
        assert_eq!(a.state.project, before);
    }

    fn app() -> App {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app
    }

    fn asio(inputs: u16, outputs: u16) -> crate::device::DeviceInfo {
        crate::device::DeviceInfo {
            host: crate::device::ASIO,
            name: "Card".into(),
            rate: 48000,
            fixed: Some(256),
            buffers: None,
            channels: outputs,
            inputs,
            out_names: (1..=outputs).map(|c| format!("Out {c}")).collect(),
            in_names: vec!["Mic".into(), "Guitar".into(), "In 3".into()].into_iter().take(usize::from(inputs)).collect(),
            input_latency: None,
            rates: Vec::new(),
            sizes: Vec::new(),
            latency: None,
            instead: None,
        }
    }

    /// spec: audio/track-io.md §2.1: pairs first, then each input alone; outputs in pairs, else one entry.
    #[test]
    fn device_inputs_and_outputs_are_numbered_as_stored() {
        let d = asio(3, 5);
        let (pairs, monos) = input_choices(crate::device::InputSource::of_asio(&d).as_ref());
        assert_eq!(pairs, [(0, "Mic - Guitar".to_string())]);
        assert_eq!(monos, [(1, "Mic".to_string()), (2, "Guitar".to_string()), (3, "In 3".to_string())]);
        assert_eq!(output_choices(Some(&d)), [(0, "Out 1 - Out 2".to_string()), (1, "Out 3 - Out 4".to_string())], "a last odd output is not offered");
        assert_eq!(output_choices(Some(&asio(0, 1))), [(0, "Out 1".to_string())]);
        let wasapi = crate::device::DeviceInfo { host: "WASAPI", name: "Speakers".into(), ..asio(0, 2) };
        assert_eq!(crate::device::InputSource::of_asio(&wasapi), None, "an ASIO driver's inputs only under ASIO");
        let mic = crate::device::InputSource::of_system("Microphone", 2);
        assert_eq!(input_choices(Some(&mic)), (vec![(0, "Left - Right".to_string())], vec![(1, "Left".to_string()), (2, "Right".to_string())]), "the system's input device");
        assert_eq!(input_choices(Some(&crate::device::InputSource::of_system("Headset", 1))), (vec![], vec![(0, "In 1".to_string())]));
        assert_eq!(output_choices(Some(&wasapi)), [(0, "Speakers".to_string())]);
        assert_eq!(choice_label(-1, &pairs), "(none)");
        assert_eq!(choice_label(4, &monos), "(not available)");
    }

    /// spec: audio/track-io.md §2.6: the latency menus; values typed in ms, samples or beats; one undo step each.
    #[test]
    fn latency_settings_are_typed_in_and_undo() {
        use crate::typein::{accept, parse, LatUnit, Target};
        let mut a = app();
        a.state.tempo = 120.0;
        // The app's tick gives the tracks their ids, which the undo steps name them by.
        { let s = &mut a.state.session; s.control.settle(&mut s.project); }
        let labels = |p: &Popup| p.items.iter().map(|i| (i.label.to_string(), i.enabled)).collect::<Vec<_>>();
        let out = labels(&latency_menu(&a.state, 2, false, 0.0, 0.0));
        assert_eq!(out[0].0, "Track latency: (none)");
        assert_eq!(out[1], ("Reset".to_string(), false), "nothing to reset");
        assert!(out[2..5].iter().all(|(_, on)| *on));
        assert!(out.iter().any(|(l, on)| l == "Delay audio output" && *on));
        assert!(out.iter().any(|(l, on)| l == "Never" && !on), "the bypass stays greyed");
        let input = labels(&latency_menu(&a.state, 2, true, 0.0, 0.0));
        assert_eq!(input[0].0, "Input latency: (none)");
        assert_eq!(input.last().unwrap().0, "Adjust position of recorded audio");
        // ms, beats (500 ms at 120 BPM), with or without the unit; text that is no number changes nothing.
        let t = Target::Latency(2, false, LatUnit::Ms);
        assert_eq!(parse(t, false, "12.5 ms"), Some(12.5));
        assert_eq!(parse(t, false, "12.5%"), None);
        accept(&mut a.state, t, false, "12.5");
        assert_eq!(track(&a.state, 2).unwrap().latency_out, 12.5);
        assert_eq!(crate::typein::text(&a.state, Target::Latency(2, false, LatUnit::Beats), false), "0.025");
        accept(&mut a.state, Target::Latency(2, true, LatUnit::Beats), false, "0.5 beats");
        assert_eq!(track(&a.state, 2).unwrap().latency_in, 250.0);
        accept(&mut a.state, Target::Latency(2, true, LatUnit::Beats), false, "x");
        accept(&mut a.state, t, false, "5000");
        assert_eq!(track(&a.state, 2).unwrap().latency_out, 1000.0, "kept within a second");
        assert!(labels(&latency_menu(&a.state, 2, false, 0.0, 0.0))[1].1, "Reset");
        run(&mut a, MCmd::Latency(2, false, None));
        assert_eq!(track(&a.state, 2).unwrap().latency_out, 0.0);
        assert_eq!(latency_text(250.0), "250 ms");
        assert_eq!(latency_text(-1.25), "-1.25 ms");
        // Each change is one step, undone in turn.
        crate::history::undo(&mut a.state);
        assert_eq!(track(&a.state, 2).unwrap().latency_out, 1000.0);
        crate::history::undo(&mut a.state);
        crate::history::undo(&mut a.state);
        assert_eq!(track(&a.state, 2).unwrap().latency_in, 0.0);
        assert_eq!(track(&a.state, 2).unwrap().latency_out, 12.5);
    }

    /// The latency menus' checks, Adjust position of recorded audio and Delay audio output: on by default, each click one
    /// "Track latency" step that undoes; Delay audio output is greyed on the master.
    #[test]
    fn latency_checks_toggle_and_undo() {
        let mut a = app();
        a.state.session.control.settle(a.state.session.project.get_mut());
        let entry = |a: &App, t: u16, input: bool, label: &str| {
            let m = latency_menu(&a.state, t, input, 0.0, 0.0);
            let i = m.items.iter().find(|i| i.label == label).unwrap();
            (i.enabled, i.mark == Mark::Check(true), i.cmd.clone())
        };
        let (enabled, on, cmd) = entry(&a, 2, false, "Delay audio output");
        assert!(enabled && on);
        assert_eq!(cmd, Cmd::Mixer(MCmd::LatencyCheck(2, false, false)));
        assert!(!entry(&a, 0, false, "Delay audio output").0, "greyed on the master");
        run(&mut a, MCmd::LatencyCheck(2, false, false));
        assert!(!track(&a.state, 2).unwrap().delay_output);
        assert!(!entry(&a, 2, false, "Delay audio output").1, "unchecked");
        let (enabled, on, _) = entry(&a, 2, true, "Adjust position of recorded audio");
        assert!(enabled && on);
        run(&mut a, MCmd::LatencyCheck(2, true, false));
        assert!(!track(&a.state, 2).unwrap().adjust_recorded);
        assert!(track(&a.state, 3).unwrap().delay_output, "other tracks keep theirs");
        crate::history_ui::undo(&mut a.state);
        assert!(track(&a.state, 2).unwrap().adjust_recorded);
        crate::history_ui::undo(&mut a.state);
        assert!(track(&a.state, 2).unwrap().delay_output);
    }

    /// spec: audio/track-io.md §1.3, §1.4, §2.3: the record menu; choosing an input asks once; the edits undo, arming
    /// is no edit.
    #[test]
    fn choosing_an_input_asks_to_record_it_alone() {
        use crate::dialog::{Body, DHit};
        let mut a = app();
        let menu = record_menu(&a.state, 0.0, 0.0);
        let marked: Vec<&str> = menu.items.iter().filter(|i| i.mark == Mark::Radio(true)).map(|i| i.label.as_ref()).collect();
        assert_eq!(marked, ["Post EQ", "When armed"]);
        run(&mut a, MCmd::Input(1, 0));
        assert_eq!(track(&a.state, 1).unwrap().audio_in, 0);
        assert!(matches!(a.state.dialogs.last().map(|d| &d.body), Some(Body::Msg(m)) if m.title == "External input"));
        a.dialog_click(DHit::Button(0));
        assert_eq!(track(&a.state, 1).unwrap().rec_source, os_model::REC_EXTERNAL, "Yes");
        // Another input, or one chosen while the source is External input only: no question.
        run(&mut a, MCmd::Input(1, 2));
        assert!(a.state.dialogs.is_empty());
        // No, remembered: the next track is not asked and keeps its source.
        run(&mut a, MCmd::Input(2, 1));
        a.dialog_click(DHit::Remember);
        a.dialog_click(DHit::Button(1));
        assert_eq!(crate::prefs::choice(&crate::prefs::EXTERNAL_INPUT), "Keep the record source");
        run(&mut a, MCmd::Input(3, 1));
        assert!(a.state.dialogs.is_empty());
        assert_eq!(track(&a.state, 3).unwrap().rec_source, os_model::REC_POST_EQ);
        crate::prefs::set_choice(&crate::prefs::EXTERNAL_INPUT, 0);
        // Choosing an input armed the track (spec: audio/disk-recording.md §4). The edits undo; arming is kept through
        // them.
        assert!(track(&a.state, 3).unwrap().armed);
        run(&mut a, MCmd::Monitor(3, os_model::MONITOR_ON));
        run(&mut a, MCmd::Output(3, 1));
        crate::history::undo(&mut a.state);
        crate::history::undo(&mut a.state);
        let m = track(&a.state, 3).unwrap();
        assert_eq!((m.audio_out, m.monitor, m.armed), (-1, os_model::MONITOR_ARMED, true));
        assert!(m.monitored(), "armed with an input");
        crate::history::undo(&mut a.state);
        assert!(!track(&a.state, 3).unwrap().monitored(), "no input");
    }

    #[test]
    fn mixer_insert_copy_paste_routes_and_effects() {
        use os_model::target;
        use winit::keyboard::Key;
        let mut a=app();a.reset_hosted();
        a.plugins.effects=crate::plugins::builtin_effects();
        let src=&mut a.state.project.mixer[2];
        src.name=Some("Hi-hat".into());src.color=Some(Rgb::new(40,160,190));
        src.routes=vec![5,6];src.send_levels=vec![(5,0.65),(6,0.)];
        src.volume=Some(0.63);src.pan=Some(-0.25);src.strip=[15000,22000,12000,23000,34000,4,2];
        src.slots[1]=Some(os_model::SlotPlugin{id:os_model::Id::NONE,name:crate::plugins::EQ_FILE_NAME.into(),state:lemon_parametric_eq_2::params::default_state()});
        src.slot_mix[1]=0.72;
        a.sync_effects();
        let oldkey=crate::plugins::fx_key(2,1);
        let plugin=a.plugins.hosted[&oldkey].plugin.clone();
        let id=plugin.lock().unwrap().param_info(0).unwrap().id;
        {
            let mut p=plugin.lock().unwrap();assert!(p.activate(48000));assert!(p.set_param(id,0.7));
            p.process_fx(48000,&mut [0.;64],&mut [0.;64]);p.idle();
        }
        let edited_value=plugin.lock().unwrap().param_value(id).unwrap();
        assert!((edited_value-0.7).abs()<0.01,"edit {edited_value}");
        a.state.selected_mixer=2;
        assert!(key(&mut a,&Key::Character("c".into()),true,false));
        let clipboard=a.state.mixer.clipboard.clone().unwrap();
        a.state.project.automations.push(os_flp::project::new_automation(100,target::mixer(5,target::MIXER_VOLUME),0.5,4.));
        let count=inserts(&a.state);
        hit(&mut a,MHit::InsertBefore(3));
        assert_eq!(inserts(&a.state),count+1);
        assert_eq!(a.state.selected_mixer,3);
        assert_eq!(*track(&a.state,3).unwrap(),MixerTrack {slots_enabled:false,..MixerTrack::new(3)});
        assert_eq!(track(&a.state,2).unwrap().routes,vec![6,7]);
        assert_eq!(a.state.project.automations[0].target(),Some(target::mixer(6,target::MIXER_VOLUME)));
        assert!(key(&mut a,&Key::Character("v".into()),true,false));
        let dst=track(&a.state,3).unwrap();
        assert_eq!(dst.name,clipboard.track.name);assert_eq!(dst.strip,clipboard.track.strip);
        assert_eq!(dst.routes,vec![6,7]);assert_eq!(dst.send_levels,vec![(6,0.65),(7,0.)]);
        assert_eq!(dst.slots,clipboard.track.slots);assert_eq!(dst.slot_mix,clipboard.track.slot_mix);
        assert_eq!(a.state.project.automations.len(),1);
        let destplugin=&a.plugins.hosted[&crate::plugins::fx_key(3,1)].plugin;
        assert!(!std::sync::Arc::ptr_eq(&plugin,destplugin));
        assert!((destplugin.lock().unwrap().param_value(id).unwrap()-edited_value).abs()<0.01);
        crate::playlist::arr_mut(&mut a.state);
        let saved=os_flp::project::create(&a.state.project).unwrap();
        let back=os_flp::project::load(&os_flp::FlpFile::parse(&saved.to_bytes().unwrap()).unwrap()).unwrap();
        assert_eq!(back.mixer[3].routes,vec![6,7]);
        crate::history::undo(&mut a.state);assert_eq!(*track(&a.state,3).unwrap(),MixerTrack {slots_enabled:false,..MixerTrack::new(3)});
        crate::history::redo(&mut a.state);assert_eq!(track(&a.state,3).unwrap().routes,vec![6,7]);
        a.state.selected_mixer=6;
        let before=a.state.project.clone();
        assert!(paste_channel(&mut a,6).unwrap().contains("feedback"));assert_eq!(a.state.project,before);
    }

    #[test]
    fn knobs_bypass_preserves_values_and_undo() {
        let mut a=app();a.state.project.mixer[1].strip=[20000;7];
        let before=a.state.project.mixer[1].clone();
        hit(&mut a,MHit::StripBypass(1));assert!(a.state.project.mixer[1].strip_bypassed);
        let mut expected=before.clone();expected.strip_bypassed=true;assert_eq!(a.state.project.mixer[1],expected);
        crate::history::undo(&mut a.state);assert_eq!(a.state.project.mixer[1],before);
        crate::history::redo(&mut a.state);assert_eq!(a.state.project.mixer[1],expected);
        hit(&mut a,MHit::StripBypass(1));assert_eq!(a.state.project.mixer[1],before);
    }

    #[test]fn workflow_batch_mixer_move_effects_solo_and_undo(){
      let mut a=App::new(None);a.state.session.project=crate::locked::Locked::new(crate::app::test_project());for m in &mut a.state.session.project.mixer{m.name=Some(format!("T{}",m.index));m.slots_enabled=true;}a.state.selected_mixer=4;a.state.mixer.sel=vec![2,4];
      hit(&mut a,MHit::Effects(4));assert!(!track(&a.state,2).unwrap().slots_enabled&&!track(&a.state,4).unwrap().slots_enabled);assert_eq!(selected(&a.state).len(),2);crate::history::undo(&mut a.state).unwrap();assert!(track(&a.state,2).unwrap().slots_enabled);
      solo(&mut a.state,4);assert!(track(&a.state,2).unwrap().enabled&&track(&a.state,4).unwrap().enabled&&!track(&a.state,3).unwrap().enabled);solo(&mut a.state,4);assert!(track(&a.state,3).unwrap().enabled);
      a.state.project.channels[0].mixer_track=2;run(&mut a,MCmd::MoveRight(4));let names=|a:&App|(1..=6).map(|n|name(&a.state,n)).collect::<Vec<_>>();assert_eq!(names(&a),vec!["T1","T3","T5","T2","T4","T6"]);assert_eq!(a.state.project.channels[0].mixer_track,4);assert_eq!(selected(&a.state).len(),2);crate::history::undo(&mut a.state).unwrap();assert_eq!(names(&a),vec!["T1","T2","T3","T4","T5","T6"]);assert_eq!(a.state.project.channels[0].mixer_track,2);crate::history::redo(&mut a.state).unwrap();assert_eq!(names(&a),vec!["T1","T3","T5","T2","T4","T6"]);
    }
    #[test]
    fn select_mute_solo() {
        let mut a = app();
        let n = inserts(&a.state);
        assert_eq!(n, 16, "default mixer shows Bus 1-16");
        hit(&mut a, MHit::Strip(3));
        assert_eq!(selected(&a.state), vec![3]);
        a.ctrl = true;
        hit(&mut a, MHit::Strip(5));
        a.ctrl = false;
        assert_eq!(selected(&a.state), vec![5, 3]);
        hit(&mut a, MHit::Strip(2));
        assert_eq!(selected(&a.state), vec![2]);
        hit(&mut a, MHit::Led(4));
        assert!(!track(&a.state, 4).unwrap().enabled);
        hit(&mut a, MHit::Led(4));
        assert!(track(&a.state, 4).unwrap().enabled);
        right(&mut a, MHit::Led(6));
        assert!(a.state.project.mixer.iter().all(|m| m.enabled == (m.index == 0 || m.index == 6)), "solo");
        right(&mut a, MHit::Led(6));
        assert!(a.state.project.mixer.iter().all(|m| m.enabled), "unsolo");
        a.shift = true;
        hit(&mut a, MHit::Strip(7));
        a.shift = false;
        assert_eq!(selected(&a.state), vec![7]);
        assert!(a.state.playlist.edit.is_none());
        assert!(key(&mut a, &winit::keyboard::Key::Named(winit::keyboard::NamedKey::F2), false, false));
        assert_eq!(a.state.playlist.edit.as_ref().map(|e| e.target), Some(EditTarget::MixerName(7)));
        a.state.playlist.edit.as_mut().unwrap().text = "Drums".into();
        crate::playlist::commit_edit(&mut a.state);
        assert_eq!(name(&a.state, 7), "Drums");
    }

    #[test]
    fn mixer_batch_insert_validates_and_restores_routing_and_selection() {
        use crate::dialog::{Body, DHit};
        use crate::history;
        use winit::keyboard::{Key, NamedKey};

        let mut app = app();
        select(&mut app.state, 2, false);
        select(&mut app.state, 3, true);
        track_mut(&mut app.state, 4).unwrap().name = Some("Later".into());
        track_mut(&mut app.state, 2).unwrap().routes = vec![0, 4];
        let plugin = os_model::PluginRef { format: "clap".into(), name: "Comp".into(), ..Default::default() };
        let state = os_flp::wrapper::set_input_port(&os_flp::wrapper::encode(None, &plugin), 1, 4).unwrap();
        track_mut(&mut app.state, 0).unwrap().slots[0] = Some(os_model::SlotPlugin {
            id: os_model::Id::NONE, name: os_flp::wrapper::WRAPPER.into(), state,
        });
        let before = app.state.project.clone();
        let menu = default_track_menu(&app.state, 3, 0., 0.);
        let item = menu.items.iter().find(|item| item.label == "Insert Multiple Tracks").unwrap();
        assert!(menu.items.iter().any(|item| item.cmd == Cmd::Mixer(MCmd::Rename(3))));
        crate::settings_file::set_flag(INSERT_MULTIPLE_VISIBILITY, false);
        assert!(!default_track_menu(&app.state, 3, 0., 0.).items.iter().any(|item| item.cmd == Cmd::Mixer(MCmd::InsertMultiple(3))));
        crate::settings_file::set_flag(INSERT_MULTIPLE_VISIBILITY, true);

        crate::playlist::run(&mut app, item.cmd.clone());
        app.dialog_key(&Key::Character("0".into()), false, false);
        app.dialog_key(&Key::Named(NamedKey::Enter), false, false);
        assert!(app.modal_open());
        assert_eq!(app.state.project, before);
        app.dialog_click(DHit::Cancel);
        assert!(!app.modal_open());
        assert_eq!(app.state.project, before);

        run(&mut app, MCmd::InsertMultiple(3));
        app.dialog_key(&Key::Character("3".into()), false, false);
        assert!(matches!(app.state.dialogs.last().map(|m| &m.body), Some(Body::MixerInsert(f)) if f.count() == Some(3)));
        app.dialog_click(DHit::Accept);
        assert!(!app.modal_open());
        assert_eq!(inserts(&app.state), 19);
        assert_eq!(selected(&app.state), vec![4, 5, 6]);
        assert_eq!(name(&app.state, 7), "Later");
        assert_eq!(app.state.project.channels[3].mixer_track, 7);
        assert_eq!(track(&app.state, 2).unwrap().routes, vec![0, 7]);
        assert_eq!(crate::project_plugins::slot_ports(&app.state.project, 0, 0), (0, 7));
        assert_eq!(history::undo(&mut app.state).as_deref(), Some("Insert mixer tracks"));
        assert_eq!(app.state.project, before);
        assert_eq!(selected(&app.state), vec![3, 2]);
        assert_eq!(history::redo(&mut app.state).as_deref(), Some("Insert mixer tracks"));
        assert_eq!(selected(&app.state), vec![4, 5, 6]);
        assert_eq!(name(&app.state, 7), "Later");
    }

    #[test]
    fn mixer_reset_confirmation_clears_selected_effects_and_can_be_undone() {
        use crate::dialog::DHit;
        use crate::messages::{self, RESET_MIXER_TRACKS};

        let mut app = app();
        messages::set(&RESET_MIXER_TRACKS, true);
        select(&mut app.state, 1, false);
        select(&mut app.state, 2, true);
        for n in 1..=3 {
            let track = track_mut(&mut app.state, n).unwrap();
            track.name = Some(format!("Track {n}"));
            track.pan = Some(0.25);
            track.slots[22] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: "Imported Effect".into(), state: vec![1, n as u8] });
            app.state.mixer.slot_names.insert((n, 22), format!("Effect {n}"));
        }
        let before = app.state.project.clone();
        run(&mut app, MCmd::Reset(2));
        app.dialog_click(DHit::Remember);
        app.dialog_click(DHit::Button(1));
        assert!(messages::on(&RESET_MIXER_TRACKS));
        assert_eq!(app.state.project, before);

        run(&mut app, MCmd::Reset(2));
        app.dialog_click(DHit::Remember);
        app.dialog_click(DHit::Button(0));
        assert!(!messages::on(&RESET_MIXER_TRACKS));
        for n in [1, 2] {
            let track = track(&app.state, n).unwrap();
            assert!(track.name.is_none() && track.slots.iter().all(Option::is_none));
            assert_eq!(track.pan, Some(0.0));
            assert!(!app.state.mixer.slot_names.contains_key(&(n, 22)));
        }
        assert_eq!(selected(&app.state), vec![2, 1]);
        assert_eq!(track(&app.state, 3).unwrap(), &before.mixer[3]);
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Reset Mixer tracks to default"));
        assert_eq!(app.state.project, before);
        assert_eq!(app.state.mixer.slot_names[&(2, 22)], "Effect 2");
        crate::history::redo(&mut app.state).unwrap();
        assert!(track(&app.state, 2).unwrap().slots[22].is_none());

        run(&mut app, MCmd::Reset(3));
        assert!(!app.modal_open());
        assert!(track(&app.state, 3).unwrap().slots[22].is_none());
        messages::set(&RESET_MIXER_TRACKS, true);
    }

    /// Auto select linked modules (spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and
    /// Startup project"): a plugin window selects its channel's insert (scrolled into view) or its slot's track.
    #[test]
    fn plugin_windows_select_their_mixer_track() {
        use crate::app::{Scroll, Win};
        let mut a = app();
        assert!(crate::prefs::check(&crate::prefs::AUTO_SELECT_LINKED), "on by default");
        // Instrument plugins still follow Auto select linked modules.
        for c in &mut a.state.project.channels {c.kind=os_model::ChannelKind::Plugin;}
        // Snare (channel 3) is on Insert 4, as in the test FL was checked with.
        select(&mut a.state, 2, true);
        a.select_window_track(3);
        assert_eq!((a.state.selected_mixer, a.state.mixer.sel.clone()), (4, vec![]), "as a plain click on the insert");
        a.state.project.channels[0].mixer_track = 0;
        a.select_window_track(0);
        assert_eq!(a.state.selected_mixer, 0, "a channel on the master selects the master");
        a.select_window_track(crate::plugins::fx_key(5, 2));
        assert_eq!(a.state.selected_mixer, 5, "an effect selects its slot's track");
        a.state.project.channels[1].mixer_track = 40;
        a.select_window_track(1);
        assert_eq!(a.state.selected_mixer, 5, "no such track: nothing changes");
        // Scrolled into the mixer's view.
        let Ok(mut c) = os_ui::Canvas::new(1920, 1080, 1.0) else { return };
        let ws = &mut a.state.wins[Win::Mixer.slot().unwrap()];
        (ws.maxed, ws.rect) = (false, os_ui::Rect::new(100.0, 100.0, 560.0, 400.0));
        a.state.z = vec![Win::Mixer];
        a.paint(&mut c, None);
        let view = a.bar(Scroll::MixerX).expect("mixer scroll bar").view;
        let w = crate::views::mixer::STRIP_W;
        assert!(view < 16.0 * w, "the mixer shows part of the inserts");
        a.state.project.channels[4].mixer_track = 16;
        a.select_window_track(4);
        assert_eq!(a.state.selected_mixer, 16);
        assert!((a.state.mixer_scroll + view - 16.0 * w).abs() < 0.5, "Bus 16 at the right edge: {}", a.state.mixer_scroll);
        a.select_window_track(2);
        assert_eq!((a.state.selected_mixer, a.state.mixer_scroll), (3, 2.0 * w), "Bus 3 at the left edge");
        a.select_window_track(0);
        assert_eq!((a.state.selected_mixer, a.state.mixer_scroll), (0, 2.0 * w), "the master does not scroll");
        // Off: the selection is left alone.
        crate::prefs::set_check(&crate::prefs::AUTO_SELECT_LINKED, false);
        a.select_window_track(3);
        assert_eq!(a.state.selected_mixer, 0);
    }

    #[test]
    fn sample_import_and_settings_preserve_mixer_navigation() {
        let mut a=app();
        crate::prefs::set_check(&crate::prefs::AUTO_SELECT_LINKED,true);
        let path=std::env::temp_dir().join(format!("lemon-sample-routing-{}.wav",std::process::id()));
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(),48000,&[0.1;960]).unwrap();
        a.state.selected_mixer=12;
        a.state.mixer_scroll=800.;
        let before=a.state.project.channels.len();
        crate::playlist::add_audio_clip(&mut a.state,&path.to_string_lossy(),0,0).unwrap();
        assert_eq!(a.state.project.channels[before].mixer_track,0);
        for kind in [os_model::ChannelKind::AudioClip,os_model::ChannelKind::Sampler] {
            a.state.project.channels[before].kind=kind;
            for route in [0,2,15] {
                a.state.project.channels[before].mixer_track=route;
                a.select_window_track(before);
                assert_eq!((a.state.selected_mixer,a.state.mixer_scroll),(12,800.));
                assert_eq!(a.state.project.channels[before].mixer_track,route);
            }
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn routing() {
        let mut a = app();
        select(&mut a.state, 1, false);
        hit(&mut a, MHit::Route(5));
        assert_eq!(track(&a.state, 1).unwrap().routes, vec![0, 5]);
        assert_eq!(send(&a.state, 1, 5), Some(0.8));
        a.ctrl = true;
        hit(&mut a, MHit::Route(6));
        a.ctrl = false;
        assert_eq!(track(&a.state, 1).unwrap().routes, vec![6], "route only");
        a.shift = true;
        hit(&mut a, MHit::Route(7));
        a.shift = false;
        assert_eq!(send(&a.state, 1, 7), Some(0.0), "sidechain");
        hit(&mut a, MHit::Unroute(7));
        assert_eq!(send(&a.state, 1, 7), None);
        assert!(receives(&a.state, 6));
        // 6 -> 1 would loop.
        select(&mut a.state, 6, false);
        assert!(hit(&mut a, MHit::Route(1)).is_some_and(|m| m.contains("loop")));
        assert!(!track(&a.state, 6).unwrap().routes.contains(&1));
        assert_eq!(level_text("Volume", 0.8), "Volume: 100%  0.0dB  1.00");
        assert_eq!(level_text("To Bus 11", 0.0), "To Bus 11: 0%  -INFdB  0.00");
    }

    #[test]
    fn undoing_a_track_delete_puts_back_its_slots_colours_and_icons() {
        use crate::playlist::IconOwner;
        let mut a = app();
        let red = Rgb { r: 200, g: 0, b: 0 };
        a.state.mixer.slot_colors.insert((3, 0), red);
        a.state.playlist.icons.insert(IconOwner::Track(3), crate::icons::Icon::Play);
        run(&mut a, MCmd::Delete(2));
        assert_eq!(a.state.mixer.slot_colors.get(&(2, 0)), Some(&red), "the colour follows its track left");
        crate::history::undo(&mut a.state);
        assert_eq!(a.state.mixer.slot_colors.get(&(3, 0)), Some(&red));
        assert_eq!(a.state.mixer.slot_colors.get(&(2, 0)), None);
        assert_eq!(a.state.playlist.icons.get(&IconOwner::Track(3)), Some(&crate::icons::Icon::Play));
        assert_eq!(a.state.playlist.icons.get(&IconOwner::Track(2)), None);
    }

    #[test]
    fn add_move_delete_tracks() {
        let mut a = app();
        let len = a.state.project.mixer.len();
        hit(&mut a, MHit::Add);
        assert_eq!(a.state.project.mixer.len(), len + 1);
        assert_eq!(a.state.selected_mixer, 17);
        track_mut(&mut a.state, 2).unwrap().name = Some("Two".into());
        a.state.project.channels[0].mixer_track = 2;
        run(&mut a, MCmd::MoveRight(2));
        assert_eq!(name(&a.state, 3), "Two");
        assert_eq!(a.state.project.channels[0].mixer_track, 3, "channels follow their track");
        run(&mut a, MCmd::Delete(1));
        assert_eq!(name(&a.state, 2), "Two", "later tracks move left");
        assert_eq!(a.state.project.channels[0].mixer_track, 2);
        assert_eq!(a.state.project.mixer.len(), len + 1, "a fresh track fills the end");
        run(&mut a, MCmd::InsertOne(2));
        assert_eq!(name(&a.state, 3), "Two");
        assert!(a.state.project.mixer.iter().enumerate().all(|(i, m)| usize::from(m.index) == i), "indices stay in order");
    }

    #[test]
    fn slot_commands_without_plugins() {
        let mut a = app();
        a.plugins.effects = vec![crate::plugin_db::fake("Test FX", os_host::Kind::Effect)];
        select(&mut a.state, 2, false);
        run(&mut a, MCmd::AddEffect(0, 0));
        assert_eq!(slot_name(&a.state, 2, 0).as_deref(), Some("Test FX"));
        run(&mut a, MCmd::SlotMove(0, 1));
        assert_eq!(slot_name(&a.state, 2, 1).as_deref(), Some("Test FX"));
        hit(&mut a, MHit::SlotLed(1));
        assert!(!track(&a.state, 2).unwrap().slot_on[1]);
        run(&mut a, MCmd::SlotDelete(1));
        assert_eq!(slot_name(&a.state, 2, 1), None);
        assert!(a.state.mixer.pending.iter().any(|r| matches!(r, FxReq::Create { track: 2, slot: 0, index: 0, .. })));
    }

    /// spec: audio/automation.md "Targets follow moves": an automation clip, a recorded pattern event, an initial value,
    /// a controller link (and its controller in a slot) and the remote control links on a slot's or a track's settings
    /// follow the slot moved, the track moved, tracks inserted before it and a track deleted before it; the undo of each
    /// puts them back, and redo moves them again. A deleted track's targets go.
    #[test]
    fn automation_follows_moved_slots_and_tracks() {
        use crate::remote::Link;
        use crate::typein::Target as T;
        use os_model::target::{self, MIXER_PAN, MIXER_VOLUME, SLOT_MIX};
        let mut a = app();
        a.plugins.effects = vec![crate::plugin_db::fake("Test FX", os_host::Kind::Effect)];
        select(&mut a.state, 3, false);
        run(&mut a, MCmd::AddEffect(0, 0));
        crate::playlist::automation_channel(&mut a.state, target::slot_param(3, 0, 5), "FX", Vec::new());
        let p = &mut a.state.project;
        p.automations.last_mut().unwrap().targets.push(target::mixer(4, MIXER_VOLUME));
        p.patterns[0].controls.push(os_model::ControlPoint { position: 0, kind: target::send(4, 5), value: 0, id: Default::default() });
        p.init_controls.push(os_model::InitControl { head: 0, target: target::slot(3, 0, SLOT_MIX), value: 1 });
        p.controller_links.push(os_model::ControllerLink::new(0x7000 + 3 * 64 + 1, 0, target::mixer(4, MIXER_PAN)));
        crate::remote::set_links(&[
            Link::new(0, 20, T::Param(crate::plugins::fx_key(3, 0), 5)),
            Link::new(0, 21, T::Fader(4)),
            Link::new(0, 22, T::Knob(KnobId::SlotMix(3, 1))),
            Link::new(0, 23, T::Knob(KnobId::Send(4, 5))),
        ]);
        a.state.history.reset();
        // (clip targets, pattern event, initial value, controller link's source and target, remote links' targets)
        type Places = (Vec<u32>, Vec<u32>, Vec<u32>, Vec<(u16, u32)>, Vec<T>);
        let places = |a: &App| -> Places {
            let p = &a.state.project;
            (
                p.automations.last().unwrap().targets.clone(),
                p.patterns[0].controls.iter().map(|c| c.kind).collect(),
                p.init_controls.iter().map(|c| c.target).collect(),
                p.controller_links.iter().map(|l| (l.source(), l.target())).collect(),
                crate::remote::links().iter().map(|l| l.target).collect(),
            )
        };
        // Where everything is with tracks 3 and 4 (and 5, the send's destination) at `t3`, `t4`, `t5`, and track 3's
        // slots 0 and 1 at `k0`, `k1`.
        let at = |t3: u16, t4: u16, t5: u16, k0: u8, k1: u8| -> Places {
            (
                vec![target::slot_param(t3, k0, 5), target::mixer(t4, MIXER_VOLUME)],
                vec![target::send(t4, t5)],
                vec![target::slot(t3, k0, SLOT_MIX)],
                vec![(0x7000 + t3 * 64 + u16::from(k1), target::mixer(t4, MIXER_PAN))],
                vec![T::Param(crate::plugins::fx_key(t3, k0), 5), T::Fader(t4), T::Knob(KnobId::SlotMix(t3, k1)), T::Knob(KnobId::Send(t4, t5))],
            )
        };
        let start = at(3, 4, 5, 0, 1);
        assert_eq!(places(&a), start);

        // Move effect: slots 0 and 1 of track 3 swap.
        run(&mut a, MCmd::SlotMove(0, 1));
        assert_eq!(slot_name(&a.state, 3, 1).as_deref(), Some("Test FX"));
        assert_eq!(places(&a), at(3, 4, 5, 1, 0));
        crate::history::undo(&mut a.state);
        assert_eq!(places(&a), start, "undo puts them back");
        crate::history::redo(&mut a.state);
        assert_eq!(places(&a), at(3, 4, 5, 1, 0), "redo moves them again");
        crate::history::undo(&mut a.state);

        // Move right: tracks 3 and 4 swap.
        run(&mut a, MCmd::MoveRight(3));
        assert_eq!(places(&a), at(4, 3, 5, 0, 1));
        crate::history::undo(&mut a.state);
        assert_eq!(places(&a), start);

        // Insert multiple... before track 2: three tracks, one step.
        insert_many(&mut a.state, 2, "3");
        assert_eq!(places(&a), at(6, 7, 8, 0, 1));
        crate::history::undo(&mut a.state);
        assert_eq!(places(&a), start, "one step puts back three moves");

        // Delete track 2: the later ones move one left.
        run(&mut a, MCmd::Delete(2));
        assert_eq!(places(&a), at(2, 3, 4, 0, 1));
        crate::history::undo(&mut a.state);
        assert_eq!(places(&a), start);

        // Delete track 4: its targets go; the clip stays with track 3's.
        run(&mut a, MCmd::Delete(4));
        let (clip, events, init, ctl, links) = places(&a);
        assert_eq!(clip, [target::slot_param(3, 0, 5)]);
        assert_eq!((events, init, ctl), (vec![], vec![target::slot(3, 0, SLOT_MIX)], vec![]));
        assert_eq!(links, [T::Param(crate::plugins::fx_key(3, 0), 5), T::Knob(KnobId::SlotMix(3, 1))]);
        crate::history::undo(&mut a.state);
        let (clip, events, init, ctl, _) = places(&a);
        assert_eq!((clip, events, init, ctl), (start.0, start.1, start.2, start.3), "the project's come back");
        crate::remote::set_links(&[]);
    }

    /// spec: audio/sidechain.md "Hosted plugins' input buses": Sidechain input ▸ lists None and the tracks routed into
    /// the track, in track order, and writes the pick into the slot's wrapper state as FL does; an effect that is not
    /// a wrapped plugin says so.
    #[test]
    fn reorder_preserves_sidechain_source_and_automation() {
        use os_flp::wrapper;
        let mut a=app();
        track_mut(&mut a.state,2).unwrap().routes=vec![5];track_mut(&mut a.state,3).unwrap().routes=vec![5];
        let reference=os_model::PluginRef{format:"clap".into(),name:"Comp".into(),path:"Comp.clap".into(),..Default::default()};
        let state=wrapper::set_input_port(&wrapper::encode(None,&reference),1,1).unwrap();
        track_mut(&mut a.state,5).unwrap().slots[0]=Some(os_model::SlotPlugin{id:os_model::Id::NONE,name:wrapper::WRAPPER.into(),state});
        a.state.project.init_controls.push(os_model::InitControl{target:os_model::target::mixer(2,os_model::target::MIXER_VOLUME),value:123,head:Default::default()});
        reorder(&mut a.state,2,4,true);
        assert_eq!(inputs(&a.state,5),[2,4]);
        assert_eq!(crate::project_plugins::slot_ports(&a.state.project,5,0),(0,2));
        assert_eq!(a.state.project.init_controls.last().unwrap().target,os_model::target::mixer(4,os_model::target::MIXER_VOLUME));
        crate::history::undo(&mut a.state);
        assert_eq!(crate::project_plugins::slot_ports(&a.state.project,5,0),(0,1));
    }

    #[test]
    fn sidechain_input_submenu() {
        use os_flp::wrapper;
        let mut a = app();
        select(&mut a.state, 1, false);
        track_mut(&mut a.state, 3).unwrap().routes = vec![1];
        track_mut(&mut a.state, 2).unwrap().routes = vec![1, 0];
        track_mut(&mut a.state, 2).unwrap().name = Some("Kick".into());
        assert_eq!(inputs(&a.state, 1), [2, 3]);
        let plugin = os_model::PluginRef { format: "clap".into(), name: "Comp".into(), path: "C:/Comp.clap".into(), ..Default::default() };
        track_mut(&mut a.state, 1).unwrap().slots[0] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: wrapper::WRAPPER.into(), state: wrapper::encode(None, &plugin) });
        let labels = |a: &App| sidechain_items(&a.state, 1, 0).iter().map(|i| (i.label.to_string(), i.mark == Mark::Radio(true))).collect::<Vec<_>>();
        assert_eq!(labels(&a), [("None".into(), true), ("1. Kick".into(), false), ("2. Bus 3".into(), false)]);
        select(&mut a.state, 2, false);
        assert_eq!(run(&mut a, MCmd::SlotSidechain(1, 0, 2)), None);
        let state = |a: &App| track(&a.state, 1).unwrap().slots[0].as_ref().unwrap().state.clone();
        assert_eq!(wrapper::input_ports(&state(&a)), [0, 2]);
        assert_eq!(wrapper::decode(&state(&a)), Some(plugin));
        assert_eq!(labels(&a)[2].1, true);
        assert_eq!(crate::project_plugins::slot_ports(&a.state.project, 1, 0), (0, 2));
        #[cfg(plugin_windows)]
        {
            let key = crate::plugins::fx_key(1, 0);
            let source = |a: &App| fx_info(&a.state.project, &a.state.mixer, key).unwrap().sidechain;
            assert_eq!(source(&a).as_deref(), Some("2. Bus 3"));
            track_mut(&mut a.state, 3).unwrap().name = Some("Kick Key".into());
            assert_eq!(source(&a).as_deref(), Some("2. Kick Key"));
            crate::workspace_visibility::toggle(SIDECHAIN_SOURCE_VISIBILITY);
            assert_eq!(source(&a), None);
            assert_eq!(crate::project_plugins::slot_ports(&a.state.project, 1, 0), (0, 2));
            crate::workspace_visibility::toggle(SIDECHAIN_SOURCE_VISIBILITY);
        }
        track_mut(&mut a.state, 1).unwrap().slots[1] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: "Fruity Limiter".into(), state: vec![] });
        assert!(run(&mut a, MCmd::SlotSidechain(1, 1, 1)).is_some());
    }

    // spec: ui/mixer-track-commands.md §1
    #[test]
    fn route_to_free_track() {
        let mut a = app();
        // Kick 1, Clap 2, Hat 3, Snare 4, Pluck 5; Snare joins Kick on 1, Pluck uses the master.
        a.state.project.channels[3].mixer_track = 1;
        a.state.project.channels[4].mixer_track = 0;
        a.state.project.channels[2].color = Some(Rgb::new(10, 20, 30));
        crate::rack::run(&mut a, crate::rack::RCmd::AssignFree(2));
        assert_eq!(a.state.project.channels[2].mixer_track, 3, "alone on its track: stays");
        assert_eq!(name(&a.state, 3), "Hat");
        assert_eq!(track(&a.state, 3).unwrap().color, Some(Rgb::new(10, 20, 30)));
        assert_eq!(a.state.selected_mixer, 3);
        crate::rack::run(&mut a, crate::rack::RCmd::AssignFree(3));
        assert_eq!(a.state.project.channels[3].mixer_track, 4, "shared: the lowest free insert");
        assert_eq!(name(&a.state, 4), "Snare");
        crate::rack::run(&mut a, crate::rack::RCmd::AssignFree(4));
        assert_eq!(a.state.project.channels[4].mixer_track, 5, "on the master: a free insert");
        assert_eq!(a.state.selected_mixer, 5);
        // No free insert left: a new track at the end.
        for (i, c) in a.state.project.channels.iter_mut().enumerate() {
            c.mixer_track = if i == 0 { 1 } else { 1 + i as u16 };
        }
        // Channels on every insert, one more sharing Insert 1.
        let more: Vec<_> = (6..=16).chain([1]).map(|t| os_model::Channel { mixer_track: t, ..a.state.project.channels[0].clone() }).collect();
        a.state.project.channels.extend(more);
        let len = a.state.project.mixer.len();
        crate::rack::run(&mut a, crate::rack::RCmd::AssignFree(16));
        assert_eq!(a.state.project.mixer.len(), len + 1);
        assert_eq!(a.state.project.channels[16].mixer_track, 17);
    }

    // spec: ui/mixer-track-commands.md §2
    #[test]
    fn channel_routing() {
        let mut a = app();
        a.state.rack.sel = [0, 2].into_iter().collect();
        run(&mut a, MCmd::RouteChannels { dst: 14, spread: false });
        assert_eq!(a.state.project.channels[0].mixer_track, 14);
        assert_eq!(a.state.project.channels[2].mixer_track, 14);
        assert_eq!(name(&a.state, 14), "Kick", "named after the first channel");
        assert_eq!(name(&a.state, 3), "Bus 3", "the track left keeps its name");
        assert_eq!(a.state.selected_mixer, 14);
        a.state.rack.sel = [1, 3, 4].into_iter().collect();
        run(&mut a, MCmd::RouteChannels { dst: 15, spread: true });
        let tracks: Vec<u16> = a.state.project.channels.iter().map(|c| c.mixer_track).collect();
        assert_eq!(tracks, vec![14, 15, 14, 16, 5], "past the last insert the channel stays");
        assert_eq!((name(&a.state, 15), name(&a.state, 16)), ("Clap".to_string(), "Snare".to_string()));
        // Nothing selected in the rack: the piano roll's channel.
        a.state.rack.sel.clear();
        a.state.selected_channel = 4;
        run(&mut a, MCmd::RouteChannels { dst: 7, spread: false });
        assert_eq!(a.state.project.channels[4].mixer_track, 7);
    }

    // spec: ui/mixer-track-commands.md §3
    #[test]
    fn select_by_routing() {
        let mut a = app();
        a.state.project.channels[3].mixer_track = 2;
        run(&mut a, MCmd::SelectChannels(2));
        assert_eq!(a.state.rack.sel.iter().copied().collect::<Vec<_>>(), vec![1, 3]);
        track_mut(&mut a.state, 5).unwrap().routes = vec![3];
        track_mut(&mut a.state, 6).unwrap().routes = vec![3];
        run(&mut a, MCmd::SelectSources(3));
        assert_eq!(a.state.mixer.sel, vec![5, 6]);
        assert_eq!(a.state.selected_mixer, 5);
        run(&mut a, MCmd::SelectDest(15));
        assert_eq!(a.state.mixer.sel, vec![0]);
        assert!(run(&mut a, MCmd::SelectSources(9)).is_some_and(|m| m.contains("No tracks")));
        run(&mut a, MCmd::SelectAll);
        assert_eq!(a.state.mixer.sel, (0..=16).collect::<Vec<u16>>());
    }

    // spec: ui/mixer-track-commands.md §4, §6
    #[test]
    fn mixer_hardware_output_menu_and_history() {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.project.arrangements.push(os_flp::project::default_arrangement());
        let track_id = 1;
        let device = "ASIO: Synthetic 6-channel interface".to_owned();
        let menu = hardware_output_menu(&app.state, track_id, (0., 0.), Some((device.clone(), 4)));
        assert_eq!(menu.items.iter().filter(|item| matches!(item.cmd, Cmd::Mixer(MCmd::HardwareOutput(_, Some(_))))).count(), 2);
        let target = os_model::HardwareOutput { device, first: 4 };
        let routes = track(&app.state, track_id).unwrap().routes.clone();
        set_hardware_output(&mut app.state, track_id, Some(target.clone()));
        assert_eq!(track(&app.state, track_id).unwrap().hardware_output, Some(target.clone()));
        let bytes = os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
        let mut file = os_flp::FlpFile::parse(&bytes).unwrap();
        let loaded = os_flp::project::load(&file).unwrap();
        assert_eq!(loaded.mixer.iter().find(|track| track.index == track_id).unwrap().hardware_output, Some(target.clone()));
        assert!(crate::history::undo(&mut app.state).is_some());
        assert_eq!(track(&app.state, track_id).unwrap().hardware_output, None);
        os_flp::project::apply(&app.state.project, &mut file).unwrap();
        assert!(os_flp::project::load(&file).unwrap().mixer[track_id as usize].hardware_output.is_none());
        assert!(crate::history::redo(&mut app.state).is_some());
        let track = track(&app.state, track_id).unwrap();
        assert_eq!(track.hardware_output, Some(target));
        assert_eq!(track.routes, routes);
    }

    #[test]
    fn trim_unused_tracks() {
        let mut a = app();
        a.state.project.channels[3].mixer_track = 5;
        a.state.project.channels[4].mixer_track = 9;
        track_mut(&mut a.state, 9).unwrap().name = Some("Nine".into());
        // 12 holds an effect, 11 feeds nothing but 9 sends to 13.
        track_mut(&mut a.state, 12).unwrap().slots[0] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: "FX".into(), state: Vec::new() });
        track_mut(&mut a.state, 9).unwrap().routes = vec![13];
        assert_eq!(trim_list(&a.state, false), vec![4, 6, 7, 8, 10, 11, 14, 15, 16]);
        assert_eq!(trim_list(&a.state, true), vec![4, 6, 7, 8, 10, 11, 12, 14, 15, 16]);
        let len = a.state.project.mixer.len();
        run(&mut a, MCmd::Trim { non_empty: true });
        assert_eq!(a.state.project.mixer.len(), len - 10);
        assert!(a.state.project.mixer.iter().enumerate().all(|(i, m)| usize::from(m.index) == i));
        let tracks: Vec<u16> = a.state.project.channels.iter().map(|c| c.mixer_track).collect();
        assert_eq!(tracks, vec![1, 2, 3, 4, 5]);
        assert_eq!(name(&a.state, 5), "Nine");
        assert_eq!(track(&a.state, 5).unwrap().routes, vec![6], "its send follows 13 to 6");
        assert!(a.state.project.mixer.last().unwrap().routes.is_empty(), "the hidden last track stays");
        assert!(trim_list(&a.state, true).is_empty());
        // Nothing uses any insert: all can be removed.
        for c in a.state.project.channels.iter_mut() {
            c.mixer_track = 0;
        }
        track_mut(&mut a.state, 5).unwrap().routes = vec![0];
        assert_eq!(trim_list(&a.state, true), vec![1, 2, 3, 4, 5, 6]);
    }

    // spec: ui/mixer-track-commands.md §5
    #[test]
    fn solo_preserves_other_locked_track_configuration() {
        let mut a = app();
        track_mut(&mut a.state, 1).unwrap().edit_locked = true;
        let original = track(&a.state, 1).unwrap().clone();
        run(&mut a, MCmd::Solo(3));
        assert_eq!(track(&a.state, 1), Some(&original));
        assert!(!crate::rack::play_project(&a.state).mixer.iter().find(|m|m.index==1).unwrap().enabled);
        assert!(audible(&a.state, 3));
        run(&mut a, MCmd::Solo(3));
        assert_eq!(track(&a.state, 1), Some(&original));
        assert!(audible(&a.state, 1));
    }

    #[test]
    fn full_mixer_size_presets_keep_controls_centered_and_data_intact() {
        use crate::app::{Action, Win};
        let mut a = app();
        a.state.startup_layout_pending = false;
        a.state.z = vec![Win::Mixer];
        a.state.show_browser = false;
        track_mut(&mut a.state, 1).unwrap().channel_layout = 1;
        let project = a.state.project.clone();
        for (finish,vintage) in [(os_theme::appearance::Mixer::Original,false), (os_theme::appearance::Mixer::CleanModern,false), (os_theme::appearance::Mixer::Analog,false), (os_theme::appearance::Mixer::Theme,false), (os_theme::appearance::Mixer::Original,true)] {
        a.state.vintage_2005=vintage;
        a.state.mixer.vintage_layout=WIDE;
        a.theme.colors.appearance.mixer=Some(finish);
        for (index, &(label, width, _)) in FULL_SIZES.iter().enumerate() {
            run(&mut a, MCmd::FullSize(index as u8));
            assert_eq!(MixerUi::default().full_size, index as u8);
            assert_eq!(crate::views::mixer::strip_width(&a.state), width);
            assert_eq!(a.state.project, project);
            let menu = layout_menu(&a.state, 0., 0.);
            assert!(menu.items.iter().any(|item| item.cmd == crate::playlist::Cmd::Mixer(MCmd::FullSize(index as u8))));
            for height in [650, 950] {
                a.state.wins[Win::Mixer.slot().unwrap()] = crate::app::WinState { rect: os_ui::Rect::new(0.,83.,1280.,height as f32-83.),maxed:false,mini:false };
                let dpi=if height==950 {1.25}else{1.};
                let mut canvas = os_ui::Canvas::new((1280.*dpi) as u32,(height as f32*dpi) as u32,dpi).unwrap();
                a.paint(&mut canvas,None);
                let strip = a.hits.iter().find(|h|h.action==Action::Mix(MHit::Strip(1))).unwrap().rect;
                assert!((strip.w-width).abs()<0.01);
                let knobs:Vec<_> = a.hits.iter().filter(|h|h.rect.x>=strip.x && h.rect.x<strip.right()).filter(|h|matches!(h.action,Action::Knob(crate::knobs::KnobId::Strip(1,_) | crate::knobs::KnobId::Eq(1,_,_) | crate::knobs::KnobId::MixPan(1) | crate::knobs::KnobId::MixSep(1)))).collect();
                assert!(knobs.len()>=11,"native strip controls remain available");
                for (i, knob) in knobs.iter().enumerate() {
                    assert!(knob.rect.x>=strip.x && knob.rect.right()<=strip.right(),"{label}: {:?}",knob.rect);
                    for other in &knobs[i+1..] {
                        assert!(knob.rect.intersect(&other.rect).is_empty(),"{label}: overlapping knobs {:?} {:?}",knob.action,other.action);
                    }
                }
                assert!(a.hits.iter().any(|h|h.action==Action::Mix(MHit::Layout)));
                if let Some(dir)=std::env::var_os("OS_SHOT_DIR") {
                    canvas.pixmap.save_png(std::path::PathBuf::from(dir).join(format!("full-{finish:?}-{vintage}-{index}-{height}.png"))).unwrap();
                }
            }
        }
        }
        a.state.vintage_2005=false;
        a.state.wins[Win::Mixer.slot().unwrap()].rect=os_ui::Rect::new(0.,83.,640.,650.-83.);
        let mut narrow=os_ui::Canvas::new(800,700,1.).unwrap();
        a.paint(&mut narrow,None);
        let picker=a.hits.iter().find(|h|h.action==Action::Mix(MHit::Layout)).unwrap().rect;
        for hit in &a.hits {
            if matches!(hit.action,Action::Mix(MHit::AttachPlaylist | MHit::MixAssistant | MHit::View(_))) {
                assert!(picker.intersect(&hit.rect).is_empty(),"size selector overlaps toolbar");
            }
        }
        a.state.wins[Win::Mixer.slot().unwrap()].rect=os_ui::Rect::new(0.,83.,1280.,950.-83.);
        run(&mut a,MCmd::Layout(TRADITIONAL+3));
        assert!(traditional(&a.state));
        run(&mut a,MCmd::Layout(WIDE));
        assert_eq!(a.state.mixer.full_size,6);
        crate::workspace_visibility::toggle(FULL_SIZE_VISIBILITY);
        let mut canvas=os_ui::Canvas::new(1280,950,1.).unwrap();
        a.paint(&mut canvas,None);
        assert!(!a.hits.iter().any(|h|h.action==Action::Mix(MHit::Layout)));
        assert_eq!(a.state.project,project);
    }

    #[test]
    fn solo_and_alt_solo() {
        let mut a = app();
        track_mut(&mut a.state, 5).unwrap().routes = vec![3];
        let on = |a: &App| a.state.project.mixer.iter().filter(|m| m.enabled).map(|m| m.index).collect::<Vec<_>>();
        run(&mut a, MCmd::Solo(3));
        assert_eq!(on(&a), vec![0, 3], "Solo mutes the track sending into 3");
        run(&mut a, MCmd::Solo(3));
        assert_eq!(on(&a).len(), a.state.project.mixer.len());
        run(&mut a, MCmd::AltSolo(3));
        assert_eq!(on(&a), vec![0, 3, 5]);
        run(&mut a, MCmd::AltSolo(3));
        assert_eq!(on(&a).len(), a.state.project.mixer.len());
        run(&mut a, MCmd::Solo(5));
        assert_eq!(on(&a), vec![0, 3, 5], "Solo keeps where 5 sends");
    }

    /// The container window follows its slot when its track moves, and so does the palette picking for it.
    #[test]
    fn the_container_window_follows_its_track() {
        let mut a = app();
        a.state.container.at = (3, 1);
        a.state.raise(crate::app::Win::Container);
        a.state.palette.track = Some(3);
        a.state.raise(crate::app::Win::PluginPalette);
        run(&mut a, MCmd::MoveLeft(3));
        assert_eq!((a.state.container.at, a.state.palette.track), ((2, 1), Some(2)));
        assert!(a.state.shown(crate::app::Win::Container) && a.state.shown(crate::app::Win::PluginPalette));
    }

    /// "Most recent" follows its effect's parameter when the effect's track moves.
    #[test]
    fn the_most_recent_parameter_follows_its_track() {
        use crate::params::Tweak;
        let mut a = app();
        a.state.params.last = vec![Tweak::Plugin { key: crate::plugins::fx_key(3, 1), index: 2 }];
        run(&mut a, MCmd::MoveLeft(3));
        a.mixer_requests();
        assert_eq!(a.state.params.last, vec![Tweak::Plugin { key: crate::plugins::fx_key(2, 1), index: 2 }]);
    }

    #[test]
    fn community_alt_click_mixer_led_solos_bus_with_inputs() {
        let mut a=app();track_mut(&mut a.state,5).unwrap().routes=vec![3];
        a.alt=true;hit(&mut a,MHit::Led(3));
        assert_eq!(a.state.project.mixer.iter().filter(|m|m.enabled).map(|m|m.index).collect::<Vec<_>>(),vec![0,3,5]);
        hit(&mut a,MHit::Led(3));assert!(a.state.project.mixer.iter().all(|m|m.enabled));
        a.alt=false;hit(&mut a,MHit::Led(3));assert!(!track(&a.state,3).unwrap().enabled);
        assert!(track(&a.state,5).unwrap().enabled);
    }

    #[test]
    fn mixer_keys() {
        use winit::keyboard::Key;
        let mut a = app();
        select(&mut a.state, 10, false);
        a.state.rack.sel = [1].into_iter().collect();
        assert!(key(&mut a, &Key::Character("l".into()), true, false));
        assert_eq!(a.state.project.channels[1].mixer_track, 10, "Ctrl+L");
        assert!(key(&mut a, &Key::Character("a".into()), true, false));
        assert_eq!(a.state.mixer.sel.len(), 17, "Ctrl+A");
        select(&mut a.state, 4, false);
        assert!(key(&mut a, &Key::Character("s".into()), false, true));
        assert!(!track(&a.state, 7).unwrap().enabled, "Alt+S");
        assert!(!key(&mut a, &Key::Character("q".into()), true, false));
    }

    /// Moved and deleted tracks take their effects to their new numbers through saves (spec: flp/events/mixer.md
    /// "Removing tracks"): each slot's window record (event 212), marked here in the saved file with the track it was
    /// saved on, follows its track, and the slots read back where the tracks went.
    #[test]
    fn moved_tracks_keep_their_effects_in_the_file() {
        use os_flp::{ChunkBody, FlpFile, Value};
        use os_model::SlotPlugin;
        let mut a = app();
        (a.state.file, a.state.path) = (None, None);
        let fx = |name: &str, s: u8| Some(SlotPlugin { id: os_model::Id::NONE, name: name.into(), state: vec![s; 4] });
        track_mut(&mut a.state, 2).unwrap().slots[0] = fx("Test FX", 2);
        track_mut(&mut a.state, 3).unwrap().slots[0] = fx("Test FX", 3);
        track_mut(&mut a.state, 4).unwrap().slots[1] = fx("Other FX", 4);
        let path = std::env::temp_dir().join(format!("lemon-mixer-moves-{}.flp", std::process::id()));
        let saved = |a: &mut App| {
            a.save_to(path.clone());
            assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", a.state.message);
        };
        // The mixer's slot records (after the first track record, event 236): track, slot and mark (byte 40, which
        // Lemon Studio does not read).
        let records = || {
            let file = FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap();
            let ev = file.chunks.into_iter().find_map(|c| match c.body {
                ChunkBody::Events(e) => Some(e),
                _ => None,
            });
            let ev = ev.unwrap();
            let first = ev.iter().position(|e| e.id == 236).unwrap();
            let le = |d: &[u8], at: usize| u32::from_le_bytes(d[at..at + 4].try_into().unwrap());
            ev[first..].iter().filter(|e| e.id == 212).filter_map(|e| e.data()).map(|d| (le(d, 0), le(d, 4), d[40])).collect::<Vec<_>>()
        };
        saved(&mut a);
        let mut file = FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap();
        for c in &mut file.chunks {
            if let ChunkBody::Events(ev) = &mut c.body {
                for e in ev.iter_mut().filter(|e| e.id == 212) {
                    if let Value::Var { data, .. } = &mut e.value {
                        data[40] = data[0];
                    }
                }
            }
        }
        std::fs::write(&path, file.to_bytes().unwrap()).unwrap();
        assert_eq!(records(), vec![(2, 0, 2), (3, 0, 3), (4, 1, 4)]);
        let mut a = App::new(None);
        a.open(path.clone());
        run(&mut a, MCmd::MoveRight(2));
        saved(&mut a);
        assert_eq!(records(), vec![(2, 0, 3), (3, 0, 2), (4, 1, 4)], "2 and 3 swap places with their effects");
        // Saved over again (the file holds the tracks in their new order now): deleting 2 moves the later ones left.
        run(&mut a, MCmd::Delete(2));
        saved(&mut a);
        assert_eq!(records(), vec![(2, 0, 2), (3, 1, 4)]);
        let mut opened = App::new(None);
        opened.open(path.clone());
        let _ = std::fs::remove_file(&path);
        let slots = |t: u16| track(&opened.state, t).unwrap().slots.clone();
        assert_eq!((slots(2)[0].clone(), slots(3)[1].clone()), (fx("Test FX", 2), fx("Other FX", 4)));
        assert!(slots(4).iter().all(Option::is_none));
    }

    /// Open audio editor and record: a Tesla set up as an audio logger (On play, 5 minutes, Append, slaved, armed). An
    /// empty Tesla on the track is used; one holding a sample is left alone for a new one (spec:
    /// plugins/tesla/README.md "Recording into Tesla from AQUILA").
    #[test]
    fn open_audio_editor_and_record_sets_up_a_logger() {
        use tesla::state::{from_plugin_state, plugin_state, Saved, WHEN_ON_PLAY};
        let mut a = app();
        a.plugins.effects = crate::plugins::builtin_effects();
        let logger = |b: &[u8]| from_plugin_state(b).map(|s| (s.rec.when, s.rec.max, s.rec.append, s.rec.slave, s.rec.armed));
        let want = Some((WHEN_ON_PLAY, 3, true, true, true));
        run(&mut a, MCmd::AudioEditorRecord(2));
        let Some(FxReq::Create { track: 2, slot: 0, index, state: Some(st) }) = a.state.mixer.pending.first().cloned() else {
            panic!("{:?}", a.state.mixer.pending)
        };
        assert_eq!(logger(&st), want);
        // An empty Tesla already there (hosted with its defaults) is set up in place and shown.
        a.state.mixer.pending.clear();
        a.plugins.create_effect(2, 0, index, None).unwrap();
        let key = crate::plugins::fx_key(2, 0);
        assert_eq!(logger(&a.plugins.state(key).unwrap()).map(|r| r.4), Some(false));
        run(&mut a, MCmd::AudioEditorRecord(2));
        assert_eq!(a.state.mixer.pending, vec![FxReq::Show { track: 2, slot: 0 }]);
        assert_eq!(logger(&a.plugins.state(key).unwrap()), want);
        // One holding a sample: a new Tesla in the next free slot.
        a.state.mixer.pending.clear();
        let sample = tesla::sample::Sample::from_channels(44100, vec![vec![0.5; 100]], tesla::sample::Format::Int16);
        assert!(a.plugins.set_state(key, &plugin_state(&Saved { sample, ..Saved::default() })));
        run(&mut a, MCmd::AudioEditorRecord(2));
        assert!(matches!(a.state.mixer.pending.as_slice(), [FxReq::Create { track: 2, slot: 1, state: Some(_), .. }]));
        assert_eq!(from_plugin_state(&a.plugins.state(key).unwrap()).map(|s| s.sample.frames()), Some(100), "left alone");
    }

    /// Open audio editor adds a Tesla as one step that undo takes away, as FL's adds Edison ("insert effect plugin",
    /// measured on FL 24.1.1); showing the track's Tesla again is no step.
    #[test]
    fn an_added_audio_editor_is_an_undo_step() {
        let mut a = app();
        a.plugins.effects = crate::plugins::builtin_effects();
        let steps = a.state.history.at();
        run(&mut a, MCmd::AudioEditor(2));
        assert_eq!(teslas(&a.state), [(2, 0)]);
        assert_eq!(a.state.history.at(), steps + 1);
        run(&mut a, MCmd::AudioEditor(2));
        assert_eq!(a.state.history.at(), steps + 1, "shown again: no step");
        run(&mut a, MCmd::AudioEditorRecord(3));
        assert_eq!(a.state.history.at(), steps + 2);
        crate::history::undo(&mut a.state);
        crate::history::undo(&mut a.state);
        assert!(teslas(&a.state).is_empty());
    }

    /// Remove all (audio editor) instances, in Mixer options and TOOLS > Macros: every Tesla (a project's Edison slots
    /// too) goes after a question; with none, a message (spec: plugins/tesla/README.md "Recording into Tesla from
    /// AQUILA").
    #[test]
    fn remove_all_audio_editors_asks_first() {
        let mut a = app();
        a.plugins.effects = crate::plugins::builtin_effects();
        let label = "Remove all (audio editor) instances";
        assert!(options_menu(&a.state, 0.0, 0.0).items.iter().any(|i| i.label == label && i.enabled));
        assert_eq!(run(&mut a, MCmd::RemoveTeslas).as_deref(), Some("No audio editors in the mixer"));
        a.audio_editor(0, false);
        a.audio_editor(3, false);
        track_mut(&mut a.state, 4).unwrap().slots[2] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: crate::plugins::EDISON_FILE_NAME.into(), state: Vec::new() });
        a.state.mixer.pending.clear();
        assert_eq!(run(&mut a, MCmd::RemoveTeslas), None);
        let Some(Popup { items, .. }) = a.state.playlist.popup.clone() else { panic!("no question") };
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_ref()).collect();
        assert_eq!(labels, ["Remove 3 audio editors? Their audio is lost.", "Remove", "Cancel"]);
        assert_eq!(teslas(&a.state).len(), 3, "nothing goes before the answer");
        assert_eq!(run(&mut a, MCmd::RemoveTeslasNow).as_deref(), Some("Removed 3 audio editors"));
        assert!(teslas(&a.state).is_empty());
        assert_eq!(a.state.mixer.pending.iter().filter(|r| matches!(r, FxReq::Delete { .. })).count(), 3);
        use crate::views::menus::{item_at, REMOVE_TESLAS_LABEL, TOOLS_MENU};
        let i = (0..200).find(|&i| item_at(TOOLS_MENU, i).is_some_and(|it| it.label == REMOVE_TESLAS_LABEL)).expect("in TOOLS");
        a.menu_item(TOOLS_MENU, i);
        assert_eq!(a.state.message.as_deref(), Some("No audio editors in the mixer"));
    }

    /// Insert multiple... asks how many (a box opening on 2, selected) and inserts that many fresh tracks in front of
    /// the track, one undo step; text that is not a number inserts none.
    #[test]
    fn insert_multiple_tracks() {
        let mut a = app();
        let len = a.state.project.mixer.len();
        let it = track_items(&a.state, 3).into_iter().find(|i| i.label == "Insert multiple...").unwrap();
        assert_eq!((it.enabled, it.cmd), (true, Cmd::Mixer(MCmd::InsertMultiple(3))));
        track_mut(&mut a.state, 3).unwrap().name = Some("Three".into());
        a.state.project.channels[0].mixer_track = 3;
        // AQUILA asks in the insert-tracks form (ML Studio's design) rather than an inline box.
        let steps = a.state.history.at();
        confirm_insert_tracks(&mut a, 3, 3);
        assert_eq!(a.state.project.mixer.len(), len + 3);
        // ML Studio's form inserts after the track, so it and its channels stay put.
        assert_eq!(name(&a.state, 3), "Three");
        assert_eq!(a.state.project.channels[0].mixer_track, 3, "channels keep their track");
        assert_eq!(a.state.history.at(), steps + 1, "one undo step");
        crate::history::undo(&mut a.state);
        assert_eq!((a.state.project.mixer.len(), name(&a.state, 3)), (len, "Three".to_string()));
        assert_eq!(insert_many(&mut a.state, 3, "lots").as_deref(), Some("Insert multiple: \"lots\" is not a number"));
        assert_eq!(a.state.project.mixer.len(), len);
        insert_many(&mut a.state, 1, "1000");
        assert_eq!(a.state.project.mixer.len(), len + usize::from(INSERT_MAX), "at most INSERT_MAX at once");
    }

    /// Gradient color...: greyed with one track selected; with several, their colours run from the first one's to the
    /// last one's in track order (a hue sweep when either has none), one undo step.
    #[test]
    fn gradient_color_over_the_selected_tracks() {
        let mut a = app();
        let entry = |a: &App, n: u16| track_items(&a.state, n).into_iter().find(|i| i.label == "Gradient color...").unwrap();
        select(&mut a.state, 2, false);
        assert!(!entry(&a, 2).enabled, "one track");
        select(&mut a.state, 6, true);
        select(&mut a.state, 4, true);
        assert_eq!((entry(&a, 4).enabled, entry(&a, 4).cmd), (true, Cmd::Mixer(MCmd::GradientColor)));
        assert!(!entry(&a, 9).enabled, "a track outside the selection");
        let (red, blue) = (Rgb::new(200, 0, 0), Rgb::new(0, 0, 100));
        track_mut(&mut a.state, 2).unwrap().color = Some(red);
        track_mut(&mut a.state, 6).unwrap().color = Some(blue);
        let steps = a.state.history.at();
        run(&mut a, MCmd::GradientColor);
        let col = |a: &App, n: u16| track(&a.state, n).unwrap().color;
        assert_eq!((col(&a, 2), col(&a, 4), col(&a, 6)), (Some(red), Some(Rgb::new(100, 0, 50)), Some(blue)));
        assert_eq!(col(&a, 3), None, "unselected tracks keep theirs");
        assert_eq!(a.state.history.at(), steps + 1);
        crate::history::undo(&mut a.state);
        assert_eq!(col(&a, 4), None);
    }

    /// File ▸ Save mixer track state writes the track's state under its name; Open mixer track state ▸ puts it on another
    /// track (its old effects go, its name stays) and Insert from state ▸ inserts a track from it, each one undo step.
    #[test]
    fn mixer_track_states_save_open_and_insert() {
        let _ = std::fs::remove_dir_all(crate::mixer_state::dir().unwrap());
        let mut a = app();
        let file = |a: &App, n: u16| track_items(&a.state, n).into_iter().find(|i| i.label == "File").unwrap();
        let ins = |a: &App, n: u16| track_items(&a.state, n).into_iter().find(|i| i.label == "Insert from state").unwrap();
        assert_eq!((file(&a, 2).children[0].children[0].label.as_ref(), file(&a, 2).children[0].children[0].enabled), ("(no saved states)", false));
        assert!(!ins(&a, 2).children[0].enabled);
        let balance = os_engine::effects::balance::Settings { v: [0, 128] }.to_state();
        {
            let m = track_mut(&mut a.state, 2).unwrap();
            (m.name, m.color, m.volume) = (Some("Lead".into()), Some(Rgb::new(10, 20, 30)), Some(0.5));
            m.slots[1] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: "Fruity Balance".into(), state: balance.clone() });
            m.slot_mix[1] = 0.6;
        }
        assert_eq!(run(&mut a, MCmd::SaveState(2)).as_deref(), Some("Saved the mixer track state \"Lead\""));
        let path = crate::mixer_state::list()[0].1.clone();
        assert_eq!(file(&a, 2).children[0].children[0].cmd, Cmd::Mixer(MCmd::OpenState(2, path.clone())));
        assert_eq!(ins(&a, 5).children[0].cmd, Cmd::Mixer(MCmd::InsertState(5, path.clone())));
        // Open on track 3: its own effect goes, its name stays.
        track_mut(&mut a.state, 3).unwrap().slots[0] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: "Fruity Balance".into(), state: balance.clone() });
        let steps = a.state.history.at();
        a.state.mixer.pending.clear();
        run(&mut a, MCmd::OpenState(3, path.clone()));
        let t3 = track(&a.state, 3).unwrap();
        assert_eq!((t3.name.as_deref(), t3.volume, t3.slots[0].is_none(), t3.slot_mix[1]), (None, Some(0.5), true, 0.6));
        assert_eq!(t3.slots[1].as_ref().map(|p| p.state.clone()), Some(balance.clone()));
        assert!(a.state.mixer.pending.contains(&FxReq::Delete { track: 3, slot: 0 }));
        assert_eq!(a.state.history.at(), steps + 1);
        // Insert in front of track 5: a new track 5 named after the state; the old 5 is now 6.
        track_mut(&mut a.state, 5).unwrap().name = Some("Old five".into());
        run(&mut a, MCmd::InsertState(5, path));
        assert_eq!((name(&a.state, 5), name(&a.state, 6)), ("Lead".to_string(), "Old five".to_string()));
        assert_eq!(track(&a.state, 5).unwrap().color, Some(Rgb::new(10, 20, 30)));
        assert_eq!(a.state.history.at(), steps + 2);
        crate::history::undo(&mut a.state);
        assert_eq!(name(&a.state, 5), "Old five");
        let _ = std::fs::remove_dir_all(crate::mixer_state::dir().unwrap());
    }

    /// File ▸ Render to wave file...: the Export form for the selected tracks, or the one clicked, named after it and
    /// with WAV ticked; its export writes those tracks' outputs (`export::Job::tracks`).
    #[test]
    fn render_to_wave_file_opens_the_form_for_the_tracks() {
        let mut a = app();
        a.state.project.patterns[0].notes.push(os_model::Note::step(0, 0));
        a.state.song_mode = false;
        let file = track_items(&a.state, 2).into_iter().find(|i| i.label == "File").unwrap();
        assert_eq!(file.children[3].cmd, Cmd::Mixer(MCmd::RenderWave(2)));
        track_mut(&mut a.state, 2).unwrap().name = Some("Bass: sub".into());
        run(&mut a, MCmd::RenderWave(2));
        let form = |a: &App| match &a.state.dialogs.last().expect("the form").body {
            crate::dialog::Body::Project(crate::project_forms::Form::Export(f)) => (**f).clone(),
            _ => panic!("not the Export form"),
        };
        let f = form(&a);
        assert_eq!((f.tracks.clone(), f.name.text.as_str(), f.o.formats), (vec![2], "Bass_ sub", [true, false, false, false]));
        assert!(!f.check(2).1 && !f.check(3).1, "Split mixer tracks does not apply");
        let job = a.export_job(&f);
        assert_eq!((job.tracks, job.options.split), (vec![2], true));
        // The selection, when the track clicked is in it.
        a.state.dialogs.clear();
        select(&mut a.state, 2, false);
        select(&mut a.state, 4, true);
        run(&mut a, MCmd::RenderWave(4));
        let mut t = form(&a).tracks;
        t.sort_unstable();
        assert_eq!(t, [2, 4]);
    }

    /// Track routing ▸ (Lemon Studio's design): greyed until another track is selected; then the ▲ menu's four entries
    /// route or sidechain the other selected tracks into this one, one undo step each.
    #[test]
    fn track_routing_routes_the_selected_tracks_here() {
        let mut a = app();
        let entry = |a: &App, n: u16| track_items(&a.state, n).into_iter().find(|i| i.label == "Track routing").unwrap();
        select(&mut a.state, 5, false);
        assert!(!entry(&a, 5).enabled, "only this track selected");
        select(&mut a.state, 2, true);
        select(&mut a.state, 3, true);
        select(&mut a.state, 5, true);
        let e = entry(&a, 5);
        assert!(e.enabled);
        let labels: Vec<&str> = e.children.iter().filter(|i| !i.sep).map(|i| i.label.as_ref()).collect();
        assert_eq!(labels, ["Route selected tracks to this track", "Route selected tracks to this track only", "Sidechain selected tracks to this track", "Sidechain selected tracks to this track only"]);
        assert!(!entry(&a, 9).enabled, "a track outside the selection");
        let steps = a.state.history.at();
        crate::playlist::run(&mut a, e.children[0].cmd.clone());
        assert_eq!((send(&a.state, 2, 5), send(&a.state, 3, 5), send(&a.state, 2, 0)), (Some(0.8), Some(0.8), Some(0.8)));
        assert_eq!(a.state.history.at(), steps + 1);
        crate::playlist::run(&mut a, e.children[4].cmd.clone());
        assert_eq!((send(&a.state, 2, 5), send(&a.state, 2, 0)), (Some(0.0), None), "sidechained only: the master route goes");
        assert_eq!(send(&a.state, 5, 5), None, "this track does not route to itself");
    }

    /// The slot menu's Change color... and Random color (Lemon Studio's design): the slot gets a colour (Default clears
    /// it), which moves with the slot and goes with its plugin.
    #[test]
    fn slot_colors_follow_the_slot() {
        let mut a = app();
        a.plugins.effects = vec![crate::plugin_db::fake("Test FX", os_host::Kind::Effect)];
        select(&mut a.state, 2, false);
        run(&mut a, MCmd::AddEffect(0, 0));
        let m = slot_menu(&a, 0, 0.0, 0.0);
        let entry = |label: &str| m.items.iter().find(|i| i.label == label).unwrap().clone();
        let change = entry("Change color...");
        assert!(change.enabled && entry("Random color").enabled);
        assert_eq!(change.children[0].cmd, Cmd::Mixer(MCmd::SlotColor(0, None)));
        let red = Rgb::new(0xc8, 0x50, 0x4a);
        assert_eq!((change.children[1].label.as_ref(), &change.children[1].cmd), ("Red", &Cmd::Mixer(MCmd::SlotColor(0, Some(red)))));
        run(&mut a, MCmd::SlotColor(0, Some(red)));
        assert_eq!(slot_color(&a.state, 2, 0), Some(red));
        run(&mut a, MCmd::SlotMove(0, 1));
        assert_eq!((slot_color(&a.state, 2, 0), slot_color(&a.state, 2, 1)), (None, Some(red)), "moves with the slot");
        run(&mut a, MCmd::MoveRight(2));
        assert_eq!(slot_color(&a.state, 3, 1), Some(red), "and with its track");
        select(&mut a.state, 3, false);
        run(&mut a, MCmd::SlotColor(1, None));
        assert_eq!(slot_color(&a.state, 3, 1), None, "Default");
        run(&mut a, MCmd::SlotRandomColor(1));
        assert!(slot_color(&a.state, 3, 1).is_some());
        run(&mut a, MCmd::SlotDelete(1));
        assert_eq!(slot_color(&a.state, 3, 1), None, "goes with the plugin");
        assert!(a.state.mixer.slot_colors.is_empty());
    }

    /// Change icon... on the track menu and the slot menu (Lemon Studio's design, session only): the icon moves with its
    /// track and slot and goes with a deleted track; the slot menu's Link all parameters... opens the link box.
    #[test]
    fn icons_follow_tracks_and_slots() {
        use crate::icons::Icon;
        use crate::playlist::TRACK_ICON_KEY;
        let mut a = app();
        a.plugins.effects = vec![crate::plugin_db::fake("Test FX", os_host::Kind::Effect)];
        select(&mut a.state, 2, false);
        run(&mut a, MCmd::AddEffect(0, 0));
        let pick = |m: &Popup, label: &str| {
            let e = m.items.iter().find(|i| i.label == "Change icon...").unwrap();
            assert!(e.enabled);
            e.children.iter().find(|i| i.label == label).unwrap().cmd.clone()
        };
        let icon = |a: &App, key: usize| crate::playlist::window_icon(&a.state.project, &a.state.playlist.icons, key);
        let star = pick(&track_menu(&a.state, 2, 0.0, 0.0), "Star");
        crate::playlist::run(&mut a, star);
        let keys = pick(&slot_menu(&a, 0, 0.0, 0.0), "Keys");
        crate::playlist::run(&mut a, keys);
        assert_eq!((icon(&a, TRACK_ICON_KEY + 2), icon(&a, crate::plugins::fx_key(2, 0))), (Some(Icon::Star), Some(Icon::PianoRoll)));
        let link = slot_menu(&a, 0, 0.0, 0.0).items.into_iter().find(|i| i.label == "Link all parameters...").unwrap();
        assert_eq!((link.enabled, link.cmd), (true, Cmd::Remote(crate::remote::RCmd::LinkAll(crate::plugins::fx_key(2, 0)))));
        run(&mut a, MCmd::SlotMove(0, 1));
        assert_eq!((icon(&a, crate::plugins::fx_key(2, 0)), icon(&a, crate::plugins::fx_key(2, 1))), (None, Some(Icon::PianoRoll)), "moves with the slot");
        run(&mut a, MCmd::MoveRight(2));
        assert_eq!((icon(&a, TRACK_ICON_KEY + 2), icon(&a, TRACK_ICON_KEY + 3)), (None, Some(Icon::Star)), "and with its track");
        assert_eq!(icon(&a, crate::plugins::fx_key(3, 1)), Some(Icon::PianoRoll));
        run(&mut a, MCmd::Delete(3));
        assert!(a.state.playlist.icons.is_empty(), "a deleted track takes its icons");
    }

    /// The slot menu's CPU entries are the plugin's switches, as in its window menu, one undo step each (spec:
    /// audio/auto-bypass.md); Switch auto-bypass for all plugins (Options, TOOLS, the instrument rack's options menu)
    /// turns every plugin's Auto-bypass when silent on when one is off, and all of them off when all are on.
    #[test]
    fn auto_bypass_switches_per_slot_and_for_all() {
        let mut a = app();
        a.plugins.effects = vec![crate::plugin_db::fake("Test FX", os_host::Kind::Effect)];
        select(&mut a.state, 2, false);
        run(&mut a, MCmd::AddEffect(0, 0));
        run(&mut a, MCmd::AddEffect(1, 0));
        let key = crate::plugins::fx_key(2, 0);
        let entry = |a: &App, label: &str| {
            let m = slot_menu(a, 0, 0.0, 0.0);
            m.items.iter().find(|i| i.label == label && !i.head).map(|i| (i.enabled, i.mark.clone(), i.cmd.clone())).unwrap()
        };
        assert_eq!(entry(&a, "Auto-bypass when silent"), (true, Mark::Check(false), Cmd::PluginCpu(key, true)), "new slots start off");
        assert_eq!(entry(&a, "Allow threaded processing"), (true, Mark::Check(true), Cmd::PluginCpu(key, false)));
        crate::playlist::run(&mut a, Cmd::PluginCpu(key, true));
        assert_eq!(entry(&a, "Auto-bypass when silent").1, Mark::Check(true));
        let smart = |a: &App, k: usize| track(&a.state, 2).unwrap().slot_cpu[k].smart_disable;
        assert!(smart(&a, 0) && !smart(&a, 1), "only that slot");
        crate::history::undo(&mut a.state);
        assert!(!smart(&a, 0), "one undo step");
        crate::playlist::run(&mut a, Cmd::PluginCpu(key, false));
        assert_eq!(entry(&a, "Allow threaded processing").1, Mark::Check(false));
        // Options > Switch auto-bypass for all plugins: the slots and the plugin channels.
        let find = |m: Popup| m.items.iter().find(|i| i.label == AUTO_BYPASS_ALL_LABEL).map(|i| (i.enabled, i.cmd.clone())).unwrap();
        assert_eq!(find(options_menu(&a.state, 0.0, 0.0)), (true, Cmd::Mixer(MCmd::AutoBypassAll)));
        a.state.project.channels[0].kind = os_model::ChannelKind::Plugin;
        crate::playlist::run(&mut a, Cmd::PluginCpu(key, true));
        run(&mut a, MCmd::AutoBypassAll);
        assert!(smart(&a, 0) && smart(&a, 1) && a.state.project.channels[0].misc.cpu.smart_disable, "one off: all on");
        assert!(!track(&a.state, 2).unwrap().slot_cpu[2].smart_disable, "an empty slot stays as it is");
        run(&mut a, MCmd::AutoBypassAll);
        assert!(!smart(&a, 0) && !smart(&a, 1) && !a.state.project.channels[0].misc.cpu.smart_disable, "all on: all off");
        crate::history::undo(&mut a.state);
        assert!(smart(&a, 0) && smart(&a, 1), "one undo step");
        // The instrument rack's options menu runs the same command.
        assert_eq!(find(crate::rack::options_menu(&a.state, 0.0, 0.0)), (true, Cmd::Mixer(MCmd::AutoBypassAll)));
        // TOOLS > Switch auto-bypass for all plugins.
        use crate::views::menus::{self, MENUS, TOOLS_MENU};
        let items: Vec<_> = MENUS[TOOLS_MENU].cols.iter().flat_map(|(_, items)| items.iter()).collect();
        let i = items.iter().position(|it| it.label == AUTO_BYPASS_ALL_LABEL).unwrap();
        assert!(menus::works(TOOLS_MENU, items[i]));
        a.menu_item(TOOLS_MENU, i);
        assert!(!smart(&a, 0) && !smart(&a, 1), "TOOLS: all on, so all off");
    }

    /// Options ▸ Plugin delay compensation ▸ Automatic (spec: audio/delay-compensation.md "Automatic"): ticked on a new
    /// project; a pick flips it as one undo step and the engine follows it.
    #[test]
    fn automatic_delay_compensation_is_a_project_switch() {
        let mut a = app();
        let auto = |a: &App| {
            let m = options_menu(&a.state, 0.0, 0.0);
            let pdc = m.items.iter().find(|i| i.label == "Plugin delay compensation").unwrap();
            pdc.children.iter().find(|i| i.label == "Automatic").map(|i| (i.enabled, i.mark.clone(), i.cmd.clone())).unwrap()
        };
        assert_eq!(auto(&a), (true, Mark::Check(true), Cmd::Mixer(MCmd::PdcAuto)));
        assert_eq!(run(&mut a, MCmd::PdcAuto).as_deref(), Some("Automatic plugin delay compensation off"));
        assert!(a.state.project.pdc_off);
        assert_eq!(auto(&a).1, Mark::Check(false));
        crate::history::undo(&mut a.state);
        assert!(!a.state.project.pdc_off, "one undo step");
    }


    /// The slot menu's Help (Lemon Studio's design): an effect the engine plays itself opens its page in the wiki, under
    /// its Lemon Studio name, and so does a container; a plugin naming no page says so.
    #[test]
    fn slot_help_opens_the_plugins_page() {
        let mut a = app();
        a.plugins.effects = vec![crate::plugin_db::fake("Test FX", os_host::Kind::Effect)];
        select(&mut a.state, 2, false);
        run(&mut a, MCmd::AddEffect(0, 0));
        track_mut(&mut a.state, 2).unwrap().slots[1] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: "Fruity Balance".into(), state: os_engine::effects::balance::Settings { v: [0, 128] }.to_state() });
        let help = slot_menu(&a, 0, 0.0, 0.0).items.iter().find(|i| i.label == "Help").map(|i| (i.enabled, i.cmd.clone())).unwrap();
        assert_eq!(help, (true, Cmd::Mixer(MCmd::SlotHelp(0))));
        assert_eq!(run(&mut a, MCmd::SlotHelp(0)).as_deref(), Some("Test FX has no help page"));
        assert_eq!(run(&mut a, MCmd::SlotHelp(1)), Some(format!("Opening {}", crate::help_links::plugin_page("Lemon Balance"))));
        track_mut(&mut a.state, 2).unwrap().slots[1] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: crate::container::CONTAINER.into(), state: crate::container::encode(&[]) });
        assert_eq!(run(&mut a, MCmd::SlotHelp(1)), Some(format!("Opening {}", crate::help_links::plugin_page(crate::container::CONTAINER))));
    }

    /// FL's measured group drags, in the percentages its hint shows (spec: ui/mixer.md §4): `kept` levels, the pressed
    /// one's kept level and where it went, and where the others landed. The hint's whole percents go in, so 1 % either
    /// way is as near as they say.
    #[test]
    fn group_fader_lands_where_fl_does() {
        for (kept, level, to, want) in [
            // Same dB each: Inserts 3 to 7, 3 down 40 px.
            (&[85.0, 70.0, 58.0, 40.0][..], 100.0, 94.0, &[79, 65, 53, 36][..]),
            // Each stops at the top on its own.
            (&[94.0, 65.0, 53.0, 36.0], 79.0, 125.0, &[125, 108, 94, 71]),
            // Three more drags from the same kept levels: the one at the top stays until the others have come down.
            (&[89.0, 60.0], 74.0, 125.0, &[125, 108]),
            (&[89.0, 60.0], 74.0, 116.0, &[125, 100]),
            (&[89.0, 60.0], 74.0, 108.0, &[123, 91]),
            (&[89.0, 60.0], 74.0, 100.0, &[115, 84]),
            // A group at -INF comes back from its kept levels.
            (&[116.0, 116.0], 11.0, 9.0, &[107, 107]),
            // Pressed at -INF and moved up: the others go to the top, and one at -INF stays.
            (&[94.0, 79.0, 65.0, 0.0], 0.0, 14.0, &[125, 125, 125, 0]),
        ] {
            let got: Vec<i64> = kept.iter().map(|&k| (group_fader(k * 0.008, level * 0.008, to * 0.008) * 125.0).round() as i64).collect();
            let near = got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 1 && (*w > 0 || *g == 0));
            assert!(near, "{kept:?} with the pressed one from {level} to {to}: {got:?}, FL {want:?}");
        }
        assert_eq!(group_fader(0.5, 0.6, 0.0), 0.0, "the pressed one at -INF takes them there");
        assert_eq!(group_fader(0.5, 0.6, 0.6), 0.5, "back at the press point, exactly");
    }
}

pub(crate) fn inspector_left() -> bool {
    crate::prefs::text("mixer_inspector_left").is_none_or(|v| v == "true")
}

pub(crate) fn separator_names() -> Vec<String> {
    crate::prefs::text("mixer_separators")
        .and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

pub(crate) fn has_separator_named(s: &State, n: u16, names: &[String]) -> bool {
    s.project.mixer.get(usize::from(n)).is_some_and(|m| m.separator)
        || (!names.is_empty() && names.contains(&name(s, n)))
}

pub fn has_separator(s: &State, n: u16) -> bool {
    has_separator_named(s, n, &separator_names())
}

/// Learn-button menu owns musical choices; the knob menu owns voice range.
pub fn tune_menu(s:&State,n:u16,x:f32,y:f32,voice:bool)->Popup {
 let t=track(s,n).map_or([0;4],|t|t.tune);
 let choice=|label:&str,k:u8,v:u16|PItem::new(label.to_owned(),Cmd::Mixer(MCmd::TuneSetting(n,k,v))).mark(Mark::Radio(t[k as usize]==v));
 let items=if voice {vec![choice("Male (lower range)",3,0),choice("Female (higher range)",3,1),PItem::sep(),PItem::new("Reset strength to 0%",Cmd::Reset(crate::knobs::Control::Knob(KnobId::Strip(n,8))))]}else{
  vec![PItem::sub("Key",os_dsp::snaptune::KEYS.iter().enumerate().map(|(i,l)|choice(l,1,i as u16)).collect()),
       PItem::sub("Scale",os_dsp::snaptune::SCALES.iter().enumerate().map(|(i,l)|choice(l,2,i as u16)).collect())]
 };
 Popup{x,y,items,sub:None,scroll:[0;2], cascade: Vec::new()}
}

/// Logical user slot numbers skip the reserved, independently bypassable EQ.
pub fn user_slot(i:usize)->u8 { if i<10 {i as u8}else{(i+1) as u8} }
pub fn user_slot_index(k:u8)->usize {if k<10 {k as usize}else{(k-1) as usize}}
/// The assistant owns its processing instance; it is not a user insert.
/// Preserve existing physical keys so old automation and saved projects do not move.
pub fn user_slot_capacity(s:&State,t:u16)->usize {63-usize::from(t==0 && crate::master_assistant::slot(s).is_some())}
pub fn visible_user_slot(s:&State,t:u16,i:usize)->u8 {
    let hidden=if t==0 {crate::master_assistant::slot(s)}else{None};
    (0..64u8).filter(|k|*k!=10 && Some(*k)!=hidden).nth(i).unwrap_or(0)
}
fn visible_user_slot_index(s:&State,t:u16,k:u8)->usize {
    (0..user_slot_capacity(s,t)).find(|i|visible_user_slot(s,t,*i)==k).unwrap_or(0)
}
fn automatic_slot_count(s: &State, t: u16) -> usize {
    let cap=user_slot_capacity(s,t);
    track(s,t).and_then(|m|(0..cap).rfind(|i|m.slots[visible_user_slot(s,t,*i) as usize].is_some()))
        .map_or(10,|i|i+2).clamp(10,cap)
}

pub fn slot_count(s: &State, t: u16) -> usize {
    automatic_slot_count(s, t).max(s.mixer.slots_shown.get(&t).copied().unwrap_or(10))
        .min(user_slot_capacity(s, t))
}

pub(crate) const DELETE_EXTRA_SLOT_VISIBILITY: &str = "visible_mixer-delete-extra-slot";
pub(crate) const DELETE_EXTRA_SLOT_HINT: &str = "Delete last extra effect slot";

pub(crate) fn has_extra_slot(s: &State, t: u16) -> bool {
    s.mixer.slots_shown.get(&t).is_some_and(|&shown| {
        shown.min(user_slot_capacity(s, t)) > automatic_slot_count(s, t)
    })
}
pub fn scroll_slots(s:&mut State,delta:f32) {
    scroll_slots_count(s,delta,10);
}
pub fn scroll_slots_count(s:&mut State,delta:f32,visible:usize) {
    let t=s.selected_mixer;let max=slot_count(s,t).saturating_sub(visible.max(1));
    let old=s.mixer.slot_scroll.get(&t).copied().unwrap_or(0).min(max);
    s.mixer.slot_scroll.insert(t,(old as i32-delta.signum() as i32).clamp(0,max as i32) as usize);
}
