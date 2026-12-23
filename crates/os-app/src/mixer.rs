// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Mixer behaviour: track selection, mute / solo, routing and send levels, the track / options / layout menus,
//! adding / moving / deleting tracks, and the effect slots that host plugins.
//!
// spec: ui/mixer.md (every interaction), flp/events/mixer.md (what is stored), audio/gain-laws.md (fader law)

use std::collections::HashMap;

use os_model::{MixerTrack, Rgb};

use crate::app::{App, State, Action, Win};
use crate::knobs::KnobId;
use crate::playlist::{Cmd, EditTarget, Mark, PItem, Popup};

/// Mixer controls registered by the view.
pub const SOLO_BUTTON_VISIBILITY: &str = "visible_mixer-solo-selection";
pub const HARDWARE_OUTPUT_VISIBILITY: &str = "visible_mixer-hardware-output";
pub const METER_FADER_BALANCE_VISIBILITY: &str = "visible_mixer-meter-fader-balance";
const METER_FADER_BALANCE_KEY: &str = "mixer_meter_fader_balance";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterFaderBalance {
    pub offset: f32,
    min: f32,
    max: f32,
    height: f32,
}

impl MeterFaderBalance {
    pub(crate) fn new(value: f32, height: f32, min: f32, max: f32) -> Self {
        let height = height.max(1.0);
        Self { offset: (value * height).clamp(min, max), min, max, height }
    }

    pub(crate) fn resized(self, movement: f32) -> f32 {
        (self.offset + movement).clamp(self.min, self.max) / self.height
    }

    pub(crate) fn can_resize(self) -> bool {
        self.max - self.min >= 1.0
    }
}

fn load_meter_fader_balance() -> f32 {
    crate::prefs::text(METER_FADER_BALANCE_KEY).and_then(|v| v.parse::<f32>().ok())
        .filter(|value| value.is_finite()).unwrap_or_default().clamp(-1.0, 1.0)
}

pub(crate) fn save_meter_fader_balance(s: &State) {
    crate::prefs::set_text(METER_FADER_BALANCE_KEY, &s.mixer.meter_fader_balance.to_string());
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MHit {
    AeroDetails,
    AttachPlaylist,
    MixAssistant,
    AnalogConsole,
    ConsoleChannel(u16),
    MicPre(u16),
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
    InputFormat(u16),
    InsertList(u16),
    TrackEq(u16),
    TrackSends(u16),
    TrackReceives(u16),
    GainField(u16),
    ClearPeaks,
    RecordingPickup(u16),
    HardwareOutput(u16),
    Disk(u16),
    /// Anywhere on a strip that is not a control.
    Strip(u16),
    Led(u16),
    SoloSelection,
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
    TameMode(u16),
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
    SectionCollapse(u16),
    SectionMenu(u16),
    InsertBoundary(u16),
    InsertBefore(u16),
    Options,
    Layout,
    View(u8),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeparatorArrow {
    Chevron,
    Triangle,
    DoubleChevron,
}

pub(crate) const SEPARATOR_ARROW_VISIBILITY: &str = "visible_mixer-separator-arrow-style";
const SEPARATOR_ARROW_SETTING: &str = "mixer_separator_arrow";

impl SeparatorArrow {
    const ALL: [Self; 3] = [Self::Chevron, Self::Triangle, Self::DoubleChevron];

    fn label(self) -> &'static str {
        match self {
            Self::Chevron => "Chevron",
            Self::Triangle => "Triangle",
            Self::DoubleChevron => "Double chevron",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Chevron => "chevron",
            Self::Triangle => "triangle",
            Self::DoubleChevron => "double-chevron",
        }
    }

    fn load() -> Self {
        let saved = crate::prefs::text(SEPARATOR_ARROW_SETTING);
        Self::ALL.into_iter().find(|style| saved.as_deref() == Some(style.key())).unwrap_or(Self::Chevron)
    }
}

/// Menu commands (`Cmd::Mixer`).
#[derive(Debug, Clone, PartialEq)]
pub enum MCmd {
    AltModules(crate::mixer_alt::Command),
    HardClip(crate::hard_clip::Command),
    PhaseAlignment(crate::phase_alignment::Command),
    AttachPlaylist,
    MixAssistant,
    AnalogConsole(crate::analog_console::Command),
    AttachedInspectorShow(&'static str),
    AttachedInspectorStyle(bool),
    AttachedInspectorMove(crate::attached_mixer::Section, i8),
    AttachedInspectorReset,
    AttachedSelect(u16),
    Rack(crate::rack_mixer::Command),
    CompProfile(u16,u8),
    TameMode(u16, bool),
    TuneSetting(u16,u8,u16),
    ChannelLayout(u16,u8),
    Detach,
    DriveType(u16,u8),
    RecordInput(u16,Option<crate::capture::Input>),
    EditInputDelay(u16),
    RecordingPoint(u16,os_model::RecordingPoint),
    InputMonitoring(u16,os_model::InputMonitoring),
    HardwareOutput(u16, Option<os_model::HardwareOutput>),
    PlaylistInput(u16,Option<crate::capture::Input>),
    PlaylistInstrument(u16,u16),
    PlaylistInstrumentAction(u16, u16, crate::playlist_tracks::InstrumentAction),
    ArmDisk(u16),
    Rename(u16),
    RenameSeparator(u16),
    SeparatorArrow(SeparatorArrow),
    ToggleLock(u16),
    ToggleGroupLock(u16),
    Color(u16, Option<Rgb>),
    CustomColor(u16),
    RandomColor(u16),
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
    SelectDest(u16),
    SelectSources(u16),
    SelectAll,
    /// Trim unused tracks (§4): delete the inserts no channel uses (`non_empty`: also those holding effects).
    Trim { non_empty: bool },
    MoveLeft(u16),
    Dock(u16, Option<os_model::MixerDock>),
    MoveRight(u16),
    Delete(u16),
    InsertOne(u16),
    InsertMultiple(u16),
    /// Route the selected tracks to `dst`: only = drop their other routes, side = sidechain (level 0).
    Route { dst: u16, only: bool, side: bool },
    QuickSidechain(u16),
    SaveEffectChain(u16),
    CopyTrack(u16, TrackCopyMode),
    PasteTrack(u16),
    StatePreset(crate::mixer_presets::Command),
    MixerAra(u16),
    CaptureAra(u16, String, bool),
    /// Compact or full mixer view.
    Layout(u8),
    FullSize(u8),
    InspectorLeft,
    EffectsPanel,
    ConsoleInspector,
    Separator(u16),
    /// Options ▸ Cable physics: open / close the cables' debug panel (Lemon Studio's own).
    CablePhysics,
    /// General settings ▸ Animations: simulate the cables (true) or hang them still; kept for the next start.
    Animations(bool),
    /// Open audio editor: Tesla on this track (Tesla's own, as FL's Edison).
    AudioEditor(u16),
    /// Open audio editor and record: a Tesla on this track set up as an audio logger.
    AudioEditorRecord(u16),
    /// Remove all (audio editor) instances: asks first, then `RemoveTeslasNow` removes every Tesla.
    RemoveTeslas,
    RemoveTeslasNow,
    /// Effect slots of the current track.
    AddEffect(u8, usize),
    OpenVisualizer(u8),
    VisualizerVideoOptions(u8),
    VisualVideo { slot: u8, vertical: bool, selection: bool },
    SlotDelete(u8),
    SlotCopy(u8, bool),
    SlotPaste(u8),
    SlotMove(u8, i8),
    SlotRename(u8),
    SlotColor(u8, Option<Rgb>),
    SlotIcon(u8, Option<SlotIcon>),
    SlotView(u8),
    #[cfg(all(windows,target_pointer_width="64"))]
    IsolateVst3(u16,u8,bool),
    /// Sidechain input ▸ (Lemon Studio's own): the input of the current track a hosted plugin's sidechain bus hears,
    /// counted from 1, 0 for none (spec: audio/sidechain.md "Hosted plugins' input buses").
    SlotSidechain(u16, u8, usize),
    SlotSidechainAuto(u16, u8),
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
pub const AERO_MIXER: &str = "visible_aero-mixer";
pub const AERO_DETAILS: &str = "fl_aero_mixer_details";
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
pub const ALT_1_LAYOUT: u8 = 7;
pub const ALT_2_LAYOUT: u8 = 10;
pub const ALT_1_VISIBILITY: &str = "visible_mixer-alt-1-layout";
pub const ALT_2_VISIBILITY: &str = "visible_mixer-alt-2-layout";
pub const ULTRA_COMPACT_LAYOUT: u8 = 9;
pub const ULTRA_COMPACT_VISIBILITY: &str = "visible_mixer-ultra-compact-layout";
// IDs are persisted in existing workspace profiles and Mixer presets. Menu order is independent.
pub const TRADITIONAL_LAYOUTS: [(u8, &str); 10] = [
    (ULTRA_COMPACT_LAYOUT, "Ultra Compact"),
    (0, "Compact"), (1, "Compact 2"), (2, "Compact alt"),
    (3, "Wide"), (4, "Wide 2"), (5, "Wide 3"), (6, "Wide alt"),
    (ALT_1_LAYOUT, "Alt 1"), (ALT_2_LAYOUT, "Alt 2"),
];

pub fn traditional_label(index: u8) -> &'static str {
    TRADITIONAL_LAYOUTS.iter().find(|&&(id, _)| id == index).map_or("Wide", |&(_, label)| label)
}

pub fn restored_traditional(index: u8) -> u8 {
    match index {
        8 => ULTRA_COMPACT_LAYOUT, // Former Extra Compact.
        0..=ALT_2_LAYOUT => index,
        _ => 3,
    }
}

pub fn traditional_mode(layout: u8) -> bool {
    (TRADITIONAL..=TRADITIONAL + ALT_2_LAYOUT).contains(&layout)
}
pub fn view(s: &State) -> u8 {
    if s.vintage_2005 { s.mixer.vintage_layout } else { s.mixer.layout }
}

pub fn traditional(s: &State) -> bool {
    traditional_mode(view(s))
}

pub fn ultra_compact(s: &State) -> bool {
    view(s) == TRADITIONAL + ULTRA_COMPACT_LAYOUT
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
    s.mixer.layout = if layout == crate::rack_mixer::VIEW {
        layout
    } else if layout == COMPACT || traditional_mode(layout) {
        s.mixer.traditional_layout = restored_traditional(layout.saturating_sub(TRADITIONAL));
        TRADITIONAL + s.mixer.traditional_layout
    } else { WIDE };
    s.mixer_scroll*=crate::views::mixer::strip_width(s)/old;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotIcon { Plug, Wave, Envelope, Repeat, Note, Star }

impl SlotIcon {
    const CHOICES: [(Self, &'static str); 6] = [
        (Self::Plug, "Plug-in"), (Self::Wave, "Wave"), (Self::Envelope, "Envelope"),
        (Self::Repeat, "Repeat"), (Self::Note, "Note"), (Self::Star, "Star"),
    ];

    pub(crate) fn glyph(self) -> crate::icons::Icon {
        use crate::icons::Icon;
        match self {
            Self::Plug => Icon::Plug, Self::Wave => Icon::Wave, Self::Envelope => Icon::Envelope,
            Self::Repeat => Icon::Repeat, Self::Note => Icon::Note, Self::Star => Icon::Star,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SlotAppearance {
    pub label: Option<String>,
    pub color: Option<Rgb>,
    pub icon: Option<SlotIcon>,
}

impl From<String> for SlotAppearance {
    fn from(label: String) -> Self { Self { label: Some(label), ..Self::default() } }
}

impl From<&str> for SlotAppearance {
    fn from(label: &str) -> Self { label.to_owned().into() }
}

#[derive(Debug,Clone,PartialEq,serde::Serialize,serde::Deserialize)]
pub struct ChannelCopy {pub track:MixerTrack,pub names:HashMap<u8,SlotAppearance>,#[serde(default)]pub modulation:Vec<os_model::modulation::Plugin>}

pub const TRACK_COPY_VISIBILITY: &str = "visible_mixer-track-copy-menu";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackCopyMode {
    Settings,
    Plugins,
    Routing,
    SettingsPlugins,
    SettingsRouting,
    PluginsRouting,
    All,
}

impl TrackCopyMode {
    const ALL: [Self; 7] = [
        Self::Settings, Self::Plugins, Self::Routing, Self::SettingsPlugins,
        Self::SettingsRouting, Self::PluginsRouting, Self::All,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Settings => "Track settings only",
            Self::Plugins => "Plugin chain only",
            Self::Routing => "Routing only",
            Self::SettingsPlugins => "Track settings + plugins",
            Self::SettingsRouting => "Track settings + routing",
            Self::PluginsRouting => "Plugins + routing",
            Self::All => "Track settings + plugins + routing",
        }
    }

    fn settings(self) -> bool {
        matches!(self, Self::Settings | Self::SettingsPlugins | Self::SettingsRouting | Self::All)
    }

    fn plugins(self) -> bool {
        matches!(self, Self::Plugins | Self::SettingsPlugins | Self::PluginsRouting | Self::All)
    }

    fn routing(self) -> bool {
        matches!(self, Self::Routing | Self::SettingsRouting | Self::PluginsRouting | Self::All)
    }
}

#[derive(Clone, Debug)]
struct TrackClipboard {
    channel: ChannelCopy,
    incoming: Vec<(u16, Option<f64>)>,
    mode: TrackCopyMode,
}

pub struct MixerUi {
    /// Tracks whose volume, pan, stereo width or send gain changed since the last playback tick.
    pub(crate) level_edits: std::collections::BTreeSet<u16>,
    pub insertion_hover: Option<(u16,(f32,f32),std::time::Instant)>,
    pub insertion_ready: bool,
    /// Collapsed separators in the current project view, keyed by stable track identity.
    pub(crate) collapsed_sections: std::collections::BTreeSet<u64>,
    pub(crate) section_motion: crate::smooth::Folds<u64>,
    pub(crate) separator_arrow: SeparatorArrow,
    pub mini_eq: crate::mini_eq::View,
    pub slot_scroll: HashMap<u16,usize>,
    pub slots_shown: HashMap<u16,usize>,
    clipboard: Option<TrackClipboard>,
    pub slot_clipboard: Option<crate::plugin_picker::chains::Chain>,
    pub recording: crate::mixer_recording::Setup,
    /// Session-wide audition bypass; individual track/slot choices remain untouched.
    pub all_fx_bypassed: bool,
    pub peak_view: std::collections::BTreeSet<u16>,
    /// Selected tracks besides the current one (Ctrl+click, §2).
    pub sel: Vec<u16>,
    pub layout: u8,
    pub traditional_layout: u8,
    pub(crate) alt_modules: [crate::mixer_alt::Layout; 2],
    pub(crate) meter_fader_balance: f32,
    pub full_size: u8,
    pub vintage_layout: u8,
    pub rack_width:f32,
    pub rack_comfortable:bool,
    pub rack_min_height:std::collections::BTreeMap<u16,f32>,
    pub mapped_page:std::collections::BTreeMap<u16,usize>,
    pub rack_pages:std::collections::BTreeMap<u16,(usize,usize)>,
    pub rack_auto_width:std::collections::BTreeMap<u16,f32>,
    pub rack_errors:std::collections::BTreeMap<u16,String>,
    pub(crate) strip_edit: Option<crate::strip_layout::Edit>,
    /// Project-specific labels, colors and icons for occupied slots.
    pub slot_appearance: HashMap<(u16, u8), SlotAppearance>,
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
}

impl Default for MixerUi {
    fn default() -> Self {
        MixerUi { level_edits: Default::default(), insertion_hover:None,insertion_ready:false,collapsed_sections:Default::default(),section_motion:Default::default(),separator_arrow:SeparatorArrow::load(),slot_scroll: HashMap::new(), slots_shown: HashMap::new(), mini_eq: Default::default(), clipboard:None, recording: Default::default(), all_fx_bypassed: false, peak_view: Default::default(), sel: Vec::new(), layout: WIDE, traditional_layout: 3, meter_fader_balance: load_meter_fader_balance(), full_size: crate::prefs::text("mixer_full_size").and_then(|s|s.parse::<u8>().ok()).filter(|i|usize::from(*i)<FULL_SIZES.len()).unwrap_or(0), vintage_layout: if crate::settings_file::flag("vintage_full_mixer", false) { WIDE } else { TRADITIONAL }, rack_comfortable:crate::prefs::text("mixer_channel_strip_comfortable").as_deref()==Some("1"),rack_width:crate::prefs::text("mixer_channel_strip_width").and_then(|v|v.parse::<u16>().ok()).map_or(128.,|v|f32::from(v.clamp(96,320))),rack_min_height:Default::default(),mapped_page:Default::default(),rack_pages:Default::default(),rack_auto_width:Default::default(),rack_errors:Default::default(), strip_edit:None, slot_appearance: HashMap::new(), pending: Vec::new(), meters: Vec::new(),
            alt_modules: crate::mixer_alt::load(), meter_cfg: Default::default(), meter_at: None, solo: None, wheel_grab: None, slot_clipboard: None }
    }
}

/// Highest visible insert a channel can target; zero means Master only.
pub fn max_insert(p: &os_model::Project) -> u16 {
    max_insert_of(&p.mixer)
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

/// "Master", "Insert 3", or the track's own name.
pub fn name(s: &State, n: u16) -> String {
    track(s, n).and_then(|m| m.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| if n == 0 { "Master".into() } else { format!("Insert {n}") })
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
    Some(s.mixer.slot_appearance.get(&(t, slot)).and_then(|style| style.label.clone())
        .unwrap_or_else(|| crate::project_plugins::slot_title(p)))
}

pub(crate) fn edit_slot_appearance(s: &mut State, key: (u16, u8), action: &'static str, edit: impl FnOnce(&mut SlotAppearance)) {
    if locked(s, key.0) || slot_name(s, key.0, key.1).is_none() { return; }
    let before = s.mixer.slot_appearance.get(&key).cloned();
    let mut after = before.clone().unwrap_or_default();
    edit(&mut after);
    let after = (after != SlotAppearance::default()).then_some(after);
    if before != after {
        crate::history::record(s, action, crate::history::Snap::SlotAppearance(key, before));
        restore_slot_appearance(s, key, after);
    }
}

pub(crate) fn restore_slot_appearance(s: &mut State, key: (u16, u8), style: Option<SlotAppearance>) {
    if let Some(style) = style { s.mixer.slot_appearance.insert(key, style); }
    else { s.mixer.slot_appearance.remove(&key); }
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
    }
    if let Some(strip) = &mut channel.rack_strip {
        strip.slot = map_slot(strip.slot);
    }
    let names: Vec<_> = slots.iter().filter_map(|&slot| {
        s.mixer.slot_appearance.remove(&(track, slot)).map(|name| ((track, map_slot(slot)), name))
    }).collect();
    s.mixer.slot_appearance.extend(names);
    let retarget = |id| {
        use os_model::target::{self, Target};
        match target::decode(id) {
            Target::SlotParam(t, k, p) if t == track => target::slot_param(t, map_slot(k), p),
            Target::SlotMix(t, k) if t == track => target::slot(t, map_slot(k), target::SLOT_MIX),
            Target::SlotOn(t, k) if t == track => target::slot(t, map_slot(k), target::SLOT_ON),
            _ => id,
        }
    };
    for automation in &mut s.project.automations {
        for target in &mut automation.targets { *target = retarget(*target); }
    }
    for control in &mut s.project.init_controls { control.target = retarget(control.target); }
    os_model::midi_patch::remap(&mut s.project.midi_links,|o|Some(match o {os_model::modulation::Owner::Effect(t,k) if t==track=>os_model::modulation::Owner::Effect(t,map_slot(k)),_=>o}));
    for p in &mut s.project.plugin_modulation {if let os_model::modulation::Owner::Effect(t,k)=p.owner {if t==track {p.owner=os_model::modulation::Owner::Effect(t,map_slot(k));}}}
    for link in &mut s.project.peak_links { link.target = retarget(link.target); }
    for pattern in &mut s.project.patterns {
        for control in &mut pattern.controls { control.kind = retarget(control.kind); }
    }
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
    let endpoint=os_model::modulation::Owner::Effect(t,k);
    s.project.midi_links.retain(|l|l.to!=endpoint&&l.from!=os_model::midi_patch::Source::Plugin(endpoint));
    s.project.plugin_modulation.retain(|p|p.owner!=os_model::modulation::Owner::Effect(t,k));
    if let Some(m) = track_mut(s, t) {
        m.slots[usize::from(k)] = None;
        m.slot_on[usize::from(k)] = true;
        m.slot_mix[usize::from(k)] = 1.0;
    }
    s.mixer.slot_appearance.remove(&(t, k));
    s.mixer.pending.push(FxReq::Delete { track: t, slot: k });
}

/// "Volume: 100%  0.0dB  1.00" (§4); `label` = "Volume" or "To Insert 3".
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

/// Selects `n` as a click with these modifiers does (§2): plain = only it, Ctrl = add it.
pub fn select(s: &mut State, n: u16, ctrl: bool) {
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

pub(crate) const FINE_DRAG: &str = "enabled_mixer-fine-drag";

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
        if let Some(m) = track_mut(s, track) {
            m.volume = Some(level);
            s.mixer.level_edits.insert(track);
        }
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

pub(crate) fn group_shift_locked(s: &State, at: u16) -> bool {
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
        MixPan(t) | MixSep(t) | SlotMix(t, _) | Eq(t, ..) | Strip(t, _) | ConsolePreamp(t) | StandardPreamp(t) => locked(s, t),
        Send(src, dst) => locked(s, src) || locked(s, dst),
        _ => false,
    }
}

fn locked_hit(s: &State, hit: MHit) -> bool {
    match hit {
        MHit::Led(t) | MHit::Polarity(t) | MHit::Swap(t) | MHit::Effects(t) | MHit::StripBypass(t)
        | MHit::Disk(t) | MHit::Input(t) | MHit::InputFormat(t) | MHit::GainField(t) | MHit::InsertList(t) | MHit::TrackSends(t) | MHit::TrackEq(t) | MHit::HardwareOutput(t) | MHit::CompProfile(t) | MHit::TameMode(t) | MHit::TuneLearn(t)
        | MHit::TunePower(t) | MHit::DriveType(t) | MHit::ConsoleChannel(t) | MHit::MicPre(t) | MHit::TrackSlot(t, _) => locked(s, t),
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
            app.plugins.close_if_open(key);
            #[cfg(any(windows, target_os = "macos"))]
            app.plugins.close_rack(key);
            app.state.hide(Win::Hosted(key));
        }
    }
}

/// Left click (or press) on a mixer control.
pub fn hit(app: &mut App, h: MHit) -> Option<String> {
    if matches!(h, MHit::Add | MHit::InsertBefore(_) | MHit::AddAfter) && app.audio_rec.is_some() && crate::attached_mixer::mirror_structure(&app.state) {
        return Some("Stop recording before inserting linked tracks".into());
    }
    if h==MHit::AttachedInspector{crate::workspace_visibility::toggle(crate::attached_mixer::VISIBILITY);app.invalidate();return None;}
    if let MHit::AttachedPiano(row)=h{return crate::attached_mixer::piano(app,row,false);}
    if let MHit::PlaylistInstrument(row)=h{return crate::playlist_tracks::open_instrument(app,row);}
    if let MHit::PlaylistInstruments(row)=h{return crate::playlist_tracks::instrument_menu(app,row);}
    if let MHit::AttachedSlot(k,_)=h{return hit(app,MHit::SlotName(k));}
    if let MHit::AttachedRecord(row)=h{return crate::attached_mixer::record_lane(app,row);}
    if h == MHit::MixAssistant { crate::mix_assistant::open(app); return None; }
    if h==MHit::AttachPlaylist {crate::attached_mixer::toggle(app);return None;}
    if let MHit::Lock(t) = h { return toggle_lock(app, t); }
    if let MHit::SectionCollapse(n) = h {
        let max = app.bar(crate::app::Scroll::MixerX).map(|bar| bar.max);
        crate::views::mixer::toggle_section(&mut app.state, n, max);
        app.invalidate();
        return None;
    }
    if locked_hit(&app.state, h) { return Some(LOCK_MESSAGE.into()); }
    if let MHit::TrackEq(n) = h {
        select(&mut app.state, n, false);
        crate::mini_eq::open(app);
        return None;
    }
    if let MHit::Led(n)=h && app.alt {
        solo_with(&mut app.state,n,true);
        return None;
    }
    if matches!(h, MHit::InputFormat(_)) && app.audio_rec.is_some() {
        return Some("Stop recording before changing the channel input format".into());
    }
    if h==MHit::MasterAssistant {crate::master_assistant::open(app,false);return None;}
    if h==MHit::MasterAssistantToggle {crate::master_assistant::open(app,true);return None;}
    if h==MHit::Headphones {crate::headphones::open(app);return None;}
    if h==MHit::HeadphonesToggle {crate::headphones::toggle(app);return None;}
    if let MHit::Jump(_, section) = h {
        if let Some(n) = section.target(&app.state) {
            if !crate::views::mixer::mixer_track_docked(&app.state, n) {
                app.scroll_set(crate::app::Scroll::MixerX, crate::views::mixer::channel_offset(&app.state,n));
            }
            app.invalidate();
        }
        return None;
    }
    if let MHit::Disk(t)=h{return app.arm_mixer_disk(t);}
    let (ctrl, shift) = (app.ctrl, app.shift);
    let at = app.mouse;
    let s = &mut app.state;
    match h {
        MHit::AeroDetails => {
            if s.fl_aero {
                crate::settings_file::set_flag(AERO_DETAILS, !crate::settings_file::flag(AERO_DETAILS, false));
                s.cables.borrow_mut().clear();
            }
            None
        }
        MHit::AnalogConsole => {
            if crate::workspace_visibility::shown(crate::analog_console::VISIBILITY) {
                let items = crate::analog_console::menu(s);
                s.playlist.popup = Some(Popup { x: at.0, y: at.1 + 8.0, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
            }
            None
        }
        MHit::AttachedLayout=>{let n=s.selected_mixer;let items=channel_layout_items(s,n,["Standard","Custom strip","Vox strip"]);s.playlist.popup=Some(Popup{x:at.0,y:at.1+12.,items,sub:None,scroll:[0;2],cascade:vec![]});None},
        MHit::PlaylistInstrument(_) | MHit::PlaylistInstruments(_) | MHit::AttachedSendLabel(_) | MHit::AttachedInspector | MHit::AttachedPiano(_) | MHit::AttachPlaylist | MHit::MixAssistant | MHit::AttachedRecord(_) | MHit::AttachedSlot(..) | MHit::AttachedSlotScroll(_)=>None,
        MHit::AttachedSelect(n)=>{select(s,n,false);None},
        MHit::AttachedChannels=>{
            let items=(0..=inserts(s)).filter(|n|track(s,*n).is_some_and(|m|!m.clip_fx)).map(|n|PItem::new(format!("{n}  {}",name(s,n)),Cmd::Mixer(MCmd::AttachedSelect(n))).mark(Mark::Radio(n==s.selected_mixer))).collect();
            s.playlist.popup=Some(Popup{x:at.0,y:at.1,items,sub:None,scroll:[0;2],cascade:vec![]});None
        },
        MHit::TrackEq(_) => None,
        MHit::TrackReceives(n) => {
            let mut items = vec![PItem::head(format!("Receives on {}", name(s,n)))];
            items.extend(inputs(s,n).into_iter().map(|source| {
                let label = if send(s,source,n) == Some(0.0) { format!("{} · Sidechain",name(s,source)) } else { name(s,source) };
                PItem::new(label, Cmd::Mixer(MCmd::AttachedSelect(source)))
            }));
            if items.len() == 1 { items.push(PItem::new("No receives",Cmd::Nothing).off()); }
            s.playlist.popup = Some(Popup{x:at.0,y:at.1,items,sub:None,scroll:[0;2],cascade:vec![]});
            None
        },
        MHit::AttachedRouting | MHit::TrackSends(_) => {
            if let MHit::TrackSends(n) = h { select(s, n, false); }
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
        MHit::Jump(..) | MHit::SectionCollapse(_) | MHit::SectionMenu(_) => None,
        MHit::Strip(n) | MHit::InsertBoundary(n) => {
            if !ctrl&&is_selected(s,n){s.mixer.sel=selected(s);s.selected_mixer=n;}else{select(s,n,ctrl);}
            None
        }
        MHit::SoloSelection => {
            solo(s, s.selected_mixer);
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
            let m = track_mut(s, n)?;
            m.polarity = !m.polarity;
            changed(s);
            None
        }
        MHit::Swap(n) => {
            select(s, n, ctrl);
            let m = track_mut(s, n)?;
            m.swap = !m.swap;
            changed(s);
            None
        }
        MHit::Route(dst) => route(s, dst, ctrl, shift),
        MHit::ConsoleChannel(n) => {
            let mut items = crate::analog_console::capture_submenus(s, n);
            if items.len() == 1 { items = items.remove(0).children; }
            if !items.is_empty() {
                s.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
            }
            None
        }
        MHit::MicPre(n) => {
            if crate::analog_console::preamp_visible() {
                let items = crate::analog_console::capture_menu(s, n, crate::analog_console::CaptureKind::MicPre);
                s.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
            }
            None
        }
        MHit::DriveType(n) => {
            let now=track(s,n)?.strip[6];
            let items=os_dsp::channel_strip::DRIVE_TYPES.iter().enumerate().map(|(i,p)|PItem::new(*p,Cmd::Mixer(MCmd::DriveType(n,i as u8))).mark(Mark::Radio(now==i as u16))).collect();
            s.playlist.popup=Some(Popup{x:at.0,y:at.1,items,sub:None,scroll:[0;2], cascade: Vec::new()});
            None
        }
        MHit::TameMode(n) => {
            let current = track(s, n)?.tame_hard;
            let items = [("Soft", false), ("Hard", true)].into_iter().map(|(label, hard)| {
                PItem::new(label, Cmd::Mixer(MCmd::TameMode(n, hard))).mark(Mark::Radio(hard == current))
            }).collect();
            s.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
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
            let m = track_mut(s, cur)?;
            m.routes.retain(|&r| r != dst);
            m.send_levels.retain(|&(d, _)| d != dst);
            changed(s);
            Some(format!("{} no longer sends to {}", name(s, cur), name(s, dst)))
        }
        MHit::Add => {
            Some(add_undoable_track(s, None).map(|n| format!("Added {}", name(s,n))).unwrap_or_else(|e| e))
        }
        MHit::InsertBefore(n) => {
            if !crate::views::mixer::can_insert_before(s, n) { return None; }
            if group_shift_locked(s, n) { return Some(LOCK_MESSAGE.into()); }
            if s.rec.audio {return Some("Stop the take before inserting mixer tracks".into());}
            Some(add_undoable_track(s,Some(n)).map(|n| format!("Added {}",name(s,n))).unwrap_or_else(|e| e))
        }
        MHit::AddAfter => {
            if group_shift_locked(s, s.selected_mixer + 1) { return Some(LOCK_MESSAGE.into()); }
            Some(add_undoable_track(s, Some(s.selected_mixer + 1)).map(|n| format!("Added {}", name(s,n))).unwrap_or_else(|e| e))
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
        MHit::InputFormat(t) => {
            let previous = track(s, t)?.mono_input;
            crate::history::record(s, "Mixer input format", crate::history::Snap::MixerInputFormat(t, previous));
            track_mut(s, t)?.mono_input = !previous;
            changed(s);
            None
        }
        MHit::InsertList(t) => {
            select(s, t, false);
            let items = user_slots(s, t).filter_map(|k| {
                let name = slot_name(s, t, k)?;
                Some(PItem::new(name, Cmd::Mixer(MCmd::SlotView(k))))
            }).collect();
            s.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
            None
        }
        MHit::GainField(t) => {
            crate::typein::open(s, crate::typein::Target::Fader(t), at);
            None
        }
        MHit::ClearPeaks => {
            for meter in &mut s.mixer.meters { meter.maximum = crate::meters::SILENT; }
            None
        }
        MHit::TrackSlot(t,i) => {
            s.selected_mixer=t;
            if slot_name(s,t,i).is_some() {s.mixer.pending.push(FxReq::Toggle {track:t,slot:i});}
            else {s.playlist.popup=Some(effect_menu(s,i,at.0,at.1));}
            None
        }
        MHit::SlotName(i) => {
            let t = s.selected_mixer;
            if slot_name(s, t, i).is_some() {
                s.mixer.pending.push(FxReq::Toggle { track: t, slot: i });
            } else {
                s.playlist.popup = Some(effect_menu(s, i, at.0, at.1));
            }
            None
        }
        MHit::SlotArrow(i) => {
            let t = s.selected_mixer;
            app.state.playlist.popup = Some(slot_plugin_menu(app, t, i, at));
            None
        }
        MHit::SlotLed(i) => toggle_slot(s, s.selected_mixer, i),
        MHit::Lock(_) | MHit::Scale | MHit::EqGraph | MHit::OpenEq | MHit::EqPosition | MHit::EqBypass => None,
    }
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
pub(crate) const HEADER_APPEARANCE_VISIBILITY: &str = "visible_mixer-button-appearance";
pub(crate) mod meter_appearance;

pub(crate) const CONSOLE_ACTIVITY_VISIBILITY: &str = "visible_mixer-summing-activity";

pub(crate) fn header_appearance(hit: MHit) -> Option<&'static crate::prefs::Combo> {
    use crate::prefs::{MIXER_PLAYLIST_BUTTON, MIXER_ASSISTANT_BUTTON, MIXER_CONSOLE_BUTTON};
    match hit {
        MHit::AttachPlaylist => Some(&MIXER_PLAYLIST_BUTTON),
        MHit::MixAssistant => Some(&MIXER_ASSISTANT_BUTTON),
        MHit::AnalogConsole => Some(&MIXER_CONSOLE_BUTTON),
        _ => None,
    }
}

pub fn right(app: &mut App, h: MHit) -> bool {
    if matches!(h, MHit::ConsoleChannel(_) | MHit::MicPre(_)) {
        app.state.message = hit(app, h);
        app.invalidate();
        return true;
    }
    if let Some(style) = header_appearance(h)
        && crate::workspace_visibility::shown(HEADER_APPEARANCE_VISIBILITY)
    {
        app.pref_menu(style.label, app.mouse.0, app.mouse.1);
        return true;
    }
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
        app.state.playlist.popup = Some(slot_plugin_menu(app, t, i, app.mouse));
        return true;
    }
    let at = app.mouse;
    let s = &mut app.state;
    match h {
        MHit::SectionCollapse(n) | MHit::SectionMenu(n) | MHit::InsertBoundary(n) | MHit::InsertBefore(n)
            if has_separator(s, n) =>
        {
            let mut items = vec![PItem::new("Rename separator...", Cmd::Mixer(MCmd::RenameSeparator(n)))];
            items.extend(crate::advanced_theme::Target::Separator.item(s));
            if !s.vintage_2005 && crate::workspace_visibility::shown(SEPARATOR_ARROW_VISIBILITY) {
                let choices = SeparatorArrow::ALL.into_iter().map(|style| {
                    PItem::new(style.label(), Cmd::Mixer(MCmd::SeparatorArrow(style)))
                        .mark(Mark::Radio(s.mixer.separator_arrow == style))
                }).collect();
                items.push(PItem::sub("Separator arrow style", choices));
            }
            s.playlist.popup = Some(Popup {
                x: at.0, y: at.1,
                items,
                sub: None, scroll: [0; 2], cascade: Vec::new(),
            });
        }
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
        MHit::Led(n) => solo(s, n),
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
            app.state.playlist.popup = Some(slot_plugin_menu(app, t, i, at));
        }
        MHit::SlotScroll => {},
        MHit::AddSlot => { let n=s.selected_mixer;let count=slot_count(s,n).saturating_add(1).min(user_slot_capacity(s,n));s.mixer.slots_shown.insert(n,count);s.mixer.slot_scroll.insert(n,count.saturating_sub(10)); },
        MHit::SlotName(i) => {
            let t = s.selected_mixer;
            if slot_name(s, t, i).is_some() {
                s.mixer.pending.push(FxReq::Show { track: t, slot: i });
            } else {
                s.playlist.popup = Some(effect_menu(s, i, at.0, at.1));
            }
        }
        MHit::SlotLed(i) => {
            // Solo the slot: the track's other slots are bypassed (§7).
            let t = s.selected_mixer;
            if let Some(m) = track_mut(s, t) {
                let only = (0..64).filter(|k|*k!=10).all(|k| m.slot_on[k] == (k == usize::from(i)));
                for k in (0..64).filter(|k|*k!=10) {
                    m.slot_on[k] = only || k == usize::from(i);
                }
                changed(s);
            }
        }
        MHit::Polarity(n) | MHit::Swap(n) => select(s, n, false),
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

pub(crate) fn start_rename(s: &mut State, n: u16, at: (f32, f32)) {
    if locked(s, n) {
        s.message = Some(LOCK_MESSAGE.into());
    } else {
        crate::playlist::start_edit(s, EditTarget::MixerName(n), at);
    }
}

pub(crate) fn rename_track(s: &mut State, n: u16, text: &str) {
    if locked(s, n) { return; }
    let Some(track) = track(s, n) else { return };
    let default = if n == 0 { "Master".to_owned() } else { format!("Insert {n}") };
    let text = text.trim();
    let name = (!text.is_empty() && text != default).then(|| text.to_owned());
    if n > 0 {
        let row = if crate::attached_mixer::active(s) {
            crate::attached_mixer::lane(s, n).filter(|&r| crate::playlist_links::name_output(s, r) == Some(n))
        } else {
            let count = crate::playlist::track_count(s);
            [s.playlist.track, n - 1].into_iter().chain(0..count)
                .find(|&r| r < count && crate::playlist_links::name_output(s, r) == Some(n))
        };
        if let Some(row) = row { return crate::playlist_links::rename_pair(s, row, n, name); }
    }
    if track.name == name { return; }
    let old_name = track.name.clone();
    crate::history::record(s, "Rename mixer track", crate::history::Snap::TrackName(n, old_name));
    if let Some(track) = track_mut(s, n) { track.name = name; }
}

pub(crate) fn section_label(s: &State, n: u16) -> &str {
    track(s, n).and_then(|track| track.separator_name.as_deref()).unwrap_or_default()
}

pub(crate) fn rename_separator(s: &mut State, n: u16, text: &str) {
    if locked(s, n) || !has_separator(s, n) { return; }
    let Some(track) = track(s, n) else { return };
    let text = text.trim();
    let name = (!text.is_empty()).then(|| text.to_owned());
    if track.separator_name == name { return; }
    let before = crate::history::Snap::MixerSeparator(n, track.separator, track.separator_name.clone());
    crate::history::record(s, "Rename mixer separator", before);
    if let Some(track) = track_mut(s, n) {
        track.separator = true;
        track.separator_name = name;
    }
    changed(s);
}

pub(crate) fn set_track_color(s: &mut State, n: u16, color: Option<Rgb>) {
    let tracks = targets(s, n);
    if tracks.iter().any(|&t| locked(s, t)) { return; }
    if let Some(color) = color { crate::rename::remember_color(color); }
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

/// Solo `n` with the tracks it sends to (down to the master) and, for `alt`, the tracks sending into it; back to
/// all on when exactly that set is already the audible one (spec: ui/mixer-track-commands.md §5), or, with "Restore
/// previous state after solo" on, to the states from before the first solo (a solo moved to another track keeps them;
/// spec: ui/settings-choices.md "Miscellaneous").
pub fn solo_with(s: &mut State, n: u16, alt: bool) {
    if locked(s, n) { return; }
    let group=if is_selected(s,n){selected(s)}else{vec![n]};
    let mut keep=Vec::new();for t in group{keep.extend(reach(s,t,true));if alt{keep.extend(reach(s,t,false));}}
    keep.sort_unstable();keep.dedup();
    keep.push(0);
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
pub(crate) fn audible_set(s: &State, keep: &[u16]) -> bool {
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
    let before = crate::mixer_presets::Snapshot::now(s);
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
    crate::history::record(s, "Assign free mixer tracks", crate::history::Snap::MixerState(Box::new(before)));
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
    // An insert can have no audio of its own while its paired lane holds patterns routed elsewhere.
    let mut used_lanes = std::collections::BTreeSet::new();
    if crate::attached_mixer::mirror_structure(s) {
        let p = crate::attached_mixer::projection(s);
        let occupied = crate::playlist::clips(s).iter().map(|clip| clip.track)
            .chain(p.order[..p.lane_count].iter().copied().filter(|&row| {
                crate::playlist::track_info(s,row).is_some_and(|t| t.name.is_some() || t.color.is_some()
                    || t.locked || t.frozen.is_some() || t.grouped || t.folder
                    || t.comp.is_some() || t.mode != os_model::PlaylistTrackMode::Legacy)
            }));
        used_lanes.extend(occupied.filter_map(|row| p.owners.get(usize::from(row)).copied().flatten()));
    }
    let mut gone: Vec<u16> = (last_protected + 1..=n)
        .filter(|t| !used_lanes.contains(t))
        .filter(|&t| !s.project.channels.iter().any(|c| c.mixer_track == t))
        .filter(|&t| track(s, t).is_none_or(|m| {
            m.hardware_output.is_none() && m.input_delays.is_empty() && (non_empty || m.slots.iter().all(Option::is_none))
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
fn add_undoable_track(s:&mut State,at:Option<u16>)->Result<u16, String> {
    if crate::attached_mixer::mirror_structure(s) {
        if s.rec.recording() || !s.mixer.recording.live.is_empty() { return Err("Stop recording before inserting linked tracks".into()); }
        let n = at.unwrap_or_else(|| inserts(s) + 1);
        return crate::attached_mixer::insert_pairs(s, n, 1, None);
    }
    let previous=s.selected_mixer;
    let selection=s.mixer.sel.clone();
    let n=add_track(s,at);
    crate::history::record(s,"Insert mixer track",crate::history::Snap::MixerInsert{n,count:1,remove:true,previous,selection});
    s.mixer.insertion_hover=None;s.mixer.insertion_ready=false;
    Ok(n)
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

pub(crate) fn insert_after_for_action(app: &mut App) -> Result<(), String> {
    let after = app.state.selected_mixer;
    insert_capacity(app, after)?;
    add_undoable_track(&mut app.state, Some(after + 1))?;
    Ok(())
}

pub(crate) fn sidechain_for_action(s: &mut State, from: u16, to: u16) -> Result<(), String> {
    if from == 0 || from == to || track(s, from).is_none() || track(s, to).is_none() {
        return Err("Select a source insert before starting, then add a destination insert.".into());
    }
    if locked(s, from) || locked(s, to) { return Err(LOCK_MESSAGE.into()); }
    if makes_loop(s, from, to) { return Err("The sidechain would create a routing loop.".into()); }
    let before = crate::history::Snap::mixer_routes(s, from).ok_or("Source insert is unavailable")?;
    let selection = std::mem::take(&mut s.mixer.sel);
    s.selected_mixer = from;
    let error = route(s, to, false, true);
    s.selected_mixer = to;
    s.mixer.sel = selection;
    if let Some(error) = error { return Err(error); }
    crate::history::record(s, "Add Mixer sidechain", before);
    Ok(())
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
    if crate::attached_mixer::mirror_structure(s) {
        match crate::attached_mixer::insert_pairs(s, after + 1, count, None) {
            Ok(_) => app.say(format!("Inserted {count} linked tracks")), Err(message) => app.say(message),
        }
        app.invalidate();
        return;
    }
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
    s.mixer.slot_appearance.retain(|(t, _), _| !(n..end).contains(t));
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

/// Renumbers the touched range, excluding removed tracks from sidechain destinations.
fn renumber(s: &mut State, m: &dyn Fn(u16) -> u16, from: u16, to: u16, removed: std::ops::Range<u16>) {
    os_model::midi_patch::remap(&mut s.project.midi_links,|o|match o{os_model::modulation::Owner::Effect(t,k)=>(!removed.contains(&t)).then(||os_model::modulation::Owner::Effect(m(t),k)),_=>Some(o)});
    s.project.plugin_modulation.retain_mut(|p|match p.owner {os_model::modulation::Owner::Effect(t,k)=>if removed.contains(&t){false}else{p.owner=os_model::modulation::Owner::Effect(m(t),k);true},_=>true});
    s.mixer.recording.inputs=std::mem::take(&mut s.mixer.recording.inputs).into_iter().filter(|(t,_)|!removed.contains(t)).map(|(t,i)|(m(t),i)).collect();
    s.mixer.recording.armed=s.mixer.recording.armed.iter().copied().filter(|t|!removed.contains(t)).map(m).collect();
    if let Some(c)=&mut s.mixer.clipboard {
        c.channel.track.index=m(c.channel.track.index);
        c.channel.track.routes.retain(|t| !removed.contains(t));
        c.channel.track.send_levels.retain(|(t, _)| !removed.contains(t));
        c.incoming.retain(|(t, _)| !removed.contains(t));
        for r in &mut c.channel.track.routes {*r=m(*r);}
        for (r,_) in &mut c.channel.track.send_levels {*r=m(*r);}
        for (r,_) in &mut c.incoming {*r=m(*r);}
        c.incoming.sort_unstable_by_key(|&(t, _)| t);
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
    for a in &mut s.project.automations {for t in &mut a.targets {*t=retarget(*t);}}
    for c in &mut s.project.init_controls {c.target=retarget(c.target);}
    for l in &mut s.project.peak_links {l.source=m(l.source);l.target=retarget(l.target);}
    for p in &mut s.project.patterns {for c in &mut p.controls {c.kind=retarget(c.kind);}}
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
    s.selected_mixer = m(s.selected_mixer);
    s.mixer.sel = s.mixer.sel.iter().map(|&t| m(t)).collect();
    s.mixer.slot_appearance = std::mem::take(&mut s.mixer.slot_appearance).into_iter().map(|((t, k), v)| ((m(t), k), v)).collect();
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

/// Stable block movement of the selected inserts, retaining routing and plugin identity.
pub fn reorder_selected(s:&mut State,from:u16,to:u16){
    if locked(s, from) || selected(s).into_iter().any(|t| locked(s, t)) { return; }
 if from==0||to==0||from>inserts(s)||to>inserts(s)||s.rec.audio||s.rec.recording()||!s.mixer.recording.live.is_empty(){return;}
 let mut group=if is_selected(s,from){selected(s)}else{vec![from]};group.retain(|t|*t>0&&*t<=inserts(s));group.sort_unstable();group.dedup();if group.contains(&to){return;}
 let mut order:Vec<_>=(1..=inserts(s)).filter(|t|!group.contains(t)).collect();let Some(at)=order.iter().position(|t|*t==to)else{return};let at=at+usize::from(to>from);order.splice(at..at,group);
 if order.iter().enumerate().any(|(i, &t)| usize::from(t) != i + 1 && group_structure_locked(s, t)) {
    s.message = Some(LOCK_MESSAGE.into());
    return;
 }
 let arrangements=s.project.arrangements.clone();let lanes=s.project.instrument_lanes.clone();
 let mut current:Vec<_>=(1..=inserts(s)).collect();let mut moves=Vec::new();let(mut lo,mut hi)=(inserts(s),1);
 for i in 0..order.len(){if current[i]==order[i]{continue;}let j=current.iter().position(|t|*t==order[i]).unwrap();let(a,b)=((j+1)as u16,(i+1)as u16);moves.push((b,a));reorder(s,a,b,false);let v=current.remove(j);current.insert(i,v);lo=lo.min(a.min(b));hi=hi.max(a.max(b));}
 if !moves.is_empty(){sync_playlist_order(s,lo,hi);moves.reverse();crate::history::record(s,"Move selected mixer tracks",crate::history::Snap::MixerMoves{moves,arrangements,lanes});}
}

/// Reorder linked rows as whole groups. Mixed-instrument rows and unrelated rows stay in place.
fn sync_playlist_order(s:&mut State,lo:u16,hi:u16) {
    if crate::attached_mixer::active(s){return;}
    use os_model::ClipSource;
    for arr in &mut s.project.arrangements {
        let mut blocks:Vec<(usize,usize,Option<u16>)>=Vec::new();
        let mut start=0;
        while start<arr.tracks.len() {
            let mut end=start+1;
            while end<arr.tracks.len() && arr.tracks[end].grouped {end+=1;}
            let mut routes=std::collections::BTreeSet::new();
            if let Some(t)=arr.tracks[start].comp {routes.insert(t);}
            for c in arr.clips.iter().filter(|c|usize::from(c.track)>=start && usize::from(c.track)<end) {
                match c.source {
                    ClipSource::Channel(ch)=>{if let Some(ch)=s.project.channels.iter().find(|v|v.index==ch){routes.insert(ch.mixer_track);}},
                    ClipSource::Pattern(n)=>{if let Some(p)=s.project.patterns.iter().find(|p|p.number==n){for note in &p.notes {if let Some(ch)=s.project.channels.iter().find(|c|c.index==note.channel){routes.insert(ch.mixer_track);}}}},
                }
            }
            for lane in s.project.instrument_lanes.iter().filter(|v|v.1==arr.number && usize::from(v.2)==start) {
                if let Some(ch)=s.project.channels.iter().find(|c|c.index==lane.0) {routes.insert(ch.mixer_track);}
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
        for lane in s.project.instrument_lanes.iter_mut().filter(|v|v.1==arr.number){if let Some(&row)=map.get(lane.2 as usize){lane.2=row;}}
    }
    s.playlist.sel.clear();
}

/// Swaps track `n` with its neighbour (`d` = -1 left, +1 right), §6.1 Move left / right.
fn move_track(s:&mut State,n:u16,d:i32)->Option<String>{let group=if is_selected(s,n){selected(s)}else{vec![n]};let edge=if d<0{*group.iter().filter(|t|**t>0).min().unwrap_or(&n)}else{*group.iter().max().unwrap_or(&n)};let to=edge as i32+d;if to>=1&&to<=inserts(s)as i32{reorder_selected(s,n,to as u16);}None}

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
    let mut snaps = vec![Snap::MidiLinks(s.project.midi_links.clone()),Snap::PeakLinks(s.project.peak_links.clone())];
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

pub const MIXER_DOCK_VISIBILITY: &str = "visible_mixer-docking";

pub(crate) fn supports_docking(s: &State) -> bool {
    !s.vintage_2005 && (traditional(s) || view(s) == WIDE)
}

fn dock_targets(s: &State, n: u16) -> Vec<u16> {
    let last = inserts(s);
    targets(s, n).into_iter().filter(|&t| t > 0 && t <= last && track(s, t).is_some()).collect()
}

pub(crate) fn default_track_menu(s: &State, n: u16, x: f32, y: f32) -> Popup {
    let mut items = vec![PItem::head(format!("Mixer track ({})", name(s, n)))];
    if n > 0 && n <= inserts(s) && supports_docking(s)
        && crate::workspace_visibility::shown(MIXER_DOCK_VISIBILITY)
        && track(s, n).is_some()
    {
        use os_model::MixerDock;
        let tracks = dock_targets(s, n);
        let editable = tracks.iter().all(|&t| !locked(s, t));
        let entries = [("Left", Some(MixerDock::Left)), ("Right", Some(MixerDock::Right)), ("Undocked", None)];
        items.push(PItem::sub("Dock to", entries.into_iter().map(|(label, side)| {
            let active = tracks.iter().all(|&t| track(s, t).is_some_and(|m| m.dock == side));
            let item = PItem::new(label, Cmd::Mixer(MCmd::Dock(n, side))).mark(Mark::Radio(active));
            if editable { item } else { item.off() }
        }).collect()));
    }
    if let Some(item)=crate::channel_icons::menu(s,crate::channel_icons::Target::Mixer(n)){items.push(item);}
    if crate::workspace_visibility::shown(TRACK_COPY_VISIBILITY) {
        let mut copy = vec![PItem::head("Click to copy or drag to a track")];
        copy.extend(TrackCopyMode::ALL.map(|mode| {
            let item = PItem::new(mode.label(), Cmd::Mixer(MCmd::CopyTrack(n, mode)));
            if n == 0 && mode.routing() { item.off() } else { item }
        }));
        items.push(PItem::sub("Copy", copy));
        if let Some(copied) = &s.mixer.clipboard {
            let item = PItem::new("Paste", Cmd::Mixer(MCmd::PasteTrack(n))).key("Ctrl+V");
            items.push(if validate_paste_targets(s, &targets(s, n), copied.mode).is_err() { item.off() } else { item });
        }
    }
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
    let mut colors: Vec<PItem> = vec![PItem::new("Default", mx(MCmd::Color(n, None)))];
    colors.extend(COLORS.iter().map(|&(l, c)| PItem::new(l, mx(MCmd::Color(n, Some(Rgb::new((c >> 16) as u8, (c >> 8) as u8, c as u8)))))));
    colors.push(PItem::new("Custom color...", mx(MCmd::CustomColor(n))));
    let mut items = vec![
        PItem::new("Rename...", mx(MCmd::Rename(n))).key("F2"),
        PItem::new(if targets(s,n).len()>1{"Solo selected tracks"}else{"Solo"},mx(MCmd::Solo(n))),
    ];
    let presets = crate::mixer_presets::items(crate::mixer_presets::Scope::Track(n));
    if !presets.is_empty() { items.push(PItem::menu_group("Track presets", presets)); }
    items.push(PItem::menu_group("Appearance", vec![
        PItem::sub("Change color...", colors),
        PItem::new("Random color", mx(MCmd::RandomColor(n))),
        PItem::new("Separator", mx(MCmd::Separator(n))).mark(Mark::Check(has_separator(s, n))),
    ]));
    let mut strip = vec![
        PItem::sub("Channel Strip mixer", crate::rack_mixer::menu(s,n)),
        PItem::sub("Channel layout", channel_layout_items(s, n, ["Standard (FL-style)", "Custom strip", "Vox (Custom + DS)"])),
    ];
    if crate::workspace_visibility::shown(crate::analog_console::VISIBILITY) {
        strip.extend(crate::analog_console::channel_menu(s, n));
        strip.extend(crate::analog_console::capture_submenus(s, n));
    }
    items.push(PItem::menu_group("Channel strip and console", strip));

    let mut effects = vec![PItem::new("Save effect chain…", mx(MCmd::SaveEffectChain(n)))];
    if crate::workspace_visibility::shown(crate::ara::capture::VISIBILITY) {
        effects.push(PItem::new("Analyze Mixer output in ARA…", mx(MCmd::MixerAra(n))));
    }
    items.push(PItem::menu_group("Effects", effects));

    let mut manage = Vec::new();
    if crate::workspace_visibility::shown(INSERT_MULTIPLE_VISIBILITY) {
        manage.push(PItem::new("Insert Multiple Tracks", mx(MCmd::InsertMultiple(n))));
    }
    manage.extend([
        PItem::new("Reset selected track(s) to default", mx(MCmd::Reset(n))),
        PItem::new("Reset selected track(s) routing", mx(MCmd::ResetRouting(n))),
        {
            let label = if crate::attached_mixer::mirror_structure(s) { "Delete selected inserts and linked tracks" } else { "Delete selected insert(s)" };
            let item=PItem::new(label,mx(MCmd::Delete(n))).key("Delete");
            if targets(s,n).iter().any(|&t|t>0 && t<=inserts(s)){item}else{item.off()}
        },
    ]);
    items.push(PItem::menu_group("Manage tracks", manage));
    items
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

/// Mixer options (title-bar ▸), §6.2.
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
    let mut items = vec![PItem::head("Mixer Options")];
    let presets = crate::mixer_presets::items(crate::mixer_presets::Scope::Mixer);
    if !presets.is_empty() { items.push(PItem::menu_group("Mixer presets", presets)); }
    let mut layout = vec![
        PItem::new("Inspector on left", Cmd::Mixer(MCmd::InspectorLeft)).mark(Mark::Check(inspector_left(s))),
        PItem::sub("Attached inspector layout", attached_inspector_items(s)),
        PItem::new(if crate::attached_mixer::active(s){"Detach from Playlist"}else{"Attach to Playlist"},Cmd::Mixer(MCmd::AttachPlaylist)),
        PItem::new("Detached",Cmd::Mixer(MCmd::Detach)).mark(Mark::Check(s.native_detached.contains(&Win::Mixer))),
    ];
    if crate::workspace_visibility::shown(EFFECTS_PANEL_VISIBILITY) {
        layout.insert(0,PItem::new("Show effects panel",Cmd::Mixer(MCmd::EffectsPanel))
            .mark(Mark::Check(effects_panel_shown())));
    }
    if traditional(s) && !s.vintage_2005 {
        layout.push(PItem::new("Channel inspector", Cmd::Mixer(MCmd::ConsoleInspector))
            .mark(Mark::Check(crate::workspace_visibility::shown(CONSOLE_INSPECTOR))));
    }
    layout.extend(crate::mixer_alt::menu(s));
    items.push(PItem::menu_group("Layout and windows", layout));
    if crate::workspace_visibility::shown(crate::mix_assistant::VISIBILITY) {
        items.push(PItem::new("Mix Assistant…", Cmd::Mixer(MCmd::MixAssistant)));
    }
    if crate::workspace_visibility::shown(crate::analog_console::VISIBILITY) {
        items.push(PItem::sub("Analog Console", crate::analog_console::menu(s)));
    }
    if crate::workspace_visibility::shown(crate::hard_clip::VISIBILITY) {
        items.push(PItem::sub("Clip everything",crate::hard_clip::menu()));
    }
    if crate::workspace_visibility::shown(crate::phase_alignment::VISIBILITY) {
        items.push(crate::phase_alignment::entry());
    }
    items.push(PItem::menu_group("Maintenance", vec![
        PItem::sub("Trim unused tracks", trim_items(s)),
        PItem::new("Remove all (audio editor) instances", Cmd::Mixer(MCmd::RemoveTeslas)),
    ]));
    let mut track = vec![PItem::head(name(s, s.selected_mixer))];
    track.extend(track_items(s, s.selected_mixer));
    items.push(PItem::menu_group("Selected track", track));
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
    let mut items = Vec::new();
    if traditional(s) {
        for (index, label) in TRADITIONAL_LAYOUTS {
            let visibility = match index {
                ULTRA_COMPACT_LAYOUT => Some(ULTRA_COMPACT_VISIBILITY),
                ALT_1_LAYOUT => Some(ALT_1_VISIBILITY),
                ALT_2_LAYOUT => Some(ALT_2_VISIBILITY),
                _ => None,
            };
            if visibility.is_some_and(|key| !crate::workspace_visibility::shown(key)) {
                continue;
            }
            let mode = TRADITIONAL + index;
            items.push(PItem::new(label, Cmd::Mixer(MCmd::Layout(mode)))
                .mark(Mark::Radio(s.mixer.layout == mode)));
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
    if clipboard_can_paste(s, s.selected_mixer, slot) {
        items.insert(0, PItem::new("Paste effect", Cmd::Mixer(MCmd::SlotPaste(slot))));
    }
    if crate::visualizer::visible() {
        items.push(PItem::new(crate::visualizer::LABEL, Cmd::Mixer(MCmd::OpenVisualizer(slot))));
    }
    items.extend(crate::plugin_menu::items(s, crate::plugin_menu::Target::Fx(Some(slot)), false));
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

pub(crate) fn clipboard_can_paste(s: &State, track_id: u16, slot: u8) -> bool {
    crate::workspace_visibility::shown("visible_mixer-effect-clipboard")
        && s.mixer.slot_clipboard.is_some() && !locked(s, track_id)
        && track(s, track_id).and_then(|channel| channel.slots.get(usize::from(slot))).is_some_and(Option::is_none)
}

#[cfg(all(windows, target_pointer_width = "64"))]
fn isolation_items(track: u16, slot: u8, isolated: bool) -> Vec<PItem> {
    let mut items = vec![PItem::new("Run in a separate process", Cmd::Mixer(MCmd::IsolateVst3(track, slot, !isolated))).mark(Mark::Check(isolated))];
    if isolated { items.push(PItem::new("Restart isolated insert", Cmd::Mixer(MCmd::IsolateVst3(track, slot, true)))); }
    items
}

fn legacy_preset_menu(key: usize, mut presets: Vec<PItem>) -> PItem {
    use crate::presets::PCmd;
    if !presets.is_empty() { presets.push(PItem::sep()); }
    presets.push(PItem::new("Browse presets", Cmd::Preset(PCmd::Browse(key))));
    presets.push(PItem::new("Save preset as...", Cmd::Preset(PCmd::SaveAs(key))));
    PItem::sub("Presets", presets)
}

/// The layout editor can configure conditional actions before a matching insert is loaded.
pub(crate) fn slot_menu_catalog(s: &State) -> Vec<PItem> {
    let slot = 0;
    let mut items = default_slot_menu(s, slot, 0., 0.).items;
    #[cfg(all(windows, target_pointer_width = "64"))]
    if crate::workspace_visibility::shown(crate::isolated_vst::VISIBILITY) {
        items.extend(isolation_items(s.selected_mixer, slot, true));
    }
    items.push(legacy_preset_menu(crate::plugins::fx_key(s.selected_mixer, slot), Vec::new()));
    items
}

/// Filled slot ▸ (§7.2).
fn slot_plugin_menu(app: &App, track: u16, slot: u8, (x, y): (f32, f32)) -> Popup {
    if slot_name(&app.state, track, slot).is_none() {
        return effect_menu(&app.state, slot, x, y);
    }
    let mut menu = default_slot_menu(&app.state, slot, x, y);
    let key = crate::plugins::fx_key(track, slot);
    #[cfg(all(windows,target_pointer_width="64"))]
    if crate::workspace_visibility::shown(crate::isolated_vst::VISIBILITY) && app.plugins.descriptor(key).is_some_and(|d| d.format==os_host::Format::Vst3 && d.kind==os_host::Kind::Effect && !crate::project_plugins::is_builtin(&d)) {
        let on=app.plugins.hosted.get(&key).is_some_and(|h|h.isolated);
        menu.items.extend(isolation_items(track, slot, on));
    }
    if app.plugins.descriptor(key).is_some_and(|desc| desc.is_vst2_x86()
        || crate::workspace_visibility::shown(crate::mixer_drag::EFFECT_MENU)) {
        menu.items.push(legacy_preset_menu(key, crate::presets::items(app, key, true)));
    }
    crate::menu_layout::Menu::MixerSlot.popup(menu)
}

#[cfg(test)]
pub fn slot_menu(s: &State, slot: u8, x: f32, y: f32) -> Popup {
    crate::menu_layout::Menu::MixerSlot.popup(default_slot_menu(s, slot, x, y))
}

pub(crate) fn default_slot_menu(s: &State, slot: u8, x: f32, y: f32) -> Popup {
    let n = s.selected_mixer;
    let mx = |c: MCmd| Cmd::Mixer(c);
    let mut items = vec![
        PItem::new("View editor", mx(MCmd::SlotView(slot))),
        PItem::sub("Replace", crate::plugin_menu::items(s, crate::plugin_menu::Target::Fx(Some(slot)), true)),
    ];
    if crate::visualizer_video::available() && track_slot_is_visualizer(s, n, slot) {
        items.insert(0, PItem::new("Export visualizer video...", mx(MCmd::VisualizerVideoOptions(slot))));
    }
    let effect = track(s, n).and_then(|t| t.slots.get(usize::from(slot))).and_then(Option::as_ref);
    let editable = !locked(s, n);
    if effect.is_some() && crate::workspace_visibility::shown("visible_mixer-effect-clipboard") {
        if editable {
            items.push(PItem::new("Cut effect", mx(MCmd::SlotCopy(slot, true))));
        }
        items.push(PItem::new("Copy effect", mx(MCmd::SlotCopy(slot, false))));
    }
    if clipboard_can_paste(s, n, slot) {
        items.push(PItem::new("Paste effect", mx(MCmd::SlotPaste(slot))));
    }
    if editable {
        items.push(slot_appearance_menu(s, slot));
        let position = visible_user_slot_index(s, n, slot) as i32;
        let capacity = user_slot_capacity(s, n) as i32;
        let movement = [(-1, "Move up"), (1, "Move down")].into_iter()
            .filter(|&(delta, _)| (0..capacity).contains(&(position + i32::from(delta))))
            .map(|(delta, label)| PItem::new(label, mx(MCmd::SlotMove(slot, delta))))
            .collect::<Vec<_>>();
        if !movement.is_empty() {
            items.push(PItem::sub("Move effect", movement));
        }
        items.extend(crate::midi_routing::items(s,crate::plugins::fx_key(n,slot)));
        items.extend(crate::plugin_midi::menu_items(&s.project, crate::plugins::fx_key(n, slot)));
        let sidechain = sidechain_items(s, n, slot);
        if sidechain.len() > 1 || slot_sidechain(s, n, slot) != 0 {
            items.push(PItem::sub("Sidechain input", sidechain));
        }
    }
    items.push(PItem::new("Browse parameters", Cmd::Param(crate::params::PCmd::Browse(crate::plugins::fx_key(n, slot)))));
    if editable {
        items.push(PItem::new("Delete...", mx(MCmd::SlotDelete(slot))));
    }
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

fn slot_appearance_menu(s: &State, slot: u8) -> PItem {
    let track = s.selected_mixer;
    let style = s.mixer.slot_appearance.get(&(track, slot));
    let color = style.and_then(|style| style.color);
    let icon = style.and_then(|style| style.icon);
    let cmd = |label, command| PItem::new(label, Cmd::Mixer(command));
    let mut colors = vec![cmd("Default", MCmd::SlotColor(slot, None)).mark(Mark::Radio(color.is_none()))];
    colors.extend(COLORS.iter().map(|&(label, hex)| {
        let choice = Rgb::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
        cmd(label, MCmd::SlotColor(slot, Some(choice))).mark(Mark::Radio(color == Some(choice)))
    }));
    let mut icons = vec![cmd("None", MCmd::SlotIcon(slot, None)).mark(Mark::Radio(icon.is_none()))];
    icons.extend(SlotIcon::CHOICES.into_iter().map(|(choice, label)| {
        cmd(label, MCmd::SlotIcon(slot, Some(choice))).mark(Mark::Radio(icon == Some(choice)))
    }));
    let menu = PItem::sub("Rename, color and icon...", vec![
        cmd("Rename effect...", MCmd::SlotRename(slot)),
        PItem::sub("Change color...", colors),
        PItem::sub("Change icon...", icons),
    ]);
    if slot_name(s, track, slot).is_some() && !locked(s, track) { menu } else { menu.off() }
}

/// The tracks routed into track `n`, in track order: its inputs, numbered from 1 (spec: audio/sidechain.md "Settings").
pub fn inputs(s: &State, n: u16) -> Vec<u16> {
    mixer_inputs(&s.project, n)
}

pub(crate) fn mixer_inputs(p: &os_model::Project, n: u16) -> Vec<u16> {
    let mut ins: Vec<u16> = p.mixer.iter().filter(|m| m.index != 0 && m.index != n && m.routes.contains(&n)).map(|m| m.index).collect();
    ins.sort_unstable();
    ins
}

pub(crate) fn slot_sidechain(s: &State, t: u16, slot: u8) -> usize {
    crate::project_plugins::slot_ports(&s.project, usize::from(t), usize::from(slot)).1
}

pub(crate) const SIDECHAIN_SOURCE_VISIBILITY: &str = "visible_effect-sidechain-source";

/// Sidechain input ▸: "None" and the current track's inputs by name, the slot's choice marked.
pub fn sidechain_items(s: &State, t:u16, slot: u8) -> Vec<PItem> {
    let now = slot_sidechain(s, t, slot);
    let effect = track(s, t).and_then(|m| m.slots.get(usize::from(slot))?.as_ref());
    let automatic = effect.is_some_and(crate::project_plugins::spacer_sidechain_automatic);
    let mut items = Vec::new();
    if effect.is_some_and(crate::project_plugins::is_spacer_slot) {
        items.push(PItem::new("Automatic (single sidechain send)", Cmd::Mixer(MCmd::SlotSidechainAuto(t, slot)))
            .mark(Mark::Radio(automatic)));
    }
    items.push(PItem::new("None", Cmd::Mixer(MCmd::SlotSidechain(t, slot, 0))).mark(Mark::Radio(!automatic && now == 0)));
    for (i, n) in inputs(s, t).into_iter().enumerate() {
        items.push(PItem::new(format!("{}. {}", i + 1, name(s, n)), Cmd::Mixer(MCmd::SlotSidechain(t, slot, i + 1))).mark(Mark::Radio(!automatic && now == i + 1)));
    }
    items
}

// ---------------------------------------------------------------------------------------------------------
// Commands

pub fn run(app: &mut App, c: MCmd) -> Option<String> {
    let s = &app.state;
    let blocked = match c {
        MCmd::Color(t, _) | MCmd::CustomColor(t) | MCmd::RandomColor(t) => targets(s, t).into_iter().any(|t| locked(s, t)),
        MCmd::ChannelLayout(t, _) => targets(s, t).into_iter().filter(|&t| t != 0).any(|t| locked(s, t)),
        MCmd::Rename(t) | MCmd::RenameSeparator(t) | MCmd::MoveLeft(t) | MCmd::MoveRight(t)
        | MCmd::SlotSidechain(t, ..) | MCmd::SlotSidechainAuto(t, _) | MCmd::RecordInput(t, _) | MCmd::EditInputDelay(t) | MCmd::HardwareOutput(t, _) => locked(s, t),
        MCmd::Separator(t) => locked(s, t) || group_structure_locked(s, t),
        MCmd::InsertOne(t) => group_shift_locked(s, t.max(1)),
        MCmd::Reset(t) => reset_blocked(s, &targets(s, t)),
        MCmd::ResetRouting(t) | MCmd::UnrouteTo(t) =>
            targets(s, t).into_iter().any(|t| protected_routes(s, t))
                || matches!(c, MCmd::ResetRouting(_)) && locked(s, 0),
        MCmd::Solo(t) | MCmd::AltSolo(t) | MCmd::TuneSetting(t, ..) | MCmd::DriveType(t, _)
        | MCmd::CompProfile(t, _) | MCmd::TameMode(t, _) | MCmd::ArmDisk(t) | MCmd::AudioEditor(t)
        | MCmd::AudioEditorRecord(t) => locked(s, t),
        MCmd::OpenVisualizer(_) | MCmd::AddEffect(..) | MCmd::SlotDelete(_) | MCmd::SlotMove(..) | MCmd::SlotRename(_)
        | MCmd::SlotColor(..) | MCmd::SlotIcon(..)
        | MCmd::SlotView(_) => locked(s, s.selected_mixer),
        _ => false,
    };
    if blocked { return Some(LOCK_MESSAGE.into()); }
    if let MCmd::ToggleLock(t) = c { return toggle_lock(app, t); }
    if let MCmd::ToggleGroupLock(t) = c { return toggle_group_lock(app, t); }
    if let MCmd::Rack(c)=c{return crate::rack_mixer::run(app,c);}
    if app.audio_rec.is_some()&&matches!(c,MCmd::MoveLeft(_)|MCmd::MoveRight(_)|MCmd::Delete(_)|MCmd::InsertOne(_)|MCmd::Trim{..}){return Some("Stop the take before moving or removing mixer tracks".into());}
    match c {
        #[cfg(all(windows,target_pointer_width="64"))]
        MCmd::IsolateVst3(track,slot,on) => return crate::isolated_vst::switch(app, track, slot, on).err(),
        MCmd::HardClip(c) => return crate::hard_clip::run(app,c).err(),
        MCmd::PhaseAlignment(c) => return crate::phase_alignment::run(app,c).err(),
        MCmd::MixAssistant => { crate::mix_assistant::open(app); return None; }
        MCmd::AnalogConsole(command) => { crate::analog_console::command(app, command); return None; }
        MCmd::InsertMultiple(after) => return ask_insert_tracks(app, after),
        MCmd::Reset(n) => return ask_reset_tracks(app, targets(s, n)),
        MCmd::QuickSidechain(dst)=>return crate::quick_sidechain::run(app,dst),
        MCmd::MixerAra(track) => { crate::ara::capture::menu(app, track); return None; }
        MCmd::CaptureAra(track, ref editor, replace) => return crate::ara::capture::start(app, track, editor, replace).err(),
        MCmd::SaveEffectChain(track) => return crate::plugin_picker::chains::capture(app, track),
        MCmd::CopyTrack(track, mode) => return copy_channel(app, track, mode),
        MCmd::PasteTrack(track) => return paste_channel(app, track),
        MCmd::StatePreset(command) => return crate::mixer_presets::run(app, command),
        MCmd::SlotCopy(slot, cut) => {
            let track = s.selected_mixer;
            if cut && locked(s, track) { return Some(LOCK_MESSAGE.into()); }
            let chain = match crate::plugin_picker::chains::capture_slot(app, track, slot) {
                Ok(chain) => chain,
                Err(error) => return Some(error),
            };
            if cut {
                app.store_builtin_states();
                if let Err(error) = crate::project_plugins::store_hosted(&mut app.state.project, &app.plugins) {
                    return Some(error);
                }
                let s = &mut app.state;
                let snapshot = channel_copy(s, track)?;
                let targets = crate::history::Snap::ClipFxTargets(
                    s.project.automations.clone(), s.project.init_controls.clone(), s.project.peak_links.clone(),
                );
                crate::history::record(s, "Cut effect", crate::history::Snap::Several(vec![
                    crate::history::Snap::MidiLinks(s.project.midi_links.clone()),crate::history::Snap::MixerChannel(Box::new(snapshot)), targets,
                ]));
                clear_slot(s, track, slot);
                changed(s);
            }
            app.state.mixer.slot_clipboard = Some(chain);
            return Some(if cut { "Cut effect".into() } else { "Copied effect".into() });
        }
        MCmd::SlotPaste(slot) => {
            let track_id = s.selected_mixer;
            if locked(s, track_id) { return Some(LOCK_MESSAGE.into()); }
            if track(s, track_id).and_then(|channel| channel.slots.get(usize::from(slot))).is_none_or(Option::is_some) {
                return Some("Choose an empty mixer effect slot".into());
            }
            let chain = s.mixer.slot_clipboard.clone()?;
            crate::plugin_picker::chains::load_into(app, &[chain], track_id, Some(slot));
            return app.state.message.clone();
        }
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
        MCmd::EditInputDelay(t) => {
            if app.audio_rec.is_some() {
                return Some("Stop recording before changing input delay compensation".into());
            }
            if !s.mixer.recording.inputs.contains_key(&t) {
                return Some("Choose an audio input first".into());
            }
            let at = app.mouse;
            crate::playlist::start_edit(&mut app.state, EditTarget::MixerInputDelay(t), at);
            app.invalidate();
            return None;
        }
        MCmd::PlaylistInput(row,i)=>return crate::playlist_tracks::set_input(app,row,i),
        MCmd::PlaylistInstrument(row,id)=>return crate::playlist_tracks::choose_instrument(app,row,id),
        MCmd::PlaylistInstrumentAction(row, id, action) => return crate::playlist_tracks::edit_instrument(app, row, id, action),
        MCmd::ArmDisk(t)=>return app.arm_mixer_disk(t),
        _=>{}
    }
    if let MCmd::Delete(n)=c {return delete_inserts(app,targets(&app.state,n));}
    if let MCmd::Trim{non_empty}=c {return delete_inserts(app,trim_list(&app.state,non_empty));}
    let at = app.mouse;
    let s = &mut app.state;
    if let MCmd::RandomColor(n)=c {
        let snaps=targets(s,n).into_iter().filter_map(|t|track(s,t).map(|m|crate::history::Snap::TrackColor(t,m.color))).collect();
        crate::history::record(s,"Mixer track color",crate::history::Snap::Several(snaps));
    }
    let msg = match c {
        MCmd::AltModules(command) => {
            crate::mixer_alt::run(s, command);
            None
        }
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
        MCmd::RecordingPoint(..)|MCmd::InputMonitoring(..)|MCmd::RecordInput(..)|MCmd::EditInputDelay(_)|MCmd::PlaylistInput(..)|MCmd::PlaylistInstrument(..)|MCmd::PlaylistInstrumentAction(..)|MCmd::ArmDisk(_)|MCmd::ToggleLock(_)|MCmd::ToggleGroupLock(_)=>None,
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
        MCmd::HardClip(_) | MCmd::PhaseAlignment(_) | MCmd::AttachPlaylist | MCmd::MixAssistant | MCmd::AnalogConsole(_) | MCmd::Rack(_) | MCmd::Detach | MCmd::QuickSidechain(_) | MCmd::SaveEffectChain(_) | MCmd::StatePreset(_) | MCmd::MixerAra(_) | MCmd::CaptureAra(..) | MCmd::CopyTrack(..) | MCmd::PasteTrack(_) => None,
        MCmd::ChannelLayout(n,p) => {
            if n==0 {return None;}
            let layout = p.min(2);
            let edits: Vec<_> = targets(s, n).into_iter().filter(|&t| t != 0)
                .filter_map(|t| track(s, t))
                .filter(|track| track.channel_layout != layout)
                .map(|track| (track.index, track.channel_layout))
                .collect();
            if edits.is_empty() { return None; }
            let snapshots = edits.iter().map(|&(t, old)| crate::history::Snap::ChannelLayout(t, old)).collect();
            crate::history::record(s, "Channel layout", crate::history::Snap::Several(snapshots));
            for (t, _) in edits {
                track_mut(s, t).unwrap().channel_layout = layout;
            }
            changed(s);
            None
        }
        MCmd::TameMode(n, hard) => {
            let old = track(s, n)?.tame_hard;
            if old != hard {
                crate::history::record(s, "Tame mode", crate::history::Snap::TameMode(n, old));
                track_mut(s, n)?.tame_hard = hard;
                changed(s);
            }
            None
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
        MCmd::SeparatorArrow(style) => {
            s.mixer.separator_arrow = style;
            crate::prefs::set_text(SEPARATOR_ARROW_SETTING, style.key());
            None
        }
        MCmd::RenameSeparator(n) => {
            if has_separator(s, n) {
                crate::playlist::start_edit(s, EditTarget::MixerSeparatorName(n), at);
            }
            None
        }
        MCmd::Color(n, col) => {
            set_track_color(s, n, col);
            None
        }
        MCmd::CustomColor(n) => {
            crate::patterns::open_name_box(s, crate::patterns::BoxTarget::MixerTrack(n), crate::patterns::box_at_mouse(at));
            if let Some(popup) = &mut s.pat_ui.name_box { popup.palette = true; popup.live_color = true; }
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
        MCmd::AudioEditor(n) => {
            app.audio_editor(n, false);
            return None;
        }
        MCmd::AudioEditorRecord(n) => {
            app.audio_logger(n);
            return None;
        }
        MCmd::RemoveTeslas => return app.ask_remove_teslas(),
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
        MCmd::SelectDest(n) => select_linked(s, n, true),
        MCmd::SelectSources(n) => select_linked(s, n, false),
        MCmd::SelectAll => {
            s.mixer.sel = s.project.mixer.iter().map(|m| m.index).filter(|&t| t <= inserts(s)).collect();
            None
        }
        MCmd::Trim { .. } => unreachable!(),
        MCmd::MoveLeft(n) => move_track(s, n, -1),
        MCmd::Dock(n, dock) => {
            if n == 0 || n > inserts(s) { return None; }
            let tracks = dock_targets(s, n);
            if tracks.iter().any(|&t| locked(s, t)) { return Some(LOCK_MESSAGE.into()); }
            let changes: Vec<_> = tracks.iter().filter_map(|&t| {
                let before = track(s, t)?.dock;
                (before != dock).then_some(crate::history::Snap::MixerDock(t, before))
            }).collect();
            if !changes.is_empty() {
                let label = if tracks.len() == 1 { "Dock mixer track" } else { "Dock mixer tracks" };
                crate::history::record(s, label, crate::history::Snap::Several(changes));
                for t in tracks {
                    if let Some(m) = track_mut(s, t) { m.dock = dock; }
                }
            }
            None
        }
        MCmd::MoveRight(n) => move_track(s, n, 1),
        MCmd::Delete(_) => unreachable!(),
        MCmd::InsertOne(n) => {
            if crate::attached_mixer::mirror_structure(s) { return add_undoable_track(s, Some(n.max(1))).err(); }
            let n = add_track(s, Some(n.max(1)));
            Some(format!("Inserted {}", name(s, n)))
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
            if let Some(track) = track(s, n) {
                let id = track.runtime_id;
                if track.separator || enabled {
                    let before = crate::history::Snap::MixerSeparator(n, track.separator, track.separator_name.clone());
                    crate::history::record(s, "Mixer separator", before);
                }
                s.mixer.collapsed_sections.remove(&id);
                s.mixer.section_motion.remove(&id);
            }
            names.retain(|v| v != &key);
            if let Some(track) = track_mut(s, n) {
                track.separator = enabled;
                track.separator_name = None;
                changed(s);
            }
            crate::prefs::set_text("mixer_separators", &serde_json::to_string(&names).unwrap_or_default());
            None
        }
        MCmd::ConsoleInspector => {
            crate::workspace_visibility::toggle(CONSOLE_INSPECTOR);
            None
        }
        MCmd::InspectorLeft => {
            crate::prefs::set_text("mixer_inspector_left", if inspector_left(s) { "false" } else { "true" });
            Some("Mixer inspector position saved".into())
        }
        MCmd::EffectsPanel => {
            crate::prefs::set_text("mixer_effects_panel_shown",if effects_panel_shown(){"false"}else{"true"});
            s.cables.borrow_mut().clear();
            Some(if effects_panel_shown(){"Mixer effects panel shown"}else{"Mixer effects panel hidden"}.into())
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
        MCmd::Animations(on) => {
            s.cables.get_mut().animate(on);
            crate::app::save_animations(on);
            None
        }
        MCmd::OpenVisualizer(_) | MCmd::VisualizerVideoOptions(_) | MCmd::VisualVideo { .. } => None,
        MCmd::AddEffect(slot, index) => {
            let t = s.selected_mixer;
            let entry = app.plugins.effects.get(index)?;
            if crate::plugins::legacy_only_effect(&entry.desc) {
                return Some("This effect is available only in saved projects".into());
            }
            let nm = entry.desc.name.clone();
            if let Some(copy)=channel_copy(s,t){crate::history::record(s,"Replace effect",crate::history::Snap::MixerChannel(Box::new(copy)));}
            crate::rack_mixer::detach(s,t,slot);
            crate::peak_link::remove_slot(s,t,slot);
            s.project.plugin_modulation.retain(|p|p.owner!=os_model::modulation::Owner::Effect(t,slot));
            if let Some(m) = track_mut(s, t) {
                m.slots[usize::from(slot)] = Some(crate::plugins::new_slot(&nm));
                m.slots_enabled = true;
                m.slot_on[usize::from(slot)] = true;
                m.slot_mix[usize::from(slot)] = 1.0;
            }
            s.mixer.slot_appearance.remove(&(t, slot));
            if user_slot_index(slot)>=9 {s.mixer.slot_scroll.insert(t,user_slot_index(slot).saturating_sub(8));}
            s.mixer.pending.push(FxReq::Create { track: t, slot, index, state: None });
            changed(s);
            None
        }
        MCmd::SlotDelete(slot) => {
            if let Some(copy)=channel_copy(s,s.selected_mixer){crate::history::record(s,"Delete effect",crate::history::Snap::Several(vec![crate::history::Snap::MidiLinks(s.project.midi_links.clone()),crate::history::Snap::MixerChannel(Box::new(copy))]));}
            clear_slot(s, s.selected_mixer, slot);
            changed(s);
            None
        }
        #[cfg(all(windows,target_pointer_width="64"))]
        MCmd::IsolateVst3(..) => unreachable!("process switch handled above"),
        MCmd::SlotCopy(..) | MCmd::SlotPaste(_) => unreachable!("clipboard commands handled above"),
        MCmd::SlotMove(slot, d) => {
            let t = s.selected_mixer;
            let o = visible_user_slot_index(s,t,slot) as i32 + i32::from(d);
            if !(0..user_slot_capacity(s,t) as i32).contains(&o) {
                return None;
            }
            let destination = visible_user_slot(s, t, o as usize);
            move_effect(s, t, slot, destination);
            None
        }
        MCmd::SlotRename(slot) => {
            let t = s.selected_mixer;
            if slot_name(s, t, slot).is_some() {
                crate::playlist::start_edit(s, EditTarget::SlotName(t, slot), at);
            }
            None
        }
        MCmd::SlotColor(slot, color) => {
            edit_slot_appearance(s, (s.selected_mixer, slot), "Change effect color", |style| style.color = color);
            None
        }
        MCmd::SlotIcon(slot, icon) => {
            edit_slot_appearance(s, (s.selected_mixer, slot), "Change effect icon", |style| style.icon = icon);
            None
        }
        MCmd::SlotView(slot) => {
            let t = s.selected_mixer;
            s.mixer.pending.push(FxReq::Toggle { track: t, slot });
            None
        }
        MCmd::SlotSidechain(t, slot, _) | MCmd::SlotSidechainAuto(t, slot) => {
            let port = if let MCmd::SlotSidechain(_, _, port) = c { Some(port) } else { None };
            let effective = port.unwrap_or_else(|| crate::project_plugins::automatic_spacer_input(&s.project, t));
            let sources = inputs(s, t);
            if [slot_sidechain(s, t, slot), effective].into_iter()
                .filter_map(|p| sources.get(p.checked_sub(1)?))
                .any(|&src| group_locked(s, src))
            {
                return Some(LOCK_MESSAGE.into());
            }
            if crate::project_plugins::set_sidechain_selection(&mut s.project, &app.plugins, t, slot, port) {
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
pub(crate) fn targets(s: &State, n: u16) -> Vec<u16> {
    if is_selected(s, n) { selected(s) } else { vec![n] }
}

fn channel_layout_items(s: &State, n: u16, labels: [&'static str; 3]) -> Vec<PItem> {
    let tracks: Vec<_> = targets(s, n).into_iter().filter(|&t| t != 0)
        .filter_map(|t| track(s, t)).collect();
    let editable = n != 0 && !tracks.is_empty() && tracks.iter().all(|t| !locked(s, t.index));
    labels.into_iter().enumerate().map(|(i, label)| {
        let layout = i as u8;
        let selected = !tracks.is_empty() && tracks.iter().all(|t| t.channel_layout == layout);
        let item = PItem::new(label, Cmd::Mixer(MCmd::ChannelLayout(n, layout))).mark(Mark::Radio(selected));
        if editable { item } else { item.off() }
    }).collect()
}

fn rand_seed() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.subsec_nanos())
}

/// Keys while the mixer is in front (§2): F2 rename, Del delete, Alt+Left / Right move, S solo, Alt+S alt solo,
pub(crate) fn channel_copy(s:&State,n:u16)->Option<ChannelCopy> {
    Some(ChannelCopy {modulation:s.project.plugin_modulation.iter().filter(|p|matches!(p.owner,os_model::modulation::Owner::Effect(t,_)if t==n)).cloned().collect(),track:track(s,n)?.clone(),names:s.mixer.slot_appearance.iter().filter_map(|(&(t,k),v)|(t==n).then(||(k,v.clone()))).collect()})
}

pub(crate) fn put_channel(s: &mut State, c: ChannelCopy) {
    let n = c.track.index;
    let Some(dst) = track_mut(s, n) else { return };
    let reload = dst.slots.iter().zip(&c.track.slots).enumerate()
        .filter_map(|(slot, (old, new))| (old != new).then_some(slot as u8))
        .collect::<Vec<_>>();
    *dst = c.track;
    s.project.plugin_modulation.retain(|p|!matches!(p.owner,os_model::modulation::Owner::Effect(t,_)if t==n));
    s.project.plugin_modulation.extend(c.modulation.into_iter().map(|mut p|{if let os_model::modulation::Owner::Effect(_,k)=p.owner{p.owner=os_model::modulation::Owner::Effect(n,k);}p}));
    s.mixer.slot_appearance.retain(|(t, _), _| *t != n);
    s.mixer.slot_appearance.extend(c.names.into_iter().map(|(slot, style)| ((n, slot), style)));
    s.mixer.pending.extend(reload.into_iter().map(|slot| FxReq::Delete { track: n, slot }));
    changed(s);
}

fn capture_track(app: &mut App, n: u16, mode: TrackCopyMode) -> Result<TrackClipboard, String> {
    app.mixer_tick();
    app.params_tick();
    let mut channel = channel_copy(&app.state, n).ok_or("Select a Mixer track")?;
    if mode.plugins() {
        app.store_builtin_states();
        let mut project = app.state.project.clone();
        crate::project_plugins::store_mixer_slots(&mut project, &app.plugins, &[n])?;
        channel.track = project.mixer.into_iter().find(|t| t.index == n).ok_or("Select a Mixer track")?;
    }
    let incoming = app.state.project.mixer.iter()
        .filter(|t| t.index != 0 && t.routes.contains(&n))
        .map(|t| (t.index, crate::mixer_presets::send_level(t, n))).collect();
    Ok(TrackClipboard { channel, incoming, mode })
}

fn copy_channel(app: &mut App, n: u16, mode: TrackCopyMode) -> Option<String> {
    match capture_track(app, n, mode) {
        Ok(copied) => {
            app.state.mixer.clipboard = Some(copied);
            Some(format!("Copied from {}. Right-click a destination and choose Paste.", name(&app.state, n)))
        }
        Err(error) => Some(error),
    }
}

fn paste_channel(app: &mut App, n: u16) -> Option<String> {
    let Some(copied) = app.state.mixer.clipboard.clone() else {
        return Some("Copy a Mixer track or plugin chain first".into());
    };
    let destinations = targets(&app.state, n);
    Some(apply_track_copy(app, &destinations, &copied).unwrap_or_else(|error| error))
}

pub(crate) fn drag_track_copy(app: &mut App, from: u16, to: u16, mode: TrackCopyMode) -> Option<String> {
    let destinations = targets(&app.state, to).into_iter().filter(|&n| n != from).collect::<Vec<_>>();
    if destinations.is_empty() { return None; }
    Some(capture_track(app, from, mode)
        .and_then(|copied| apply_track_copy(app, &destinations, &copied))
        .unwrap_or_else(|error| error))
}

fn validate_paste_targets(s: &State, destinations: &[u16], mode: TrackCopyMode) -> Result<(), String> {
    if destinations.iter().any(|&n| track(s, n).is_none() || n == 0 && mode.routing()) {
        return Err("Choose an insert track for copying Mixer routing".into());
    }
    if destinations.iter().any(|&n| locked(s, n)) {
        return Err(LOCK_MESSAGE.into());
    }
    Ok(())
}

fn apply_track_copy(app: &mut App, destinations: &[u16], copied: &TrackClipboard) -> Result<String, String> {
    use crate::mixer_presets::{input_order, remap_ports, routes_are_valid, set_send};
    let s = &app.state;
    validate_paste_targets(s, destinations, copied.mode)?;
    if app.audio_rec.is_some() || s.rec.audio {
        return Err("Stop the take before pasting a Mixer track".into());
    }
    let mut plan = s.project.mixer.clone();
    if copied.mode.routing() {
        let src = &copied.channel.track;
        if src.routes.iter().any(|&to| to > inserts(s))
            || copied.incoming.iter().any(|&(from, _)| from > inserts(s)) {
            return Err("A copied send refers to a Mixer insert that no longer exists".into());
        }
        for &n in destinations {
            if src.routes.contains(&n) || copied.incoming.iter().any(|&(from, _)| from == n) {
                return Err("Cannot paste this routing here: it would create a feedback loop".into());
            }
            let dst = plan.get_mut(usize::from(n)).filter(|t| t.index == n).ok_or("Choose a Mixer track")?;
            dst.routes.clone_from(&src.routes);
            dst.send_levels.clone_from(&src.send_levels);
            for track in plan.iter_mut().filter(|t| t.index != 0) {
                let input = copied.incoming.iter().find(|(from, _)| *from == track.index);
                set_send(track, n, input.map(|&(_, level)| level));
            }
        }
        if !routes_are_valid(&plan) {
            return Err("Cannot paste this routing here: it would create a feedback loop or invalid send".into());
        }
    }

    let before_inputs = input_order(&s.project.mixer);
    let after_inputs = input_order(&plan);
    let mut affected = Vec::new();
    for (i, (old, new)) in s.project.mixer.iter().zip(&plan).enumerate() {
        let changed = old.routes != new.routes || old.send_levels != new.send_levels
            || before_inputs[i] != after_inputs[i];
        if changed && locked(s, old.index) {
            return Err(LOCK_MESSAGE.into());
        }
        if changed || destinations.contains(&old.index) { affected.push(old.index); }
    }

    app.mixer_tick();
    app.store_builtin_states();
    crate::project_plugins::store_mixer_slots(&mut app.state.project, &app.plugins, &affected)?;
    let source_ports = copied.incoming.iter().map(|(source, _)| *source).collect::<Vec<_>>();
    let mut changes = Vec::new();
    let mut undo = Vec::new();
    for index in affected {
        let old = channel_copy(&app.state, index).ok_or("Choose a Mixer track")?;
        let i = usize::from(index);
        let is_destination = destinations.contains(&index);
        let mut next = if is_destination { copied.merge(&old) } else { old.clone() };
        next.track.routes.clone_from(&plan[i].routes);
        next.track.send_levels.clone_from(&plan[i].send_levels);
        let from_ports = if is_destination && copied.mode.plugins() { &source_ports } else { &before_inputs[i] };
        remap_ports(&mut next.track, from_ports, &after_inputs[i]);
        if old.track != next.track || old.names != next.names || old.modulation != next.modulation {
            undo.push(crate::history::Snap::MixerChannel(Box::new(old)));
            changes.push(next);
        }
    }
    if !crate::plugin_modulation::tracks_fit(&app.state.project,&changes){return Err(crate::plugin_modulation::CAPACITY_MESSAGE.into());}
    if changes.is_empty() { return Ok("The Mixer track already has these settings".into()); }
    crate::history::record(&mut app.state, "Paste Mixer track", crate::history::Snap::Several(undo));
    for change in changes { put_channel(&mut app.state, change); }
    app.mixer_tick();
    app.sync_effects();
    app.sync_wrapped();
    app.sync_native();
    let destination = match destinations {
        [n] => name(&app.state, *n),
        tracks => format!("{} Mixer tracks", tracks.len()),
    };
    Ok(format!("Pasted {} into {destination}", copied.mode.label().to_lowercase()))
}

impl TrackClipboard {
    fn merge(&self, destination: &ChannelCopy) -> ChannelCopy {
        let old = &destination.track;
        let src = &self.channel.track;
        let mut track = if self.mode.settings() { src.clone() } else { old.clone() };
        track.index = old.index;
        track.origin = old.origin;
        track.runtime_id = old.runtime_id;
        track.dock = old.dock;
        track.clip_fx = old.clip_fx;
        track.edit_locked = old.edit_locked;
        track.group_locked = old.group_locked;
        track.separator = old.separator;
        track.separator_name.clone_from(&old.separator_name);
        track.recording.clone_from(&old.recording);
        track.input_delays.clone_from(&old.input_delays);
        track.hardware_output.clone_from(&old.hardware_output);
        track.latency_in = old.latency_in;
        track.latency_out = old.latency_out;
        track.tune_learn = old.tune_learn;
        let effects = if self.mode.plugins() { &self.channel } else { destination };
        track.slots.clone_from(&effects.track.slots);
        track.slot_mix = effects.track.slot_mix;
        track.slot_on = effects.track.slot_on;
        track.slots_enabled = effects.track.slots_enabled;
        track.parametric_pre = effects.track.parametric_pre;
        track.rack_strip.clone_from(&effects.track.rack_strip);
        ChannelCopy { track, names: effects.names.clone(),modulation:effects.modulation.clone() }
    }
}

/// Ctrl+L / Shift+Ctrl+L route the selected channels, Alt+L / Ctrl+Alt+L / Ctrl+A select (spec:
/// ui/mixer-track-commands.md).
pub fn key(app: &mut App, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
    use winit::keyboard::{Key, NamedKey};
    let n = app.state.selected_mixer;
    let letter = |c: &str, l: &str| c.eq_ignore_ascii_case(l);
    if ctrl {
        let msg = match key {
            Key::Character(c) if letter(c,"c") && !alt && !app.shift => copy_channel(app, n, TrackCopyMode::All),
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
        Key::Named(NamedKey::F2) => run(app, MCmd::Rename(n)),
        Key::Named(NamedKey::Delete) => run(app, MCmd::Delete(n)),
        Key::Named(NamedKey::ArrowLeft) if alt => run(app, MCmd::MoveLeft(n)),
        Key::Named(NamedKey::ArrowRight) if alt => run(app, MCmd::MoveRight(n)),
        Key::Named(NamedKey::ArrowLeft) => {
            if n > 0 {
                app.reveal_mixer_track(n - 1);
            }
            None
        }
        Key::Named(NamedKey::ArrowRight) => {
            if n < inserts(&app.state) {
                app.reveal_mixer_track(n + 1);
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

/// Advance Mixer meter and console-activity displays from the same audible frame.
pub fn feed_meters(
    s: &mut State,
    feedback: &[os_engine::engine::MixerFeedback],
    vu: Option<&[[f32; 2]]>,
    now: std::time::Instant,
) -> (Vec<u16>, Vec<u16>, Vec<u16>) {
    // Long gaps (the app was idle) count as one frame, so a meter does not vanish in a single step.
    let elapsed = s.mixer.meter_at.map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32());
    let dt = elapsed.min(0.1);
    s.mixer.meter_at = Some(now);
    let m = &mut s.mixer.meters;
    if m.len() < feedback.len() {
        m.resize(feedback.len(), Default::default());
    }
    let console = s.project.analog_console;
    let show_console = crate::workspace_visibility::shown(CONSOLE_ACTIVITY_VISIBILITY)
        && crate::workspace_visibility::shown("visible_mixer-meters");
    let fade = if show_console { (-elapsed / 0.11).exp() } else { 0.0 };
    let mut moving = false;
    let mut changed = Vec::new();
    let mut console_changed = Vec::new();
    let mut tame_changed = Vec::new();
    let show_tame = crate::workspace_visibility::shown("visible_mixer-meters");
    let tame_decay = (-dt / 0.15).exp();
    for (i, v) in m.iter_mut().enumerate() {
        let before = (v.db, v.hold, v.vu, v.maximum);
        let frame = feedback.get(i).copied().unwrap_or_default();
        moving |= crate::meters::step(v, frame.peaks, dt, &s.mixer.meter_cfg);
        let console_active = show_console && s.project.mixer.get(i).is_some_and(|track| {
            (track.console_capture.is_some() && (i != 0 || console.summing))
                || (console.active_on(track) && console.mix_for(track) > 0)
        });
        let (difference, decay) = if console_active { (frame.console_activity, fade) } else { (0.0, 0.0) };
        if v.feed_console(difference, decay) {
            console_changed.push(i as u16);
        }
        moving |= v.console_brightness != 0;
        let reduction = if show_tame {
            frame.tame_reduction.max(v.tame_reduction * tame_decay)
        } else {
            0.0
        };
        let reduction = if reduction < 0.05 { 0.0 } else { reduction };
        if (v.tame_reduction * 10.).round() != (reduction * 10.).round() {
            tame_changed.push(i as u16);
        }
        v.tame_reduction = reduction;
        moving |= reduction > 0.0;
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
        if before != (v.db, v.hold, v.vu, v.maximum) {
            changed.push(i as u16);
        }
    }
    if !moving {
        s.mixer.meter_at = None;
    }
    (changed, console_changed, tame_changed)
}

impl App {
    /// Mixer slot work on the UI thread (`plugin_tick`): create / open / close / drop hosted effect instances.
    pub(crate) fn mixer_tick(&mut self) {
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
                        self.plugins.added(crate::plugins::fx_key(track, slot));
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
                    if !self.plugins.close_if_open(key) {
                        self.open_fx(track, slot);
                    }
                }
                FxReq::Show { track, slot } => self.open_fx(track, slot),
                FxReq::Delete { track, slot } => {
                    let key = crate::plugins::fx_key(track, slot);
                    self.fx_failed.retain(|&failed| failed != key);
                    self.wrap_failed.retain(|&failed| failed != key);
                    self.native_failed.retain(|&failed| failed != key);
                    self.missing.wrapped.remove(&key);
                    if self.plugins.hosted.contains_key(&key) {
                        self.plugins.drop_key(key);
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
    pub(crate) fn audio_editor(&mut self, t: u16, new: bool) {
        if !new {
            if let Some(k) = first_tesla(&self.state, t) {
                self.state.mixer.pending.push(FxReq::Show { track: t, slot: k });
                return self.invalidate();
            }
        }
        self.add_tesla(t, None);
    }

    /// Open audio editor and record: a Tesla on track `t` set up as an audio logger, as FL's quick load sets Edison
    /// (spec: plugins/tesla/README.md "Recording into Tesla from Lemon Studio"): records on the host's play, for 5
    /// minutes, appended, slaved to the transport, armed.
    pub(crate) fn audio_logger(&mut self, t: u16) {
        self.tesla_for_recording(t, |s| {
            s.rec.when = tesla::state::WHEN_ON_PLAY;
            s.rec.max = AUDIO_LOG_5_MINUTES;
            s.rec.append = true;
            s.rec.slave = true;
            s.rec.armed = true;
        });
    }

    /// A Tesla on track `t` to record into (spec: plugins/tesla/README.md "Recording into Tesla from Lemon Studio"):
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
        let Some(index) = self.plugins.effect_index(TESLA) else {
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
        s.mixer.slot_appearance.remove(&(t, k as u8));
        s.mixer.pending.push(FxReq::Create { track: t, slot: k as u8, index, state });
        changed(s);
        self.invalidate();
        true
    }

    /// Remove all (audio editor) instances (spec: plugins/tesla/README.md "Recording into Tesla from Lemon Studio"):
    /// asks first, since removed slots can't be brought back yet; with none, says so.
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
        if !self.plugins.hosted.contains_key(&key) {
            if track_slot_is_visualizer(&self.state, track, slot) {
                crate::visualizer::open(self, track, slot);
                return;
            }
            self.state.message = Some("This slot's plugin is not hosted (no ML Studio version of it yet)".into());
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
            match info.map(|i| self.plugins.open_window(key, i)) {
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
        self.keep_mixer_track_visible(t);
    }

    pub(crate) fn keep_mixer_track_visible(&mut self, t: u16) {
        let expanded = crate::views::mixer::reveal_section(&mut self.state, t);
        // The master strip is fixed; an insert scrolls into the mixer's last painted view.
        if let Some(bar) = self.bar(crate::app::Scroll::MixerX).filter(|_| t > 0
            && !crate::views::mixer::mixer_track_docked(&self.state, t)) {
            let (left, w) = crate::views::mixer::channel_span(&self.state, t);
            let scroll = self.state.mixer_scroll;
            let position = if left < scroll { left } else { scroll.max(left + w - bar.view) };
            if expanded {
                // The old scrollbar still describes the folded bank.
                self.state.mixer_scroll = position.max(0.0);
            } else if position != scroll {
                self.scroll_set(crate::app::Scroll::MixerX, position);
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
    let name = ui.slot_appearance.get(&(t, k)).and_then(|style| style.label.clone())
        .or_else(|| m.slots.get(usize::from(k))?.as_ref().map(crate::project_plugins::slot_title))?;
    let show_sidechain = crate::workspace_visibility::shown(SIDECHAIN_SOURCE_VISIBILITY);
    let inputs = if show_sidechain { mixer_inputs(p, t) } else { Vec::new() };
    let port = crate::project_plugins::slot_ports(p, usize::from(t), usize::from(k)).1;
    let port = if port <= inputs.len() { port } else { 0 };
    let sidechain = if show_sidechain {
        port.checked_sub(1)
            .and_then(|input| {
                let source = *inputs.get(input)?;
                let label = p.mixer.iter().find(|track| track.index == source)
                    .and_then(|track| track.name.as_deref()).filter(|name| !name.is_empty())
                    .map_or_else(|| format!("Insert {source}"), str::to_owned);
                Some(format!("{}. {label}", input + 1))
            })
    } else {
        None
    };
    Some(crate::plugin_window::ChannelInfo {
        named_midi: crate::midi_routing::strip_labels(p, crate::plugins::fx_key(t, k)),
        quick_sidechain: show_sidechain.then_some((port as u16, inputs.len() as u16)),
        midi: crate::workspace_visibility::shown(crate::plugin_midi::VISIBILITY)
            .then(|| m.slots[usize::from(k)].as_ref().map(|plugin| plugin.midi)).flatten(),
        misc: None,
        sidechain,
        name,
        target: m.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| if t == 0 { "Master".into() } else { format!("Insert {t}") }),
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

    #[test]
    fn analog_console_dropdown_and_advanced_apply_cancel_undo() {
        use crate::analog_console::{Command, Control, Hit};
        let mut a = app();
        a.state.selected_mixer = 1;
        hit(&mut a, MHit::AnalogConsole);
        assert!(a.state.playlist.popup.is_some());
        run(&mut a, MCmd::AnalogConsole(Command::Settings(1)));
        assert!(matches!(a.state.dialogs.last().map(|d| &d.body), Some(crate::dialog::Body::AnalogConsole(_))));
        crate::analog_console::hit(&mut a, Hit::Enabled(true));
        crate::analog_console::hit(&mut a, Hit::Value(Control::ChannelDrive, 55));
        crate::analog_console::hit(&mut a, Hit::Close);
        assert!(!a.state.project.analog_console.enabled);
        assert_eq!(track(&a.state, 1).unwrap().console_drive, None);
        run(&mut a, MCmd::AnalogConsole(Command::Settings(1)));
        crate::analog_console::hit(&mut a, Hit::Enabled(true));
        crate::analog_console::hit(&mut a, Hit::Value(Control::ChannelDrive, 55));
        crate::analog_console::hit(&mut a, Hit::Apply);
        assert!(a.state.project.analog_console.enabled);
        assert_eq!(track(&a.state, 1).unwrap().console_drive, Some(55));
        assert_eq!(crate::history::undo(&mut a.state), Some("Analog Console"));
        assert!(!a.state.project.analog_console.enabled);
        assert_eq!(track(&a.state, 1).unwrap().console_drive, None);
        assert_eq!(crate::history::redo(&mut a.state), Some("Analog Console"));
        assert_eq!(track(&a.state, 1).unwrap().console_drive, Some(55));
    }

    #[test]
    fn analog_console_advanced_cards_and_summing_apply_together() {
        use crate::analog_console::{Command, Hit};
        use crate::app::{Action, Win};
        use crate::dialog::DHit;
        let mut a = app();
        a.state.z = vec![Win::Mixer];
        a.state.selected_mixer = 1;
        track_mut(&mut a.state, 1).unwrap().name = Some("Kick".into());
        let before = a.state.project.clone();
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        a.paint(&mut canvas, None);
        let header = a.hits.iter().find(|h| h.action == Action::Mix(MHit::AnalogConsole)).unwrap().rect;
        a.mouse_move(header.cx(), header.cy());
        hit(&mut a, MHit::AnalogConsole);
        a.paint(&mut canvas, None);
        let pickup = a.state.playlist.popup.as_ref().unwrap();
        let advanced = pickup.items.iter().position(|p| p.cmd == crate::playlist::Cmd::Mixer(MCmd::AnalogConsole(Command::Settings(1)))).unwrap();
        let dir = std::env::var_os("ML_CONSOLE_MODAL_SHOTS").map(std::path::PathBuf::from);
        if let Some(dir) = dir.as_ref() {
            let card = pickup.items.iter().position(|p| p.cmd == crate::playlist::Cmd::Mixer(MCmd::AnalogConsole(Command::Desk(Some(0))))).unwrap();
            assert!(a.hits.iter().any(|h| h.action == Action::PlPopup(card) && h.rect.h >= 38.0));
            canvas.pixmap.save_png(dir.join("analog-console-quick-menu.png")).unwrap();
        }
        a.act(Action::PlPopup(advanced));
        a.paint(&mut canvas, None);
        let has = |app: &App, hit| app.hits.iter().any(|h| h.action == Action::Dlg(DHit::AnalogConsole(hit)));
        assert!(has(&a, Hit::Apply) && has(&a, Hit::Close) && has(&a, Hit::BusMenu));
        assert!(a.hits.iter().filter(|h| matches!(h.action, Action::Dlg(DHit::AnalogConsoleDial(_)))).count() >= 7);
        let Some(dir) = dir else { return; };
        assert!(has(&a, Hit::Desk(Some(0))), "prepared desk cards must be available");
        crate::analog_console::hit(&mut a, Hit::Desk(Some(0)));
        a.paint(&mut canvas, None);
        canvas.pixmap.save_png(dir.join("analog-console-advanced.png")).unwrap();
        crate::analog_console::hit(&mut a, Hit::BusMenu);
        a.paint(&mut canvas, None);
        let bus = a.hits.iter().rev().find_map(|h| match h.action {
            Action::Dlg(DHit::AnalogConsole(Hit::Bus(Some(index)))) => Some(index),
            _ => None,
        }).unwrap();
        crate::analog_console::hit(&mut a, Hit::Bus(Some(bus)));
        assert_eq!(a.state.project, before);
        crate::analog_console::hit(&mut a, Hit::Apply);
        assert_eq!(a.state.project.console_desk.as_ref().unwrap().name, "ML E Desk 400E");
        assert_eq!(track(&a.state, 0).unwrap().console_capture.as_ref().unwrap().name, "ML Tape 821");
        assert_eq!(crate::history::undo(&mut a.state), Some("Analog Console"));
        assert_eq!(a.state.project, before);
        run(&mut a, MCmd::AnalogConsole(Command::Settings(1)));
        let mut small = os_ui::Canvas::new(800, 600, 1.0).unwrap();
        a.paint(&mut small, None);
        let close = a.hits.iter().find(|h| h.action == Action::Dlg(DHit::AnalogConsole(Hit::Close))).unwrap().rect;
        assert!(close.x >= 0.0 && close.right() <= 800.0 && close.y >= 0.0 && close.bottom() <= 600.0);
    }

    #[test]
    fn discord_channel_layout_updates_selected_inserts_in_one_undo() {
        let mut a = app();
        let layout = |a: &App, track_id| track(&a.state, track_id).unwrap().channel_layout;
        a.state.selected_mixer = 1;
        a.state.mixer.sel = vec![2];
        track_mut(&mut a.state, 1).unwrap().channel_layout = 0;
        track_mut(&mut a.state, 2).unwrap().channel_layout = 1;
        let other = layout(&a, 3);
        let steps = a.state.history.done();
        assert!(run(&mut a, MCmd::ChannelLayout(2, 2)).is_none());
        assert_eq!((layout(&a, 1), layout(&a, 2), layout(&a, 3)), (2, 2, other));
        assert_eq!(a.state.history.done(), steps + 1);
        crate::history::undo(&mut a.state).unwrap();
        assert_eq!((layout(&a, 1), layout(&a, 2)), (0, 1));
        crate::history::redo(&mut a.state).unwrap();
        assert_eq!((layout(&a, 1), layout(&a, 2)), (2, 2));
        track_mut(&mut a.state, 2).unwrap().edit_locked = true;
        assert_eq!(run(&mut a, MCmd::ChannelLayout(1, 0)), Some(LOCK_MESSAGE.into()));
        assert_eq!((layout(&a, 1), layout(&a, 2)), (2, 2));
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
        a.state.pat_ui.name_box.as_mut().unwrap().text = "Lead vocal".into();
        crate::patterns::accept(&mut a.state);
        assert_eq!(name(&a.state, 3), "Lead vocal");
        let color = menu.items.iter().find(|item| item.label == "Appearance").unwrap().children
            .iter().flat_map(|item| &item.children)
            .find(|item| item.cmd == Cmd::Mixer(MCmd::CustomColor(3))).unwrap();
        crate::playlist::run(&mut a, color.cmd.clone());
        crate::patterns::hit(&mut a.state, crate::patterns::Hit::EditSwatch(0));
        a.state.pat_ui.name_box.as_mut().unwrap().custom.as_mut().unwrap().1=crate::theme_adjust::hsv(os_ui::Color::rgb(0x237BCD));
        crate::patterns::key(&mut a.state, &Key::Named(NamedKey::Enter), false);
        assert_eq!(track(&a.state, 3).unwrap().color, Some(Rgb::new(0x23, 0x7B, 0xCD)));
        assert_eq!(crate::history::undo(&mut a.state), Some("Mixer track color"));
        assert_eq!(crate::history::undo(&mut a.state), Some("Rename mixer track"));
        assert_eq!(a.state.project, before);
    }

    fn app() -> App {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app
    }

    #[test]
    fn mixer_copy_modes_preserve_every_unselected_part() {
        for mode in TrackCopyMode::ALL {
            let mut app = App::new(None);
            app.state.project = crate::app::test_project();
            let source = track_mut(&mut app.state, 1).unwrap();
            source.name = Some("Source".into());
            source.color = Some(Rgb::new(1, 2, 3));
            source.volume = Some(0.55);
            source.routes = vec![6];
            source.send_levels = vec![(6, 0.6)];
            source.slots[2] = Some(os_model::SlotPlugin { midi: Default::default(), name: "Test Effect".into(), state: vec![1, 2] });
            source.slot_on[2] = false;
            source.slot_mix[2] = 0.71;
            track_mut(&mut app.state, 4).unwrap().routes = vec![1];
            track_mut(&mut app.state, 4).unwrap().send_levels = vec![(1, 0.0)];
            track_mut(&mut app.state, 5).unwrap().routes = vec![2];
            app.state.mixer.slot_appearance.insert((1, 2), "Source effect".into());
            let before = app.state.project.clone();
            let dst = &before.mixer[2];
            assert!(drag_track_copy(&mut app, 1, 2, mode).unwrap().starts_with("Pasted"));
            let after = &app.state.project;
            let settings = if mode.settings() { &before.mixer[1] } else { dst };
            let effects = if mode.plugins() { &before.mixer[1] } else { dst };
            assert_eq!(after.mixer[2].name, settings.name);
            assert_eq!(after.mixer[2].color, settings.color);
            assert_eq!(after.mixer[2].volume, settings.volume);
            assert_eq!(after.mixer[2].slots, effects.slots);
            assert_eq!(after.mixer[2].slot_on, effects.slot_on);
            assert_eq!(after.mixer[2].slot_mix, effects.slot_mix);
            assert_eq!(after.mixer[2].runtime_id, dst.runtime_id);
            assert_eq!(after.mixer[2].routes, if mode.routing() { vec![6] } else { dst.routes.clone() });
            assert_eq!(after.mixer[4].send_levels, if mode.routing() { vec![(1, 0.0), (2, 0.0)] } else { vec![(1, 0.0)] });
            assert_eq!(after.mixer[5].routes.contains(&2), !mode.routing());
            assert_eq!(app.state.mixer.slot_appearance.contains_key(&(2, 2)), mode.plugins());
            assert_eq!(after.channels, before.channels);
            crate::history::undo(&mut app.state);
            assert_eq!(app.state.project, before);
        }
    }

    #[test]
    fn mixer_paste_applies_each_copy_mode_to_selected_tracks_in_one_undo() {
        use winit::keyboard::Key;
        for mode in TrackCopyMode::ALL {
            let mut app = app();
            let source = &mut app.state.project.mixer[1];
            source.volume = Some(0.55);
            source.routes = vec![6];
            source.send_levels = vec![(6, 0.6)];
            source.slots[2] = Some(os_model::SlotPlugin { midi: Default::default(), name: "Test Effect".into(), state: vec![1, 2] });
            app.state.project.mixer[4].routes = vec![1];
            app.state.selected_mixer = 1;
            if mode == TrackCopyMode::All {
                assert!(key(&mut app, &Key::Character("c".into()), true, false));
            } else {
                run(&mut app, MCmd::CopyTrack(1, mode));
            }
            app.state.selected_mixer = 2;
            app.state.mixer.sel = vec![2, 3];
            let before = app.state.project.clone();
            if mode == TrackCopyMode::All {
                assert!(key(&mut app, &Key::Character("v".into()), true, false));
            } else {
                assert!(run(&mut app, MCmd::PasteTrack(3)).unwrap().contains("2 Mixer tracks"));
            }
            let mixer = &app.state.project.mixer;
            for n in [2, 3] {
                assert_eq!(mixer[n].volume, if mode.settings() { Some(0.55) } else { before.mixer[n].volume });
                assert_eq!(mixer[n].slots[2], if mode.plugins() { mixer[1].slots[2].clone() } else { before.mixer[n].slots[2].clone() });
                assert_eq!(mixer[n].routes, if mode.routing() { vec![6] } else { before.mixer[n].routes.clone() });
                assert_eq!(mixer[4].routes.contains(&(n as u16)), mode.routing());
            }
            assert_eq!(mixer[5], before.mixer[5]);
            crate::history::undo(&mut app.state);
            assert_eq!(app.state.project, before);
            if mode.routing() {
                app.state.mixer.sel.push(6);
                assert!(run(&mut app, MCmd::PasteTrack(2)).unwrap().contains("feedback"));
                assert_eq!(app.state.project, before);
            }
        }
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
        src.slots[1]=Some(os_model::SlotPlugin{midi: Default::default(),name:crate::plugins::EQ_FILE_NAME.into(),state:lemon_parametric_eq_2::params::default_state()});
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
        assert_eq!(dst.name,clipboard.channel.track.name);assert_eq!(dst.strip,clipboard.channel.track.strip);
        assert_eq!(dst.routes,vec![6,7]);assert_eq!(dst.send_levels,vec![(6,0.65),(7,0.)]);
        assert_eq!(dst.slots,clipboard.channel.track.slots);assert_eq!(dst.slot_mix,clipboard.channel.track.slot_mix);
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
      let mut a=App::new(None);a.state.project=crate::app::test_project();for m in &mut a.state.project.mixer{m.name=Some(format!("T{}",m.index));m.slots_enabled=true;}a.state.selected_mixer=4;a.state.mixer.sel=vec![2,4];
      hit(&mut a,MHit::Effects(4));assert!(!track(&a.state,2).unwrap().slots_enabled&&!track(&a.state,4).unwrap().slots_enabled);assert_eq!(selected(&a.state).len(),2);crate::history::undo(&mut a.state).unwrap();assert!(track(&a.state,2).unwrap().slots_enabled);
      solo(&mut a.state,4);assert!(track(&a.state,2).unwrap().enabled&&track(&a.state,4).unwrap().enabled&&!track(&a.state,3).unwrap().enabled);solo(&mut a.state,4);assert!(track(&a.state,3).unwrap().enabled);
      a.state.project.channels[0].mixer_track=2;run(&mut a,MCmd::MoveRight(4));let names=|a:&App|(1..=6).map(|n|name(&a.state,n)).collect::<Vec<_>>();assert_eq!(names(&a),vec!["T1","T3","T5","T2","T4","T6"]);assert_eq!(a.state.project.channels[0].mixer_track,4);assert_eq!(selected(&a.state).len(),2);crate::history::undo(&mut a.state).unwrap();assert_eq!(names(&a),vec!["T1","T2","T3","T4","T5","T6"]);assert_eq!(a.state.project.channels[0].mixer_track,2);crate::history::redo(&mut a.state).unwrap();assert_eq!(names(&a),vec!["T1","T3","T5","T2","T4","T6"]);
    }
    #[test]
    fn select_mute_solo() {
        let mut a = app();
        let n = inserts(&a.state);
        assert_eq!(n, 16, "default mixer shows Insert 1-16");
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
        assert_eq!(a.state.pat_ui.name_box.as_ref().map(|e| e.target), Some(crate::patterns::BoxTarget::MixerTrack(7)));
        a.state.pat_ui.name_box.as_mut().unwrap().text = "Drums".into();
        crate::patterns::accept(&mut a.state);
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
            midi: Default::default(),
            name: os_flp::wrapper::WRAPPER.into(), state,
        });
        let before = app.state.project.clone();
        let menu = default_track_menu(&app.state, 3, 0., 0.);
        let item = menu.items.iter().flat_map(|item| &item.children)
            .find(|item| item.label == "Insert Multiple Tracks").unwrap();
        assert!(menu.items.iter().any(|item| item.cmd == Cmd::Mixer(MCmd::Rename(3))));
        crate::settings_file::set_flag(INSERT_MULTIPLE_VISIBILITY, false);
        assert!(!default_track_menu(&app.state, 3, 0., 0.).items.iter().flat_map(|item| &item.children)
            .any(|item| item.cmd == Cmd::Mixer(MCmd::InsertMultiple(3))));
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
        assert_eq!(history::undo(&mut app.state), Some("Insert mixer tracks"));
        assert_eq!(app.state.project, before);
        assert_eq!(selected(&app.state), vec![3, 2]);
        assert_eq!(history::redo(&mut app.state), Some("Insert mixer tracks"));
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
            track.slots[22] = Some(os_model::SlotPlugin { midi: Default::default(), name: "Imported Effect".into(), state: vec![1, n as u8] });
            app.state.mixer.slot_appearance.insert((n, 22), format!("Effect {n}").into());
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
            assert!(!app.state.mixer.slot_appearance.contains_key(&(n, 22)));
        }
        assert_eq!(selected(&app.state), vec![2, 1]);
        assert_eq!(track(&app.state, 3).unwrap(), &before.mixer[3]);
        assert_eq!(crate::history::undo(&mut app.state), Some("Reset Mixer tracks to default"));
        assert_eq!(app.state.project, before);
        assert_eq!(app.state.mixer.slot_appearance[&(2, 22)].label.as_deref(), Some("Effect 2"));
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
        assert!((a.state.mixer_scroll + view - 16.0 * w).abs() < 0.5, "Insert 16 at the right edge: {}", a.state.mixer_scroll);
        a.select_window_track(2);
        assert_eq!((a.state.selected_mixer, a.state.mixer_scroll), (3, 2.0 * w), "Insert 3 at the left edge");
        a.select_window_track(0);
        assert_eq!((a.state.selected_mixer, a.state.mixer_scroll), (0, 2.0 * w), "the master does not scroll");
        // Off: the selection is left alone.
        crate::prefs::set_check(&crate::prefs::AUTO_SELECT_LINKED, false);
        a.select_window_track(3);
        assert_eq!(a.state.selected_mixer, 0);
    }

    #[test]
    fn arrow_selection_reveals_offscreen_mixer_inserts() {
        use winit::keyboard::{Key, NamedKey};
        let mut app = app();
        let slot = crate::app::Win::Mixer.slot().unwrap();
        app.state.wins[slot].maxed = false;
        app.state.wins[slot].rect = os_ui::Rect::new(100., 100., 560., 400.);
        app.state.z = vec![crate::app::Win::Mixer];
        select(&mut app.state, 0, false);
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        for _ in 0..15 {
            assert!(key(&mut app, &Key::Named(NamedKey::ArrowRight), false, false));
        }
        let selected = app.state.selected_mixer;
        let (left, width) = crate::views::mixer::channel_span(&app.state, selected);
        let view = app.bar(crate::app::Scroll::MixerX).unwrap().view;
        assert_eq!(selected, 15);
        assert!(app.state.mixer_scroll > 0.);
        assert!(left + width <= app.state.mixer_scroll + view + 0.5);
        for _ in 0..14 {
            assert!(key(&mut app, &Key::Named(NamedKey::ArrowLeft), false, false));
        }
        assert_eq!(app.state.selected_mixer, 1);
        assert!(app.state.mixer_scroll < 0.5);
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
        assert_eq!(level_text("To Insert 11", 0.0), "To Insert 11: 0%  -INFdB  0.00");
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
        assert_eq!(a.state.project.mixer.len(), len, "Delete reduces the insert count");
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
        track_mut(&mut a.state,5).unwrap().slots[0]=Some(os_model::SlotPlugin{midi: Default::default(),name:wrapper::WRAPPER.into(),state});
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
        track_mut(&mut a.state, 1).unwrap().slots[0] = Some(os_model::SlotPlugin { midi: Default::default(), name: wrapper::WRAPPER.into(), state: wrapper::encode(None, &plugin) });
        let labels = |a: &App| sidechain_items(&a.state, 1, 0).iter().map(|i| (i.label.to_string(), i.mark == Mark::Radio(true))).collect::<Vec<_>>();
        assert_eq!(labels(&a), [("None".into(), true), ("1. Kick".into(), false), ("2. Insert 3".into(), false)]);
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
            assert_eq!(source(&a).as_deref(), Some("2. Insert 3"));
            assert_eq!(fx_info(&a.state.project, &a.state.mixer, key).unwrap().quick_sidechain, Some((2, 2)));
            assert_eq!(crate::app::channel_info(&a.state.project, 0).unwrap().quick_sidechain, Some((0, 0)));
            track_mut(&mut a.state, 3).unwrap().name = Some("Kick Key".into());
            assert_eq!(source(&a).as_deref(), Some("2. Kick Key"));
            crate::workspace_visibility::toggle(SIDECHAIN_SOURCE_VISIBILITY);
            assert_eq!(source(&a), None);
            assert_eq!(crate::project_plugins::slot_ports(&a.state.project, 1, 0), (0, 2));
            crate::workspace_visibility::toggle(SIDECHAIN_SOURCE_VISIBILITY);
        }
        track_mut(&mut a.state, 1).unwrap().slots[1] = Some(os_model::SlotPlugin { midi: Default::default(), name: "Fruity Limiter".into(), state: vec![] });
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

    #[test]
    fn ctrl_l_free_routing_undo_restores_channels_and_insert_names() {
        use winit::keyboard::Key;
        let mut a = app();
        a.state.project.channels[0].mixer_track = 0;
        a.state.project.channels[1].mixer_track = 0;
        a.state.rack.sel = [0, 1].into_iter().collect();
        let channels = a.state.project.channels.clone();
        let mixer = a.state.project.mixer.clone();
        let before = a.state.history.len();
        crate::rack::key(&mut a, &Key::Character("l".into()), true, false);
        assert_ne!(a.state.project.channels, channels);
        let routed = a.state.project.channels.clone();
        let named = a.state.project.mixer.clone();
        assert_eq!(a.state.history.len(), before + 1);
        assert_eq!(crate::history::undo(&mut a.state), Some("Assign free mixer tracks"));
        assert_eq!(a.state.project.channels, channels);
        assert_eq!(a.state.project.mixer, mixer);
        assert!(crate::history::redo(&mut a.state).is_some());
        assert_eq!(a.state.project.channels, routed);
        assert_eq!(a.state.project.mixer, named);
        // The menu path and the shortcut share the same operation.
        let before = a.state.project.channels.clone();
        crate::rack::run(&mut a, crate::rack::RCmd::AssignFree(2));
        assert!(crate::history::undo(&mut a.state).is_some());
        assert_eq!(a.state.project.channels, before);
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
        assert_eq!(name(&a.state, 3), "Insert 3", "the track left keeps its name");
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
        app.state.project = crate::app::test_project();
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
        track_mut(&mut a.state, 12).unwrap().slots[0] = Some(os_model::SlotPlugin { midi: Default::default(), name: "FX".into(), state: Vec::new() });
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
        track_mut(&mut a.state, 1).unwrap().console_capture = Some(os_model::ConsoleCapture {
            name: "Console Black - Mic Pre".into(), model: "{}".into(), input_tenth_db: -239,
        });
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
                let knobs:Vec<_> = a.hits.iter().filter(|h|h.rect.x>=strip.x && h.rect.x<strip.right()).filter(|h|matches!(h.action,Action::Knob(crate::knobs::KnobId::Strip(1,_) | crate::knobs::KnobId::Eq(1,_,_) | crate::knobs::KnobId::MixPan(1) | crate::knobs::KnobId::MixSep(1) | crate::knobs::KnobId::ConsolePreamp(1)))).collect();
                assert!(knobs.len()>=12,"native strip controls and Mic Pre remain available");
                let mic_menu = a.hits.iter().find(|h|h.action==Action::Mix(MHit::MicPre(1))).unwrap();
                let mic_trim = knobs.iter().find(|h|h.action==Action::Knob(crate::knobs::KnobId::ConsolePreamp(1))).unwrap();
                let drive = knobs.iter().find(|h|h.action==Action::Knob(crate::knobs::KnobId::Strip(1, 2))).unwrap();
                assert!(mic_trim.rect.y >= mic_menu.rect.bottom() - 0.1);
                assert!((mic_trim.rect.w - drive.rect.w).abs() < 0.1);
                assert!((mic_trim.rect.h - drive.rect.h).abs() < 0.1);
                assert!((mic_trim.rect.cy() - drive.rect.cy()).abs() < 0.1);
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
        let fx = |name: &str, s: u8| Some(SlotPlugin { midi: Default::default(), name: name.into(), state: vec![s; 4] });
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
    /// plugins/tesla/README.md "Recording into Tesla from Lemon Studio").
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

    /// Remove all (audio editor) instances, in Mixer options and TOOLS > Macros: every Tesla (a project's Edison slots
    /// too) goes after a question; with none, a message (spec: plugins/tesla/README.md "Recording into Tesla from
    /// Lemon Studio").
    #[test]
    fn remove_all_audio_editors_asks_first() {
        let mut a = app();
        a.plugins.effects = crate::plugins::builtin_effects();
        let label = "Remove all (audio editor) instances";
        assert!(options_menu(&a.state, 0.0, 0.0).items.iter().flat_map(|item| &item.children)
            .any(|i| i.label == label && i.enabled));
        assert_eq!(run(&mut a, MCmd::RemoveTeslas).as_deref(), Some("No audio editors in the mixer"));
        a.audio_editor(0, false);
        a.audio_editor(3, false);
        track_mut(&mut a.state, 4).unwrap().slots[2] = Some(os_model::SlotPlugin { midi: Default::default(), name: crate::plugins::EDISON_FILE_NAME.into(), state: Vec::new() });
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
}

pub(crate) const CONSOLE_INSPECTOR: &str = "visible_mixer-traditional-channel-inspector";
pub(crate) const EFFECTS_PANEL_VISIBILITY: &str = "visible_mixer-effects-panel-toggle";

pub(crate) fn effects_panel_shown()->bool {
    crate::prefs::text("mixer_effects_panel_shown").is_none_or(|v|v!="false")
}
pub(crate) fn effects_panel_width()->f32 {if effects_panel_shown(){221.}else{0.}}

pub(crate) fn inspector_left(s: &State) -> bool {
    crate::prefs::text("mixer_inspector_left").map_or(!s.fl_aero, |v| v == "true")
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
pub fn user_slots(s: &State, track: u16) -> impl Iterator<Item = u8> + use<> {
    let assistant = if track == 0 { crate::master_assistant::slot(s) } else { None };
    (0..64u8).filter(move |k| *k != 10 && Some(*k) != assistant)
}

pub fn visible_user_slot(s:&State,t:u16,i:usize)->u8 {
    user_slots(s,t).nth(i).unwrap_or(0)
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
