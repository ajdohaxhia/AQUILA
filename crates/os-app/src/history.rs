// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The project's undo history: one list of named steps for the whole project, oldest first, after "Last reset" (the
//! project as opened or made). An edit records a step holding what it is about to change (`record`); undo and redo
//! swap that with the project's, so a step always holds the other side of itself: the state before it while it is
//! done, the state after it while it is undone. Covered: a pattern's notes, control points and length (the piano roll
//! and the step sequencer), the playlist (`playlist::snapshot`), knob turns, sample loads (`load_sample`), the
//! project's initial values (`crate::init`), and with the playlist, PATTERNS > Split by channel's patterns and ADD's
//! clip channels (`playlist::snapshot_with`). Everything the control plane's commands change (`crate::control`) is
//! covered too: their steps hold the commands that undo them (`Snap::Commands`), as do the interface's edits that go
//! through `control::edit` (the mixer and its faders; the rack's channels added, moved and deleted, FILE ▸ Import ▸
//! MIDI file into the open project among them; the tempo and Settings > Project's values), the plugin parameters
//! Lemon Studio sets (`control::param_set`), those moved in a plugin's own window (`control::param_edit`) and the
//! presets loaded into a plugin from its window or dropped on it (`control::state_edit`). The timebase has a step of
//! its own (`timebase`), which brings back the ticks a lower timebase rounded.
//!
//! The settings of General ▸ Undo history (`crate::prefs`): Maximum undo levels (past it the oldest step goes), Undo
//! knob tweaks, Alternate undo mode (what Ctrl+Z and Ctrl+Alt+Z do), Show undo history in the browser when undoing
//! changes and Show recent changes at the top (the browser's History folder, `views::browser`).
// spec: ui/settings-choices.md "Undo history: the four checks (2026-10-16)"

use std::borrow::Cow;

use os_model::{ControlPoint, Note};

use crate::app::State;
use crate::knobs::KnobId;
use crate::prefs;
use os_session::history as session_history;
pub use session_history::{ChannelControl, History, Run};
pub use session_history::undo_in;

/// The history's first entry: the project as opened or reset.
pub const LAST_RESET: &str = "Last reset";
/// A step-sequencer step click (FL's name).
pub const STEP_SEQ_EDIT: &str = "Step seq edit";
/// A sample loaded into a channel (FL's name; spec: ui/settings-choices.md "Undo history: the four checks").
pub const LOAD_SAMPLE: &str = "Load channel sample(s)";
/// "Create automation clip" (FL's name), with the control's initial value while "Set start values automatically" is
/// on (spec: ui/settings-choices.md "Advanced: Initialize controls automatically").
pub const CREATE_AUTOMATION: &str = "Create automation clip";
/// A chord written by step edit (spec: ui/step-edit.md).
pub const STEP_EDIT: &str = "Step edit";
/// A mixer track's volume fader moved (named like the knobs' steps, "Mixer track panning"; `control::edit_press`).
pub const MIXER_VOLUME: &str = "Mixer track volume";
/// A generator added to the rack (`plugin_menu::add_generator`).
pub const ADD_CHANNEL: &str = "Add channel";
/// Channels deleted from the rack (`rack::delete_step`).
pub const DELETE_CHANNEL: &str = "Delete channel";
/// A value of Settings > Project changed (`timebase`).
pub const PROJECT_SETTINGS: &str = "Project settings";
/// A channel's generator replaced (`plugin_menu::replace_generator`).
pub const REPLACE_CHANNEL: &str = "Replace channel";
/// A mixer track's audio input, output, record source or monitor mode changed (`track_io`).
pub const MIXER_TRACK_IO: &str = "Mixer track audio input / output";

/// What a step changes, as it is on the other side of the step.
#[derive(Debug, Clone, PartialEq)]
pub enum Snap {
    Session(Box<session_history::Snap>),
    MixerDelete(Box<crate::mixer::DeleteSnapshot>),
    MixerState(Box<crate::mixer_presets::Snapshot>),
    AttachedInstrument { generator:Box<Snap>, playlist:Box<crate::playlist::Snapshot>, mixer:Option<Box<crate::mixer::ChannelCopy>>, n:u16, selected:u16 },
    ChannelEnabled(usize,bool),
    /// Permutation to apply, with a channel snapshot only when protecting a shared edit.
    RackOrder(Vec<usize>, Option<Vec<os_model::Channel>>),
    PitchFollow(usize,bool,i32),
    PlaybackDelay(usize, i16),
    MidiOutCcMap(usize, Option<os_model::MidiCcMap>),
    AudioWarps(Vec<os_model::AudioWarp>),
    AudioEdits(Vec<os_model::audio_edit::Document>),
    Vocals(Vec<os_model::vocal::Edit>),
    StackLinks(usize,Vec<u16>),
    ClipFxOwners(Vec<u16>),
    MpeConfig(Vec<(u16,os_model::mpe::Config)>),
    ClipFxTargets(Vec<os_model::Automation>,Vec<os_model::InitControl>,Vec<os_model::PeakLink>),
    StackInstrument(Box<RackSide>,usize,Vec<u8>),
    Tempo(f64),
    RegionSelection(Option<(u32,u32)>),
    Scoring(usize, os_model::timeline::Timeline),
    Ara(usize, Option<String>, Option<Vec<u8>>),
    MixerInsert { n:u16,count:u16,remove:bool,previous:u16,selection:Vec<u16> },
    /// Structural insertion must precede restoring routed channels on redo, and follow their removal on undo.
    WithMixerInsert { insert:Box<Snap>, edit:Box<Snap> },
    MixerMoves { moves:Vec<(u16,u16)>,arrangements:Vec<os_model::Arrangement>,lanes:Vec<(u16,u16,u16,u16)> },
    MixerMove { from:u16,to:u16,arrangements:Vec<os_model::Arrangement>,lanes:Vec<(u16,u16,u16,u16)> },
    SplitOutputs(usize,bool),
    NoteDestination(usize,Option<u16>),
    PluginMidi(usize,os_model::PluginMidiPorts),
    ChannelRoute(usize,u16),
    SampleRoute { sample: Box<Snap>, route: u16, name: Option<String>, auto_instrument: Option<u16>, insert: Option<bool> },
    InstrumentLanes(Vec<(u16,u16,u16,u16)>),
    /// Pattern `number`'s notes, control points and length (the piano roll, the step sequencer).
    Pattern { number: u16, notes: Vec<Note>, controls: Vec<ControlPoint>, length: Option<u32>, loops: (Vec<(u16, u32)>, Option<u32>), midi_warp: Vec<u32> },
    /// One explicitly created pattern and the selection before its creation.
    PatternSlot(u16, Option<Box<os_model::Pattern>>, u16, Option<os_model::ClipSource>),
    /// The playlist (`playlist::capture`).
    Playlist(Box<crate::playlist::Snapshot>),
    ClipPickerOrder(Vec<os_model::ClipSource>),
    /// A knob's value: the model's own for the channel knobs, else the knob's 0..1; `None` for a send with no level
    /// record (at unity), so undo leaves none behind.
    Knob(KnobId, Option<f64>),
    Varispeed(i16, Option<u32>),
    /// Mixer track `.0`'s volume fader (0..1, the fader law; `None`: the track's default).
    Fader(u16, Option<f64>),
    MixerRoutes(u16, Vec<u16>, Vec<(u16, f64)>),
    TrackColor(u16,Option<os_model::Rgb>),
    PianoPartColor(usize, Option<os_model::Rgb>),
    InstrumentIcon(crate::channel_icons::Target,Option<u16>),
    MixerDock(u16, Option<os_model::MixerDock>),
    MidiLinks(Vec<os_model::midi_patch::Link>),
    PluginModulation(Vec<os_model::modulation::Plugin>),
    TrackName(u16, Option<String>),
    SlotAppearance((u16, u8), Option<crate::mixer::SlotAppearance>),
    SourceColor(os_model::ClipSource, Option<os_model::Rgb>, Option<os_model::Rgb>),
    SourceName(os_model::ClipSource, Option<String>),
    CutGroups(u16,u32,u32),
    Effects(u16, bool, bool),
    SlotEnabled(u16, u8, bool),
    EffectOrder(u16, Vec<u8>),
    AllEffects(bool),
    StripProfile(u16,u16),
    TameMode(u16, bool),
    StripBypass(u16,bool),
    DriveType(u16,u16),
    EqPosition(u16,bool),
    MixerInputFormat(u16, bool),
    MixerRecording(u16, os_model::MixerRecording),
    InputDelay(u16, String, Option<i32>),
    HardwareOutput(u16, Option<os_model::HardwareOutput>),
    EqEnabled(u16, bool),
    MixerLock(u16, bool),
    MixerGroupLock(u16, bool),
    MixerSeparator(u16, bool, Option<String>),
    ChannelLayout(u16,u8),
    Tune(u16,[u16;4]),
    TuneEnabled(u16,bool),
    PeakLinks(Vec<os_model::PeakLink>),
    MixerChannel(Box<crate::mixer::ChannelCopy>),
    AnalogConsole(os_model::AnalogConsole),
    ConsoleDesk(Option<os_model::ConsoleDesk>),
    ConsoleCapture(u16, Option<os_model::ConsoleCapture>),
    ConsoleDrive(u16, Option<u8>),
    StripMap(u16, Option<os_model::StripMapping>),
    RackStrips(Vec<crate::mixer::ChannelCopy>),
    /// Parameter `.1` of hosted plugin instance `.0` (normalized), set by Lemon Studio itself (`crate::params`).
    Param(usize, usize, f64),
    /// Mixer track `.0`'s audio input, output, record source and monitor mode (`MixerTrack::audio_in` ...); its armed
    /// state is no part of it (spec: audio/track-io.md §2.3).
    TrackIo(u16, [i32; 4]),
    NativeState(crate::plugin_state_undo::Snapshot),
    /// What a sample load changes on channel `row`: its sample, its name ("Name channels after their sample or plugin"), its root note and its
    /// stretch ("Read sample root note" and "Read sample tempo information", `rack::read_tags`) and its sampler flags
    /// (Keep on disk, "Auto keep long audio on disk").
    Sample { row: usize, path: Option<String>, name: Option<String>, root: u8, stretch: [u32; 4], flags: Option<u32> },
    /// Channel `row` as a sample dropped below the rack's rows made it (`App::sample_to_rack`); `None` while it
    /// doesn't exist. Only the last row comes and goes.
    Channel { row: usize, ch: Option<Box<os_model::Channel>> },
    /// Control `.0`'s entry in the project's initial values; `None` while it isn't in the list (`crate::init`).
    Init(u32, Option<os_model::InitControl>),
    /// All the patterns and the current one (PATTERNS > Split by channel, spec: ui/split-by-channel.md §2).
    Patterns { patterns: Vec<os_model::Pattern>, current: u16 },
    PatternArrangements(Vec<os_model::Arrangement>),
    ScoreArrangement(Vec<os_model::Arrangement>, Option<u16>, bool),
    StaffNotation(usize, Vec<os_model::notation::StaffChange>),
    /// What ADD > Audio clip / Automation clip changes in the rack (`RackSide`).
    Rack(Box<RackSide>),
    /// Several of these in one step, put back last first ("Create automation clip": the playlist and the initial
    /// value).
    Several(Vec<Snap>),
    /// The control plane's commands that take a step back (`control::run`'s undo); applying them gives the commands
    /// for the other way (`swap`).
    Commands(Vec<crate::control::Command>),
    /// The timebase on one side of its change, with the ticks it holds (`Timebase`).
    Timebase(Box<Timebase>),
    /// Settings > Info's text (`project_info`).
    Info(Box<os_model::ProjectInfo>),
    /// A channel on one side of Replace (`Replaced`).
    Replace(Box<Replaced>),
    /// The values of Settings > Project's Time settings, Advanced and Playlist groups (`Settings`).
    Settings(Settings),
    /// A generator inserted higher up the rack (`insert_channel`): the rack on one side (`Rows`, the inserted row its
    /// one row `gone`), and the generator a redo hosts again from its defaults (an index of the available plugins;
    /// `None`: Lemon Sampler, hosted from the channel's settings).
    Insert(Box<Rows>, Option<usize>),
    /// The rack's rows from a row on, with its groups, filter and selection (`Tail`).
    Tail(Box<Tail>),
    /// A generator added at the bottom of the rack (`crate::plugin_menu::add_generator`): the rack's side, and the
    /// generator (an index of the available plugins; `None`: Lemon Sampler, hosted from the channel's settings) that a
    /// redo hosts again, from its defaults.
    Generator(Box<RackSide>, Option<usize>),
    /// The rack on one side of a channel delete (`Rows`).
    Rows(Box<Rows>),
<<<<<<< HEAD
||||||| 1e1823b5
    /// A generator inserted higher up the rack (`insert_channel`): the rack on one side (`Rows`, the inserted row its
    /// one row `gone`), and the generator a redo hosts again from its defaults (an index of the available plugins;
    /// `None`: Lemon Sampler, hosted from the channel's settings).
    Insert(Box<Rows>, Option<usize>),
    /// A channel on one side of Replace (`Replaced`).
    Replace(Box<Replaced>),
    /// The timebase on one side of its change, with the ticks it holds (`Timebase`).
    Timebase(Box<Timebase>),
    /// Settings > Info's text (`project_info`).
    Info(Box<os_model::ProjectInfo>),
    /// Several of these in one step, put back last first ("Create automation clip": the playlist and the initial
    /// value).
    Several(Vec<Snap>),
}

/// The rack's side of ADD > Audio clip / Automation clip (spec: ui/add-clip-channels.md §3): the added channel at `row`
/// (`None` while it doesn't exist; only the last row comes and goes), the rack's filter groups, filter and selection,
/// and the playlist's clip source.
#[derive(Debug, Clone, PartialEq)]
pub struct RackSide {
    pub row: usize,
    pub ch: Option<os_model::Channel>,
    pub groups: Vec<crate::rack::Group>,
    pub filter: crate::rack::Filter,
    pub unsorted_at: Option<usize>,
    pub sel: std::collections::BTreeSet<usize>,
    pub selected: usize,
    pub source: Option<os_model::ClipSource>,
    pub picker: crate::playlist::PickKind,
}

/// The rack's last rows, from row `from` on, with its filter groups, filter and selection: what FILE ▸ Import ▸ MIDI
/// file adds to the open project (spec: ui/midi-files.md §10.7). Rows only come and go at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Tail {
    pub from: usize,
    pub chans: Vec<os_model::Channel>,
    pub groups: Vec<crate::rack::Group>,
    pub filter: crate::rack::Filter,
    pub unsorted_at: Option<usize>,
    pub sel: std::collections::BTreeSet<usize>,
    pub selected: usize,
}

/// Channel `row` on one side of Replace ▸ (`crate::plugin_menu::replace_generator`). Put back, its instrument is hosted
/// as `host` says: (`Plugins::available` index, saved state; no state: from its defaults); `None`: none is, or Lemon
/// Sampler hosts from the channel's settings. `other` is how the other side's is hosted: a swap hands it over, as the
/// instance's state at the swap is out of the history's reach.
#[derive(Debug, Clone, PartialEq)]
pub struct Replaced {
    pub row: usize,
    pub ch: os_model::Channel,
    pub host: Option<(usize, Option<Vec<u8>>)>,
    pub other: Option<(usize, Option<Vec<u8>>)>,
=======
    /// A generator inserted higher up the rack (`insert_channel`): the rack on one side (`Rows`, the inserted row its
    /// one row `gone`), and the generator a redo hosts again from its defaults (an index of the available plugins;
    /// `None`: Lemon Sampler, hosted from the channel's settings).
    Insert(Box<Rows>, Option<usize>),
    /// A channel on one side of Replace (`Replaced`).
    Replace(Box<Replaced>),
    /// The timebase on one side of its change, with the ticks it holds (`Timebase`).
    Timebase(Box<Timebase>),
    /// Settings > Info's text (`project_info`).
    Info(Box<os_model::ProjectInfo>),
    ProjectMerge(Box<crate::project_merge::Snapshot>),
    /// Several of these in one step, put back last first ("Create automation clip": the playlist and the initial
    /// value).
    Several(Vec<Snap>),
}

/// The rack's side of ADD > Audio clip / Automation clip (spec: ui/add-clip-channels.md §3): the added channel at `row`
/// (`None` while it doesn't exist; only the last row comes and goes), the rack's filter groups, filter and selection,
/// and the playlist's clip source.
#[derive(Debug, Clone, PartialEq)]
pub struct RackSide {
    pub modulation: Vec<os_model::modulation::Plugin>,
    pub row: usize,
    pub ch: Option<os_model::Channel>,
    pub groups: Vec<crate::rack::Group>,
    pub filter: crate::rack::Filter,
    pub unsorted_at: Option<usize>,
    pub sel: std::collections::BTreeSet<usize>,
    pub selected: usize,
    pub source: Option<os_model::ClipSource>,
    pub picker: crate::playlist::PickKind,
}

/// The rack's last rows, from row `from` on, with its filter groups, filter and selection: what FILE ▸ Import ▸ MIDI
/// file adds to the open project (spec: ui/midi-files.md §10.7). Rows only come and go at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Tail {
    pub modulation: Vec<os_model::modulation::Plugin>,
    pub from: usize,
    pub chans: Vec<os_model::Channel>,
    pub groups: Vec<crate::rack::Group>,
    pub filter: crate::rack::Filter,
    pub unsorted_at: Option<usize>,
    pub sel: std::collections::BTreeSet<usize>,
    pub selected: usize,
}

/// Channel `row` on one side of Replace ▸ (`crate::plugin_menu::replace_generator`). Put back, its instrument is hosted
/// as `host` says: (`Plugins::available` index, saved state; no state: from its defaults); `None`: none is, or Lemon
/// Sampler hosts from the channel's settings. `other` is how the other side's is hosted: a swap hands it over, as the
/// instance's state at the swap is out of the history's reach.
#[derive(Debug, Clone, PartialEq)]
pub struct Replaced {
    pub modulation: Vec<os_model::modulation::Plugin>,
    pub row: usize,
    pub ch: os_model::Channel,
    pub host: Option<(usize, Option<Vec<u8>>)>,
    pub other: Option<(usize, Option<Vec<u8>>)>,
>>>>>>> ml-new
}

/// The timebase on one side of its change (`timebase`), with the patterns and arrangements at that timebase, so an undo
/// brings back the ticks a lower timebase rounded. The history's other steps follow the timebase (`rescale`); these
/// keep their own.
#[derive(Debug, Clone, PartialEq)]
pub struct Timebase {
    pub ppq: u16,
    pub patterns: Vec<os_model::Pattern>,
    pub arrangements: Vec<os_model::Arrangement>,
}

impl Timebase {
    /// The project's timebase and ticks now.
    pub fn now(s: &State) -> Timebase {
        let p = &s.project;
        Timebase { ppq: p.ppq, patterns: p.patterns.clone(), arrangements: p.arrangements.clone() }
    }
}

/// The rack's side of ADD > Audio clip / Automation clip (spec: ui/add-clip-channels.md §3): the added channel at `row`
/// (`None` while it doesn't exist; only the last row comes and goes), the rack's filter groups, filter and selection,
/// and the playlist's clip source.
#[derive(Debug, Clone, PartialEq)]
pub struct RackSide {
    mixer: Option<Box<crate::mixer::DeleteSnapshot>>,
    auto_inserts: Vec<(u16, u16)>,
    pub modulation: Vec<os_model::modulation::Plugin>,
    pub midi_links: Vec<os_model::midi_patch::Link>,
    pub instrument_lanes: Vec<(u16, u16, u16, u16)>,
    pub row: usize,
    pub ch: Option<os_model::Channel>,
    pub groups: Vec<crate::rack::Group>,
    pub filter: crate::rack::Filter,
    pub unsorted_at: Option<usize>,
    pub sel: std::collections::BTreeSet<usize>,
    pub selected: usize,
    pub source: Option<os_model::ClipSource>,
    pub picker: crate::playlist::PickKind,
}

impl Rows {
    pub(crate) fn mixer_bytes(&self) -> usize { self.mixer.as_ref().map_or(0, |snapshot| snapshot.bytes()) }

    /// The rack as it is now, `full` or not.
    pub fn now(s: &State, full: bool, gone: Vec<usize>, back: Vec<(usize, usize, Vec<u8>)>) -> Rows {
        let (p, r) = (&s.session.project, &s.rack);
        Rows {
            mixer: None,
            auto_inserts: p.mixer.iter().filter_map(|m| m.auto_instrument.map(|owner| (m.index, owner))).collect(),
            midi_links:p.midi_links.clone(),
            modulation:p.plugin_modulation.clone(),
            instrument_lanes: p.instrument_lanes.clone(),
            ara_links: p.mixer.iter().flat_map(|track| {
                track.slots.iter().enumerate().filter_map(|(index, slot)| {
                    let slot = slot.as_ref()?;
                    crate::ara::link_source(slot)?;
                    Some((track.index, index, slot.clone()))
                })
            }).collect(),
            vocal_edits:p.vocal_edits.clone(),
            audio_edits:p.audio_edits.clone(),
            mpe_channels:p.mpe.channels.clone(),
            clip_fx_channels:p.clip_fx_channels.clone(),
            clip_picker_order: p.clip_picker_order.clone(),
            original_values: s.playlist.original_values.clone(),
            full,
            gone,
            back,
            channels: p.channels.clone(),
            patterns: p.patterns.clone(),
            automations: p.automations.clone(),
            arrangements: p.arrangements.clone(),
            init_controls: p.init_controls.clone(),
            groups: r.groups.clone(),
            filter: r.filter,
            unsorted_at: r.unsorted_at,
            sel: r.sel.clone(),
            selected: s.selected_channel,
        }
    }

    /// Puts this side back: the rack's rows now go to this side's (`State::rows_moved` takes the instruments along).
    fn put(self, s: &mut State) {
        let map: Vec<Option<usize>> = if self.full {
            (0..self.channels.len()).filter(|r| !self.gone.contains(r)).map(Some).collect()
        } else {
            let mut k = 0;
            (0..s.project.channels.len())
                .map(|r| {
                    if self.gone.contains(&r) {
                        return None;
                    }
                    k += 1;
                    Some(k - 1)
                })
                .collect()
        };
        let m = |r: usize| map.get(r).copied().flatten();
        let p = &mut s.session.project;
        for track in &mut p.mixer {
            for slot in &mut track.slots {
                if slot.as_ref().and_then(crate::ara::link_source).is_some() {
                    *slot = None;
                }
            }
        }
        for (track, slot, link) in self.ara_links {
            if let Some(track) = p.mixer.iter_mut().find(|m| m.index == track) {
                track.slots[slot] = Some(link);
            }
        }
        p.midi_links=self.midi_links;
        p.plugin_modulation=self.modulation;
        p.vocal_edits=self.vocal_edits;
        p.audio_edits=self.audio_edits;
        p.mpe.channels=self.mpe_channels;
        p.instrument_lanes = self.instrument_lanes;
        p.clip_fx_channels=self.clip_fx_channels;
        p.clip_picker_order = self.clip_picker_order;
        s.playlist.picker_ui.selected.clear();
        s.playlist.picker_ui.stop_previews();
        (p.channels, p.patterns, p.automations) = (self.channels, self.patterns, self.automations);
        (p.arrangements, p.init_controls) = (self.arrangements, self.init_controls);
        s.playlist.original_values = self.original_values;
        (s.rack.groups, s.rack.filter, s.rack.unsorted_at) = (self.groups, self.filter, self.unsorted_at);
        (s.rack.sel, s.selected_channel) = (self.sel, self.selected);
        if m(s.plugin_channel).is_none() {
            s.hide(crate::app::Win::Plugin);
        }
        s.plugin_channel = m(s.plugin_channel).unwrap_or(s.selected_channel);
        s.hosted_rows = s.hosted_rows.iter().filter_map(|&r| m(r)).collect();
        s.sample_loads = std::mem::take(&mut s.sample_loads).into_iter().filter_map(|(r, p)| m(r).map(|r| (r, p))).collect();
        s.pending_open = s.pending_open.and_then(m);
        s.pending_plugin = s.pending_plugin.and_then(|(r, i)| m(r).map(|r| (r, i)));
        s.piano.clear_selection();
        s.playlist.sel.clear();
        s.playlist.hover_clip = None;
        let back = if self.full { self.back } else { Vec::new() };
        s.rows_moved.push((map, back));
        if let Some(mixer) = self.mixer {
            mixer.put(s);
        } else {
            for track in &mut s.project.mixer {
                track.auto_instrument = self.auto_inserts.iter()
                    .find_map(|&(insert, owner)| (insert == track.index).then_some(owner));
            }
        }
        crate::rack::autosize(s);
    }
}

impl Settings {
    /// The project's values now.
    pub fn now(s: &State) -> Settings {
        let p = &s.project;
        Settings {
            bar: p.bar,
            bar_as_signature: p.bar_as_signature,
            panning_law: p.panning_law,
            play_truncated: p.play_truncated,
            auto_crossfades: p.auto_crossfades,
        }
    }
}

impl Tail {
    /// The rows from `from` on as the rack has them now.
    pub fn now(s: &State, from: usize) -> Tail {
        let r = &s.rack;
        Tail {
            modulation:s.project.plugin_modulation.clone(),
            from,
            chans: s.project.channels.get(from..).map(<[os_model::Channel]>::to_vec).unwrap_or_default(),
            groups: r.groups.clone(),
            filter: r.filter,
            unsorted_at: r.unsorted_at,
            sel: r.sel.clone(),
            selected: s.selected_channel,
        }
    }
}

impl RackSide {
    /// Row `row`'s side as the rack has it now.
    pub fn now(s: &State, row: usize) -> RackSide {
        let r = &s.rack;
        RackSide {
            modulation:s.project.plugin_modulation.clone(),
            row,
            ch: s.project.channels.get(row).cloned(),
            groups: r.groups.clone(),
            filter: r.filter,
            unsorted_at: r.unsorted_at,
            sel: r.sel.clone(),
            selected: s.selected_channel,
            source: s.playlist.source,
            picker: s.playlist.picker,
        }
    }
}

fn rescale_pattern(p: &mut os_model::Pattern, from: u16, to: u16) {
    os_model::rescale_midi_warp(&mut p.midi_warp, from, to);
    p.notes.iter_mut().for_each(|n| n.rescale(from, to));
    p.controls.iter_mut().for_each(|c| c.rescale(from, to));
    p.markers.iter_mut().for_each(|m| m.rescale(from, to));
    p.length = p.length.map(|l| os_model::rescale_length(l, from, to));
}

impl Snap {
    pub(crate) fn mixer_routes(s: &State, track: u16) -> Option<Self> {
        let channel = crate::mixer::track(s, track)?;
        Some(Self::MixerRoutes(track, channel.routes.clone(), channel.send_levels.clone()))
    }

    pub fn ara(s:&State,row:usize)->Option<Self>{let c=s.project.channels.get(row)?;Some(Self::Ara(row,c.plugin.clone(),c.plugin_state.clone()))}

    pub fn source_color(s: &State, source: os_model::ClipSource) -> Snap {
        let stored = match source {
            os_model::ClipSource::Channel(id) => s.project.channels.iter().find(|c| c.index == id).and_then(|c| c.rack.stored_color),
            _ => None,
        };
        Snap::SourceColor(source, crate::playlist::source_color(s, source), stored)
    }

    /// Pattern `number` as it is now.
    pub fn pattern(s: &State, number: u16) -> Snap {
        let p = s.project.pattern(number);
        Snap::Pattern {
            number,
            notes: p.map(|p| p.notes.clone()).unwrap_or_default(),
            controls: p.map(|p| p.controls.clone()).unwrap_or_default(),
            length: p.and_then(|p| p.length),
            // Its loops and loop mode (FL's loop edits are steps of this kind).
            loops: p.map_or((Vec::new(), None), |p| (p.loops.clone(), p.loop_mode)),
            midi_warp: p.map(|p| p.midi_warp.clone()).unwrap_or_default(),
        }
    }

    /// Channel `row`'s side of a sample load as it is now (`Snap::Sample`).
    pub fn sample(s: &State, row: usize) -> Option<Snap> {
        let ch = s.project.channels.get(row)?;
        let (path, name) = (ch.sample_path.clone(), ch.name.clone());
        Some(Snap::Sample { row, path, name, root: ch.misc.root, stretch: ch.sound.stretch, flags: ch.sound.sampler_flags })
    }

    pub(crate) fn pattern_slot(s: &State, number: u16) -> Self {
        Self::PatternSlot(
            number,
            s.project.pattern(number).cloned().map(Box::new),
            s.pattern,
            s.playlist.source,
        )
    }

    /// What this covers, as the project has it now.
    fn now(&self, s: &State) -> Snap {
        match self {
            Snap::Session(snapshot) => Snap::Session(Box::new(snapshot.now(&s.session))),
            Snap::MixerDelete(_)=>Snap::MixerDelete(Box::new(crate::mixer::DeleteSnapshot::now(s))),
            Snap::MixerState(_) => Snap::MixerState(Box::new(crate::mixer_presets::Snapshot::now(s))),
            Snap::AttachedInstrument{generator,mixer,n,..}=>Snap::AttachedInstrument{generator:Box::new(generator.now(s)),playlist:Box::new(crate::playlist::capture(s)),mixer:if mixer.is_none(){crate::mixer::channel_copy(s,*n).map(Box::new)}else{None},n:*n,selected:s.selected_mixer},
            Snap::ClipFxTargets(..)=>Snap::ClipFxTargets(s.project.automations.clone(),s.project.init_controls.clone(),s.project.peak_links.clone()),
            Snap::MpeConfig(_)=>Snap::MpeConfig(s.project.mpe.channels.clone()),
            Snap::ClipFxOwners(_)=>Snap::ClipFxOwners(s.project.clip_fx_channels.clone()),
            Snap::StackLinks(row,_)=>Snap::StackLinks(*row,s.project.channels.get(*row).map(|c|c.layer_children.clone()).unwrap_or_default()),
            Snap::StackInstrument(r,index,blob)=>{
                let current=s.project.channels.get(r.row).and_then(|_|s.params.lists.get(&r.row)).and_then(|l|l.plugin.upgrade()).and_then(|p|p.lock().ok()?.save_state()).unwrap_or_else(||blob.clone());
                Snap::StackInstrument(Box::new(RackSide::now(s,r.row)),*index,current)
            },
            Snap::AudioEdits(_)=>Snap::AudioEdits(s.project.audio_edits.clone()),
            Snap::Vocals(_)=>Snap::Vocals(s.project.vocal_edits.clone()),
            Snap::AudioWarps(_)=>Snap::AudioWarps(s.project.audio_warps.clone()),
            Snap::RegionSelection(_) => Snap::RegionSelection(s.project.playlist_loop),
            Snap::Scoring(i, _) => Snap::Scoring(*i, s.project.arrangements.get(*i).map(|a| a.timeline.clone()).unwrap_or_default()),
            Snap::Tempo(_) => Snap::Tempo(s.tempo),
            Snap::MixerInsert{n,count,remove,..}=>Snap::MixerInsert{n:*n,count:*count,remove:!*remove,previous:s.selected_mixer,selection:s.mixer.sel.clone()},
            Snap::WithMixerInsert{insert,edit}=>Snap::WithMixerInsert{insert:Box::new(insert.now(s)),edit:Box::new(edit.now(s))},
            Snap::MixerMoves{moves,..}=>Snap::MixerMoves{moves:moves.iter().rev().map(|(a,b)|(*b,*a)).collect(),arrangements:s.project.arrangements.clone(),lanes:s.project.instrument_lanes.clone()},
            Snap::MixerMove{from,to,..}=>Snap::MixerMove{from:*to,to:*from,arrangements:s.project.arrangements.clone(),lanes:s.project.instrument_lanes.clone()},
            Snap::InstrumentLanes(_)=>Snap::InstrumentLanes(s.project.instrument_lanes.clone()),
            Snap::Ara(row,..) => Self::ara(s,*row).unwrap_or_else(||self.clone()),
            Snap::SourceColor(source, ..) => Snap::source_color(s, *source),
            Snap::SourceName(source, _) => Snap::SourceName(*source, match source {
                os_model::ClipSource::Pattern(n) => s.project.pattern(*n).and_then(|p| p.name.clone()),
                os_model::ClipSource::Channel(n) => s.project.channel(*n).and_then(|c| c.name.clone()),
            }),
            Snap::Pattern { number, .. } => Snap::pattern(s, *number),
            Snap::PatternSlot(number, ..) => Snap::pattern_slot(s, *number),
            Snap::ClipPickerOrder(_) => Snap::ClipPickerOrder(s.project.clip_picker_order.clone()),
            Snap::Playlist(_) => Snap::Playlist(Box::new(crate::playlist::capture(s))),
            Snap::Knob(id, _) => Snap::Knob(*id, knob_value(s, *id)),
            Snap::Varispeed(..) => Snap::Varispeed(s.project.varispeed_cents, s.project.varispeed_tuning_millihz),
            // A track or an instance gone since is left as the step has it (`put` does nothing then).
            Snap::CutGroups(id,_,_) => s.project.channel(*id).map_or_else(||self.clone(),|c| Snap::CutGroups(*id,c.misc.cut,c.misc.cut_by)),
            Snap::TrackColor(t,_) => Snap::TrackColor(*t,crate::mixer::track(s,*t).and_then(|m|m.color)),
            Snap::PianoPartColor(row, _) => Snap::PianoPartColor(*row, s.project.channels.get(*row).and_then(|c| c.rack.piano_part_color)),
            Snap::InstrumentIcon(t,_)=>Snap::InstrumentIcon(*t,crate::channel_icons::get(s,*t)),
            Snap::MixerDock(track, _) => Snap::MixerDock(*track, crate::mixer::track(s, *track).and_then(|m| m.dock)),
            Snap::MidiLinks(_)=>Snap::MidiLinks(s.project.midi_links.clone()),
            Snap::PluginModulation(_)=>Snap::PluginModulation(s.project.plugin_modulation.clone()),
            Snap::TrackName(t, _) => Snap::TrackName(*t, crate::mixer::track(s, *t).and_then(|m| m.name.clone())),
            Snap::SlotAppearance(key, _) => Snap::SlotAppearance(*key, s.mixer.slot_appearance.get(key).cloned()),
            Snap::Fader(t, _) => crate::mixer::track(s, *t).map_or_else(|| self.clone(), |m| Snap::Fader(*t, m.volume)),
            Snap::StripMap(n,_) => Snap::StripMap(*n,crate::rack_mixer::mapped::get(s,*n).cloned()),
            Snap::RackStrips(v) => Snap::RackStrips(v.iter().filter_map(|c|crate::mixer::channel_copy(s,c.track.index)).collect()),
            Snap::EffectOrder(t, slots) => Snap::EffectOrder(*t, slots.iter().rev().copied().collect()),
            Snap::MixerChannel(c) => crate::mixer::channel_copy(s,c.track.index).map(|c|Snap::MixerChannel(Box::new(c))).unwrap_or_else(||self.clone()),
            Snap::AnalogConsole(_) => Snap::AnalogConsole(s.project.analog_console),
            Snap::ConsoleDesk(_) => Snap::ConsoleDesk(s.project.console_desk.clone()),
            Snap::ConsoleCapture(index, _) => Snap::ConsoleCapture(*index, crate::mixer::track(s, *index).and_then(|m| m.console_capture.clone())),
            Snap::ConsoleDrive(index, _) => Snap::ConsoleDrive(*index, crate::mixer::track(s, *index).and_then(|m| m.console_drive)),
            Snap::MixerRoutes(track, ..) => Self::mixer_routes(s, *track).unwrap_or_else(|| self.clone()),
            Snap::ChannelLayout(t,_) => crate::mixer::track(s,*t).map_or_else(||self.clone(),|m|Snap::ChannelLayout(*t,m.channel_layout)),
            Snap::PeakLinks(_)=>Snap::PeakLinks(s.project.peak_links.clone()),
            Snap::TuneEnabled(t,_) => crate::mixer::track(s,*t).map_or_else(||self.clone(),|m|Snap::TuneEnabled(*t,m.tune_enabled)),
            Snap::Tune(t,_) => crate::mixer::track(s,*t).map_or_else(||self.clone(),|m|Snap::Tune(*t,m.tune)),
            Snap::MixerLock(t, _) => Snap::MixerLock(*t, crate::mixer::individually_locked(s, *t)),
            Snap::MixerGroupLock(t, _) => Snap::MixerGroupLock(*t, crate::mixer::group_locked(s, *t)),
            Snap::MixerSeparator(t, ..) => crate::mixer::track(s, *t)
                .map(|m| Snap::MixerSeparator(*t, m.separator, m.separator_name.clone()))
                .unwrap_or_else(|| self.clone()),
            Snap::EqEnabled(t, _) => crate::mixer::track(s, *t).map_or_else(|| self.clone(), |m| Snap::EqEnabled(*t, m.slot_on[usize::from(crate::mini_eq::SLOT)])),
            Snap::MixerInputFormat(t,_) => Snap::MixerInputFormat(*t, crate::mixer::track(s,*t).is_some_and(|m| m.mono_input)),
            Snap::MixerRecording(t,_) => Snap::MixerRecording(*t,crate::recording_pickup::settings(s,*t)),
            Snap::InputDelay(t, key, _) => Snap::InputDelay(
                *t, key.clone(), crate::mixer::track(s, *t).and_then(|m| m.input_delays.get(key).copied()),
            ),
            Snap::HardwareOutput(t, _) => Snap::HardwareOutput(*t, crate::mixer::track(s, *t).and_then(|m| m.hardware_output.clone())),
            Snap::EqPosition(t,_) => crate::mixer::track(s,*t).map_or_else(||self.clone(),|m|Snap::EqPosition(*t,m.parametric_pre)),
            Snap::DriveType(t,_) => crate::mixer::track(s,*t).map_or_else(||self.clone(),|m|Snap::DriveType(*t,m.strip[6])),
            Snap::StripBypass(t,_) => crate::mixer::track(s,*t).map_or_else(||self.clone(),|m|Snap::StripBypass(*t,m.strip_bypassed)),
            Snap::TameMode(t, _) => crate::mixer::track(s, *t).map_or_else(|| self.clone(), |m| Snap::TameMode(*t, m.tame_hard)),
            Snap::StripProfile(t,_) => crate::mixer::track(s,*t).map_or_else(||self.clone(),|m|Snap::StripProfile(*t,m.strip[5])),
            Snap::AllEffects(_) => Snap::AllEffects(s.mixer.all_fx_bypassed),
            Snap::SlotEnabled(t, k, _) => crate::mixer::track(s, *t).and_then(|m| m.slot_on.get(usize::from(*k))).map_or_else(|| self.clone(), |v| Snap::SlotEnabled(*t, *k, *v)),
            Snap::Effects(t, _, _) => crate::mixer::track(s, *t).map_or_else(|| self.clone(), |m| Snap::Effects(*t, m.slots_enabled, s.mixer.all_fx_bypassed)),
            Snap::ChannelEnabled(row,_) => s.project.channels.get(*row).map_or_else(||self.clone(),|c|Snap::ChannelEnabled(*row,c.enabled)),
            Snap::RackOrder(order, _) => Snap::RackOrder(crate::rack::inverse_order(order), s.collaborating.then(|| s.project.channels.clone())),
            Snap::MidiOutCcMap(row, _) => Snap::MidiOutCcMap(*row, s.project.channels.get(*row).and_then(|c| c.midi_out_cc_map.clone())),
            Snap::PlaybackDelay(row, _) => s.project.channels.get(*row).map_or_else(||self.clone(), |c| Snap::PlaybackDelay(*row, c.misc.playback_delay_ms)),
            Snap::PitchFollow(row,..) => s.project.channels.get(*row).map_or_else(||self.clone(),|c|Snap::PitchFollow(*row,c.misc.main_pitch,c.misc.pitch_follow_offset)),
            Snap::NativeState(snapshot) => Snap::NativeState(snapshot.now(s).unwrap_or_else(|| snapshot.clone())),
            Snap::Param(key, i, _) => crate::params::edit_value(s, *key, *i).map_or_else(|| self.clone(), |v| Snap::Param(*key, *i, v)),
            Snap::TrackIo(t, _) => crate::mixer::track(s, *t).map_or_else(|| self.clone(), |m| Snap::TrackIo(*t, track_io_of(m))),
            // A channel gone since is left as the step has it (`put` does nothing then).
            Snap::Sample { row, .. } => Snap::sample(s, *row).unwrap_or_else(|| self.clone()),
            Snap::Channel { row, .. } => Snap::Channel { row: *row, ch: s.project.channels.get(*row).cloned().map(Box::new) },
            Snap::Init(t, _) => Snap::Init(*t, crate::init::entry(s, *t)),
            Snap::PatternArrangements(_) => Snap::PatternArrangements(s.project.arrangements.clone()),
            Snap::ScoreArrangement(..) => Snap::ScoreArrangement(s.project.arrangements.clone(), s.project.current_arrangement, s.song_mode),
            Snap::StaffNotation(i, _) => Snap::StaffNotation(*i, s.project.arrangements.get(*i)
                .map(|a| a.staff_notation.clone()).unwrap_or_default()),
            Snap::Patterns { .. } => Snap::Patterns { patterns: s.project.patterns.clone(), current: s.pattern },
            Snap::Rack(r) => Snap::Rack(Box::new(RackSide::now(s, r.row))),
            Snap::Tail(t) => Snap::Tail(Box::new(Tail::now(s, t.from))),
            Snap::Generator(r, g) => Snap::Generator(Box::new(RackSide::now(s, r.row)), *g),
            Snap::Settings(_) => Snap::Settings(Settings::now(s)),
            // The other side of the delete, with the instruments kept for the next undo.
            Snap::Rows(r) => {
                let mut next = Rows::now(s, !r.full, r.gone.clone(), r.back.clone());
                if r.mixer.is_some() {
                    next.mixer = Some(Box::new(crate::mixer::DeleteSnapshot::now(s)));
                }
                Snap::Rows(Box::new(next))
            },
            Snap::Insert(r, g) => Snap::Insert(Box::new(Rows::now(s, !r.full, r.gone.clone(), Vec::new())), *g),
            // A channel gone since is left as the step has it (`put` does nothing then).
            Snap::Replace(r) => match s.project.channels.get(r.row) {
                Some(ch) => Snap::Replace(Box::new(Replaced { row: r.row, ch: ch.clone(), host: r.other.clone(), other: r.host.clone(), modulation:s.project.plugin_modulation.clone() })),
                None => self.clone(),
            },
            Snap::Timebase(_) => Snap::Timebase(Box::new(Timebase::now(s))),
            Snap::Info(_) => Snap::Info(Box::new(s.project.info.clone())),
            Snap::ProjectMerge(_) => Snap::ProjectMerge(Box::new(crate::project_merge::Snapshot::now(s))),
            Snap::SampleRoute { sample, route, insert, .. } => Snap::SampleRoute {
                sample: Box::new(sample.now(s)), route: *route,
                name: crate::mixer::track(s, *route).and_then(|m| m.name.clone()),
                auto_instrument: crate::mixer::track(s, *route).and_then(|m| m.auto_instrument),
                insert: insert.map(|remove| !remove),
            },
            Snap::NoteDestination(row,_) => Snap::NoteDestination(*row, s.project.channels.get(*row).and_then(|c| c.misc.note_destination)),
            Snap::PluginMidi(key, ports) => Snap::PluginMidi(*key, crate::plugin_midi::ports(&s.project, *key).unwrap_or(*ports)),
            Snap::SplitOutputs(row,_) => Snap::SplitOutputs(*row,s.project.channels.get(*row).is_some_and(|c|c.misc.split_outputs)),
            Snap::ChannelRoute(row,_) => Snap::ChannelRoute(*row,s.project.channels.get(*row).map_or(0,|c|c.mixer_track)),
            Snap::Several(v) => Snap::Several(v.iter().map(|x| x.now(s)).collect()),
            // What each command would put back, as it is now (`swap` applies them).
            Snap::Commands(v) => Snap::Commands(v.iter().map(|c| c.now(s)).collect()),
        }
    }

    /// Whether this holds the playlist (`forget_playlist`).
    fn has_playlist(&self) -> bool {
        match self {
            Snap::Session(s) => s.has_playlist(),
            Snap::Playlist(_) | Snap::AttachedInstrument{..} | Snap::MixerDelete(_) => true,
            Snap::Several(v) => v.iter().any(Snap::has_playlist),
            Snap::WithMixerInsert{edit,..}=>edit.has_playlist(),
            Snap::SampleRoute { sample, .. } => sample.has_playlist(),
            _ => false,
        }
    }

    /// `rescale` for this.
    fn rescale(&mut self, from: u16, to: u16) {
        match self {
            Snap::Session(s) => s.rescale(from, to),
            Snap::MixerDelete(v)=>v.rescale(from,to),
            Snap::Pattern { notes, controls, length, midi_warp, .. } => {
                os_model::rescale_midi_warp(midi_warp, from, to);
                notes.iter_mut().for_each(|n| n.rescale(from, to));
                controls.iter_mut().for_each(|c| c.rescale(from, to));
                *length = length.map(|l| os_model::rescale_length(l, from, to));
            }
            Snap::AttachedInstrument{generator,playlist,..}=>{
                generator.rescale(from,to);
                playlist.0.iter_mut().for_each(|c|c.rescale(from,to));
                playlist.1.iter_mut().for_each(|m|m.rescale(from,to));
                for clips in playlist.2.iter_mut().filter_map(|t|t.frozen.as_mut()){clips.iter_mut().for_each(|c|c.rescale(from,to));}
            }
            Snap::Playlist(p) => {
                p.0.iter_mut().for_each(|c| c.rescale(from, to));
                for clips in p.2.iter_mut().filter_map(|t|t.frozen.as_mut()) {clips.iter_mut().for_each(|c|c.rescale(from,to));}
                p.1.iter_mut().for_each(|m| m.rescale(from, to));
            }
            Snap::PatternArrangements(arrangements) | Snap::ScoreArrangement(arrangements, ..) => {
                for arrangement in arrangements {
                    arrangement.staff_notation.iter_mut().for_each(|c| c.rescale(from, to));
                    arrangement.clips.iter_mut().for_each(|c| c.rescale(from, to));
                    for clips in arrangement.tracks.iter_mut().filter_map(|t| t.frozen.as_mut()) {
                        clips.iter_mut().for_each(|c| c.rescale(from, to));
                    }
                    arrangement.markers.iter_mut().for_each(|m| m.rescale(from, to));
                    arrangement.timeline.rescale(from, to);
                }
            }
            Snap::Patterns { patterns, .. } => {
                for p in patterns {
                    rescale_pattern(p, from, to);
                }
            }
            Snap::PatternSlot(_, pattern, ..) => {
                if let Some(pattern) = pattern {
                    rescale_pattern(pattern, from, to);
                }
            }
            Snap::RegionSelection(range) => *range = range.map(|(a,b)| (os_model::rescale_tick(a,from,to),os_model::rescale_tick(b,from,to))),
            Snap::Scoring(_, timeline) => timeline.rescale(from, to),
            Snap::StaffNotation(_, changes) => changes.iter_mut().for_each(|c| c.rescale(from, to)),
            Snap::Several(v) => v.iter_mut().for_each(|x| x.rescale(from, to)),
            Snap::Commands(v) => v.iter_mut().for_each(|c| c.rescale(from, to)),
            Snap::WithMixerInsert{edit,..}=>edit.rescale(from,to),
            Snap::SampleRoute { sample, .. } => sample.rescale(from, to),
            // A channel or an initial value holds no ticks; a timebase step's are at its own timebase.
            Snap::Knob(..)
            | Snap::TrackIo(..)
            | Snap::Varispeed(..)
            | Snap::ClipFxTargets(..)
            | Snap::MpeConfig(..)
            | Snap::ClipFxOwners(..)
            | Snap::ClipPickerOrder(..)
            | Snap::StackLinks(..)
            | Snap::StackInstrument(..)
            | Snap::Vocals(..)
            | Snap::AudioEdits(..)
            | Snap::AudioWarps(..)
            | Snap::Tempo(..)
            | Snap::MixerInsert{..}
            | Snap::MixerMoves{..}
            | Snap::MixerMove{..}
            | Snap::InstrumentLanes(..)
            | Snap::NoteDestination(..)
            | Snap::PluginMidi(..)
            | Snap::SplitOutputs(..)
            | Snap::ChannelRoute(..)
            | Snap::CutGroups(..)
            | Snap::TrackColor(..)
            | Snap::InstrumentIcon(..)
            | Snap::MixerDock(..)
            | Snap::MidiLinks(..)
            | Snap::PluginModulation(..)
            | Snap::TrackName(..)
            | Snap::SlotAppearance(..)
            | Snap::SourceColor(..)
            | Snap::PianoPartColor(..)
            | Snap::SourceName(..)
            | Snap::Fader(..)
            | Snap::MixerRoutes(..)
            | Snap::Ara(..)
            | Snap::StripMap(..)
            | Snap::RackStrips(..)
            | Snap::EffectOrder(..)
            | Snap::MixerChannel(..)
            | Snap::MixerState(..)
            | Snap::AnalogConsole(..)
            | Snap::ConsoleDesk(..)
            | Snap::ConsoleCapture(..)
            | Snap::ConsoleDrive(..)
            | Snap::StripBypass(..)
            | Snap::StripProfile(..)
            | Snap::TameMode(..)
            | Snap::ChannelLayout(..)
            | Snap::Tune(..)
            | Snap::TuneEnabled(..)
            | Snap::PeakLinks(..)
            | Snap::EqPosition(..)
            | Snap::MixerInputFormat(..)
            | Snap::MixerRecording(..)
            | Snap::InputDelay(..)
            | Snap::HardwareOutput(..)
            | Snap::EqEnabled(..)
            | Snap::MixerLock(..)
            | Snap::MixerGroupLock(..)
            | Snap::MixerSeparator(..)
            | Snap::DriveType(..)
            | Snap::AllEffects(..)
            | Snap::Effects(..)
            | Snap::SlotEnabled(..)
            | Snap::ChannelEnabled(..)
            | Snap::RackOrder(..)
            | Snap::PlaybackDelay(..)
            | Snap::MidiOutCcMap(..)
            | Snap::PitchFollow(..)
            | Snap::NativeState(..)
            | Snap::Param(..)
            | Snap::Sample { .. }
            | Snap::Channel { .. }
            | Snap::Init(..)
            | Snap::Rack(_)
            | Snap::Tail(_)
            | Snap::Generator(..)
            | Snap::Settings(_)
            | Snap::Replace(_)
            | Snap::Timebase(_)
            | Snap::Info(_) => {}
            Snap::ProjectMerge(snapshot) => snapshot.rescale(to),
            Snap::Rows(r) | Snap::Insert(r, _) => {
                if let Some(mixer) = &mut r.mixer { mixer.rescale(from, to); }
                for p in &mut r.patterns {
                    p.notes.iter_mut().for_each(|n| n.rescale(from, to));
                    p.controls.iter_mut().for_each(|c| c.rescale(from, to));
                    p.markers.iter_mut().for_each(|m| m.rescale(from, to));
                    p.length = p.length.map(|l| os_model::rescale_length(l, from, to));
                }
                for a in &mut r.arrangements {
                    a.clips.iter_mut().for_each(|c| c.rescale(from, to));
                    for clips in a.tracks.iter_mut().filter_map(|t|t.frozen.as_mut()) {clips.iter_mut().for_each(|c|c.rescale(from,to));}
                    a.markers.iter_mut().for_each(|m| m.rescale(from, to));
                    a.timeline.rescale(from, to);
                }
            }
        }
    }

    /// Puts this into the project. A pattern's step leaves the pattern shown as it is, as in FL (24.1.1, 2026-11-09: a
    /// step sequencer and a piano roll edit in one pattern, undone and redone while another was shown, kept that one).
    fn put(self, s: &mut State) {
        match self {
            Snap::Session(snapshot) => snapshot.put(&mut s.session),
            Snap::Fader(t, v) => {
                if let Some(m) = crate::mixer::track_mut(s, t) {
                    m.volume = v;
                }
            }
            Snap::Generator(r, g) => {
                let (row, back) = (r.row, r.ch.is_some() && r.row == s.project.channels.len());
                put_rack(s, *r);
                if let Some(index) = g.filter(|_| back) {
                    s.pending_plugin = Some((row, index));
                }
            }
            Snap::Rows(r) => r.put(s),
            // The inserted row back: its generator is hosted again (Lemon Sampler from the channel's settings).
            Snap::Insert(r, g) => {
                let (full, row) = (r.full, r.gone.first().copied());
                r.put(s);
                if let (Some(index), Some(row)) = (g.filter(|_| full), row) {
                    s.pending_plugin = Some((row, index));
                }
            }
            Snap::Replace(r) => put_replaced(s, *r),
            Snap::MixerDelete(v)=>v.put(s),
            Snap::MixerState(v) => v.put(s),
            Snap::AttachedInstrument{generator,playlist,mixer,n,selected}=>{
                if let Some(m)=mixer{
                    crate::mixer::insert_tracks(s,Some(n),1);
                    generator.put(s);crate::playlist::restore(s,*playlist);crate::mixer::put_channel(s,*m);
                }else{
                    generator.put(s);crate::mixer::undo_insert(s,n,1);crate::playlist::restore(s,*playlist);
                }
                s.selected_mixer=selected;s.mixer.sel.clear();crate::attached_mixer::clear(s);
            }
            Snap::ClipFxTargets(a,i,p)=>{s.project.automations=a;s.project.init_controls=i;crate::peak_link::restore_removed(s,&p);s.project.peak_links=p;},
            Snap::MpeConfig(v)=>s.project.mpe.channels=v,
            Snap::ClipFxOwners(v)=>s.project.clip_fx_channels=v,
            Snap::StackLinks(row,v)=>{if let Some(c)=s.project.channels.get_mut(row){c.layer_children=v;}},
            Snap::StackInstrument(r,index,blob)=>{
                let (row,back)=(r.row,r.ch.is_some()&&r.row==s.project.channels.len());
                put_rack(s,*r);
                if back{s.rows_moved.push(((0..s.project.channels.len()).map(Some).collect(),vec![(row,index,blob)]));}
            },
            Snap::AudioEdits(v)=>s.project.audio_edits=v,
            Snap::Vocals(v)=>s.project.vocal_edits=v,
            Snap::AudioWarps(v)=>s.project.audio_warps=v,
            Snap::Tempo(v) => s.tempo=v,
            Snap::RegionSelection(range) => s.project.playlist_loop=range,
            Snap::Scoring(i, timeline) => { if let Some(a) = s.project.arrangements.get_mut(i) { a.timeline = timeline; } }
            Snap::Pattern { number, notes, controls, length, loops, midi_warp } => {
                let old=s.project.pattern_length(number);
                s.piano.edit_length=None;
<<<<<<< HEAD
||||||| 1e1823b5
                s.pattern = number;
=======
                if s.pattern != number { s.piano.range = None; }
                s.pattern = number;
>>>>>>> ml-new
                let p = crate::patterns::pat_mut(s, number);
                (p.notes, p.controls, p.length, p.midi_warp) = (notes, controls, length, midi_warp);
                (p.loops, p.loop_mode) = loops;
                crate::playlist::refit_pattern_clips(s,number,old);
                s.piano.clear_notes_selection();
            }
            Snap::Ara(row,plugin,state) => {if let Some(ch)=s.project.channels.get_mut(row){ch.plugin=plugin;ch.plugin_state=state;}},
            Snap::Playlist(p) => crate::playlist::restore(s, *p),
            Snap::ClipPickerOrder(order) => s.project.clip_picker_order = order,
            Snap::Knob(id, v) => set_knob_value(s, id, v),
            Snap::Varispeed(cents, tuning) => {
                s.project.set_varispeed_cents(cents);
                if let Some(value) = tuning { s.project.set_varispeed_tuning(value); }
                s.piano.dirty = true;
            }
            Snap::CutGroups(id,cut,by) => if let Some(c)=s.project.channels.iter_mut().find(|c|c.index==id) {c.misc.cut=cut;c.misc.cut_by=by;},
            Snap::TrackColor(t,col) => {if let Some(m)=crate::mixer::track_mut(s,t){m.color=col;}},
            Snap::PianoPartColor(row, color) => {
                if let Some(channel) = s.project.channels.get_mut(row) { channel.rack.piano_part_color = color; }
            }
            Snap::InstrumentIcon(t,icon)=>crate::channel_icons::put(s,t,icon),
            Snap::MixerDock(track, dock) => {
                if let Some(track) = crate::mixer::track_mut(s, track) { track.dock = dock; }
            }
            Snap::MidiLinks(next)=>{s.project.midi_links=next;s.piano.dirty=true;},
            Snap::PluginModulation(next)=>{crate::plugin_modulation::restore_removed(s,&next);s.project.plugin_modulation=next;s.piano.dirty=true;},
            Snap::TrackName(t, name) => { if let Some(track) = crate::mixer::track_mut(s, t) { track.name = name; } },
            Snap::SlotAppearance(key, style) => crate::mixer::restore_slot_appearance(s, key, style),
            Snap::SourceColor(source, color, stored) => match source {
                os_model::ClipSource::Pattern(n) => crate::patterns::pat_mut(s, n).color = color,
                os_model::ClipSource::Channel(id) => {
                    if let Some(ch) = s.project.channels.iter_mut().find(|c| c.index == id) {
                        ch.color = color;
                        ch.rack.stored_color = stored;
                    }
                }
            },
<<<<<<< HEAD
            Snap::TrackIo(t, [i, o, r, m]) => {
                if let Some(x) = crate::mixer::track_mut(s, t) {
                    (x.audio_in, x.audio_out, x.rec_source, x.monitor) = (i, o, r as u8, m as u8);
||||||| 1e1823b5
            Snap::Fader(t, v) => {
                if let Some(m) = crate::mixer::track_mut(s, t) {
                    m.volume = v;
=======
            Snap::SourceName(source, name) => match source {
                os_model::ClipSource::Pattern(n) => {
                    if let Some(pattern) = s.project.patterns.iter_mut().find(|p| p.number == n) { pattern.name = name; }
                }
                os_model::ClipSource::Channel(n) => {
                    if let Some(channel) = s.project.channels.iter_mut().find(|c| c.index == n) { channel.name = name; }
                }
            },
            Snap::Fader(t, v) => {
                if let Some(m) = crate::mixer::track_mut(s, t) {
                    m.volume = v;
>>>>>>> ml-new
                }
            }
            Snap::ChannelEnabled(row,on) => {if let Some(c)=s.project.channels.get_mut(row){c.enabled=on;}},
            Snap::RackOrder(order, _) => {
                if order.len() == s.project.channels.len() {
                    let map = crate::rack::reorder_state(s, &order);
                    s.rows_moved.push((map, Vec::new()));
                }
            }
            Snap::MidiOutCcMap(row, map) => {
                if let Some(channel) = s.project.channels.get_mut(row) { channel.midi_out_cc_map = map; }
            }
            Snap::PlaybackDelay(row, value) => { if let Some(ch) = s.project.channels.get_mut(row) { ch.misc.playback_delay_ms = value; } }
            Snap::PitchFollow(row,on,offset) => {
                if let Some(c)=s.project.channels.get_mut(row){c.misc.main_pitch=on;c.misc.pitch_follow_offset=offset;}
                if let Some(i)=s.params.lists.get(&row).and_then(|l|l.params.iter().position(|p|p.name=="Affected by the main pitch")){crate::params::set_param_value(s,row,i,f64::from(on));}
            }
            Snap::NativeState(snapshot) => { snapshot.put(s); },
            Snap::Param(key, i, v) => {
                if crate::params::set_param_value(s,key,i,v){crate::plugin_modulation::base::set(s,key,i,v);}
            }
            Snap::StripMap(n,map) => {
                if let Some(h)=crate::mixer::track_mut(s,n).and_then(|m|m.rack_strip.as_mut()){h.mapping=map;}
            }
            Snap::RackStrips(v) => {for c in v {crate::mixer::put_channel(s,c);}},
            Snap::EffectOrder(t, slots) => crate::mixer::rotate_effect_slots(s, t, &slots),
            Snap::MixerChannel(c) => crate::mixer::put_channel(s,*c),
            Snap::AnalogConsole(settings) => s.project.analog_console = settings,
            Snap::ConsoleDesk(desk) => s.project.console_desk = desk,
            Snap::ConsoleCapture(index, capture) => {
                if let Some(track) = crate::mixer::track_mut(s, index) { track.console_capture = capture; }
            }
            Snap::ConsoleDrive(index, drive) => {
                if let Some(m) = crate::mixer::track_mut(s, index) { m.console_drive = drive; }
            }
            Snap::MixerRoutes(track, routes, levels) => {
                if let Some(channel) = crate::mixer::track_mut(s, track) {
                    channel.routes = routes;
                    channel.send_levels = levels;
                }
            }
            Snap::MixerInsert{n,count,remove,previous,selection}=>{if remove {crate::mixer::undo_insert(s,n,count);}else{crate::mixer::insert_tracks(s,Some(n),count);}s.selected_mixer=previous;s.mixer.sel=selection;},
            Snap::WithMixerInsert{insert,edit}=>{
                if matches!(insert.as_ref(),Snap::MixerInsert{remove:true,..}) {edit.put(s);insert.put(s);}
                else {insert.put(s);edit.put(s);}
            },
            Snap::MixerMoves{moves,arrangements,lanes}=>{for(from,to)in moves{crate::mixer::reorder(s,from,to,false);}s.project.arrangements=arrangements;s.project.instrument_lanes=lanes;},
            Snap::MixerMove{from,to,arrangements,lanes}=>{crate::mixer::reorder(s,from,to,false);s.project.arrangements=arrangements;s.project.instrument_lanes=lanes;},
            Snap::InstrumentLanes(v)=>s.project.instrument_lanes=v,
            Snap::ChannelLayout(t,p) => {if let Some(m)=s.project.mixer.iter_mut().find(|m|m.index==t){m.channel_layout=p;}},
            Snap::PeakLinks(v)=>{crate::peak_link::restore_removed(s,&v);s.project.peak_links=v;},
            Snap::TuneEnabled(t,on) => {if let Some(m)=s.project.mixer.iter_mut().find(|m|m.index==t){m.tune_enabled=on;}},
            Snap::Tune(t,p) => {if let Some(m)=s.project.mixer.iter_mut().find(|m|m.index==t){m.tune=p;m.tune_learn=0;}},
            Snap::MixerGroupLock(t, locked) => {
                if let Some(m) = crate::mixer::track_mut(s, t) { m.group_locked = locked; }
            }
            Snap::MixerSeparator(t, enabled, name) => {
                if let Some(track) = crate::mixer::track_mut(s, t) {
                    track.separator = enabled;
                    track.separator_name = name;
                }
            }
            Snap::MixerLock(t, locked) => {
                if let Some(m) = crate::mixer::track_mut(s, t) { m.edit_locked = locked; }
            },
            Snap::EqEnabled(t, enabled) => {
                if let Some(m) = crate::mixer::track_mut(s, t) { m.slot_on[usize::from(crate::mini_eq::SLOT)] = enabled; }
            },
            Snap::MixerInputFormat(t,mono) => { if let Some(m) = crate::mixer::track_mut(s,t) { m.mono_input = mono; } },
            Snap::MixerRecording(t,r) => {if let Some(m)=crate::mixer::track_mut(s,t){m.recording=r;}},
            Snap::InputDelay(t, key, value) => crate::mixer_recording::write_input_delay(s, t, key, value),
            Snap::HardwareOutput(t, output) => {
                if let Some(track) = crate::mixer::track_mut(s, t) { track.hardware_output = output; }
            }
            Snap::EqPosition(t,p) => {if let Some(m)=crate::mixer::track_mut(s,t){m.parametric_pre=p;}},
            Snap::DriveType(t,p) => {if let Some(m)=s.project.mixer.iter_mut().find(|m|m.index==t){m.strip[6]=p;}},
            Snap::StripBypass(t,b) => {if let Some(m)=s.project.mixer.iter_mut().find(|m|m.index==t){m.strip_bypassed=b;}},
            Snap::TameMode(t, hard) => { if let Some(m) = crate::mixer::track_mut(s, t) { m.tame_hard = hard; } },
            Snap::StripProfile(t,p) => {if let Some(m)=s.project.mixer.iter_mut().find(|m|m.index==t){m.strip[5]=p;}},
            Snap::AllEffects(bypassed) => s.mixer.all_fx_bypassed = bypassed,
            Snap::SlotEnabled(t, k, enabled) => {
                if let Some(v) = crate::mixer::track_mut(s, t).and_then(|m| m.slot_on.get_mut(usize::from(k))) { *v = enabled; }
            }
            Snap::Effects(t, enabled, global) => {
                s.mixer.all_fx_bypassed = global;
                if let Some(m) = crate::mixer::track_mut(s, t) { m.slots_enabled = enabled; }
            }
            Snap::Sample { row, path, name, root, stretch, flags } => {
                if let Some(ch) = s.project.channels.get_mut(row) {
                    (ch.sample_path, ch.name, ch.misc.root, ch.sound.stretch) = (path.clone(), name, root, stretch);
                    ch.sound.sampler_flags = flags;
                    // Its Lemon Sampler follows on the next tick: the sample (none: cleared), root note, stretch and
                    // Keep on disk.
                    s.sample_loads.push((row, path.unwrap_or_default()));
                }
            }
            // The channel goes or comes back only as the last row: rows below it would move. A row that is still
            // there is put back as it was (a colour, a name), which is what a step over one channel holds.
            Snap::Channel { row, ch } => match ch {
                None if row + 1 == s.project.channels.len() => crate::rack::remove_last(s),
                Some(c) if row < s.project.channels.len() => {
                    s.project.channels[row] = (*c).clone();
                    s.piano.dirty = true;
                }
                Some(c) if row == s.project.channels.len() => crate::rack::push_channel(s, *c),
                _ => {}
            },
            Snap::Init(t, e) => crate::init::put(s, t, e),
            Snap::PatternArrangements(arrangements) => s.project.arrangements = arrangements,
            Snap::ScoreArrangement(arrangements, active, song_mode) => {
                s.project.arrangements = arrangements;
                s.project.current_arrangement = active;
                s.song_mode = song_mode;
                crate::playlist::load_view(s);
                s.piano.dirty = true;
            }
            Snap::StaffNotation(i, marks) => {
                if let Some(a) = s.project.arrangements.get_mut(i) {
                    a.staff_notation = marks;
                }
            }
            Snap::PatternSlot(number, pattern, current, source) => {
                if let Some(pattern) = pattern {
                    *crate::patterns::pat_mut(s, number) = *pattern;
                } else {
                    s.project.patterns.retain(|p| p.number != number);
                }
                crate::patterns::select(s, current);
                s.playlist.source = source;
                s.piano.clear_selection();
            }
            Snap::Patterns { patterns, current } => {
                s.project.patterns = patterns;
                s.pattern = current;
                s.piano.clear_selection();
            }
            Snap::Rack(r) => put_rack(s, *r),
            Snap::Several(v) => v.into_iter().rev().for_each(|x| x.put(s)),
            Snap::Commands(v) => {
                crate::control::take_back(s, v);
            }
<<<<<<< HEAD
||||||| 1e1823b5
            Snap::Rows(r) => r.put(s),
            // The inserted row back: its generator is hosted again (Lemon Sampler from the channel's settings).
            Snap::Insert(r, g) => {
                let (full, row) = (r.full, r.gone.first().copied());
                r.put(s);
                if let (Some(index), Some(row)) = (g.filter(|_| full), row) {
                    s.pending_plugin = Some((row, index));
                }
            }
            Snap::Replace(r) => put_replaced(s, *r),
=======
            Snap::Rows(r) => r.put(s),
            // The inserted row back: its generator is hosted again (Lemon Sampler from the channel's settings).
            Snap::Insert(r, g) => {
                let (full, row) = (r.full, r.gone.first().copied());
                r.put(s);
                if let (Some(index), Some(row)) = (g.filter(|_| full), row) {
                    s.pending_plugin = Some((row, index));
                }
            }
            Snap::Replace(r) => put_replaced(s, *r),
            Snap::ProjectMerge(snapshot) => snapshot.put(s),
>>>>>>> ml-new
            Snap::Timebase(t) => {
                let Timebase { ppq, patterns, arrangements } = *t;
                let from = s.project.ppq.max(1);
                crate::app::retime(s, from, ppq.max(1));
                (s.project.patterns, s.project.arrangements) = (patterns, arrangements);
                // Playback stops on the next tick, as for the change (`App::set_timebase`).
                s.retimed = true;
            }
            Snap::Info(v) => {
                s.project.info = *v;
                s.settings.info_edit = None;
            }
            Snap::Settings(v) => {
                let p = &mut s.session.project;
                let crossfades = p.auto_crossfades != v.auto_crossfades;
                (p.bar, p.bar_as_signature, p.panning_law) = (v.bar, v.bar_as_signature, v.panning_law);
                (p.play_truncated, p.auto_crossfades) = (v.play_truncated, v.auto_crossfades);
                if crossfades {
                    crate::playlist::crossfades_switched(s);
                }
            }
            // Rows past `from` go, then the step's own rows come back (the rack never goes empty).
            Snap::Tail(t) => {
                let Tail { from, chans, groups, filter, unsorted_at, sel, selected, modulation } = *t;
                while s.project.channels.len() > from.max(1) {
                    crate::rack::remove_last(s);
                }
                if s.project.channels.len() == from {
                    chans.into_iter().for_each(|c| crate::rack::push_channel(s, c));
                }
                s.project.plugin_modulation=modulation;
                (s.rack.groups, s.rack.filter, s.rack.unsorted_at) = (groups, filter, unsorted_at);
                (s.rack.sel, s.selected_channel) = (sel, selected);
            }
            Snap::SampleRoute { sample, route, name, auto_instrument, insert } => {
                let selection = (s.selected_mixer, s.mixer.sel.clone());
                if insert == Some(false) { crate::mixer::add_track(s, Some(route)); }
                sample.put(s);
                if insert == Some(true) { crate::mixer::undo_insert(s, route, 1); }
                else if let Some(track) = crate::mixer::track_mut(s, route) {
                    track.name = name;
                    track.auto_instrument = auto_instrument;
                }
                (s.selected_mixer,s.mixer.sel) = selection;
            }
            Snap::NoteDestination(row, destination) => { if let Some(c) = s.project.channels.get_mut(row) { c.misc.note_destination = destination; } },
            Snap::PluginMidi(key, ports) => crate::plugin_midi::put(&mut s.project, key, ports),
            Snap::SplitOutputs(row,split) => {if let Some(c)=s.project.channels.get_mut(row){c.misc.split_outputs=split;}},
            Snap::ChannelRoute(row,t) => {if let Some(c)=s.project.channels.get_mut(row){c.mixer_track=t;}},
        }
        s.piano.dirty = true;
    }
}

/// Before the timebase changes (Settings > Project, a new project's Save as form): one step, "Project settings",
/// holding the timebase and the project's ticks, so an undo brings back the ticks exactly.
pub fn timebase(s: &mut State) {
    record(s, PROJECT_SETTINGS, Snap::Timebase(Box::new(Timebase::now(s))));
}

/// Puts the rack's side `r` back (`Snap::Rack`).
fn put_rack(s: &mut State, r: RackSide) {
    let RackSide { row, ch, groups, filter, unsorted_at, sel, selected, source, picker, modulation } = r;
    match ch {
        None if row + 1 == s.project.channels.len() => crate::rack::remove_last(s),
        Some(c) if row == s.project.channels.len() => crate::rack::push_channel(s, c),
        _ => {}
    }
    (s.rack.groups, s.rack.filter, s.rack.unsorted_at) = (groups, filter, unsorted_at);
    (s.rack.sel, s.selected_channel) = (sel, selected);
    // The restored filter goes with the restored selection: Auto switch display filter must not move it again.
    s.rack.filter_seen = Some(selected);
    s.project.plugin_modulation=modulation;
    (s.playlist.source, s.playlist.picker) = (source, picker);
}

<<<<<<< HEAD
||||||| 1e1823b5
/// Puts Replace's side `r` back (`Snap::Replace`): the channel, and on the next tick its instrument (`State::rows_moved`
/// drops the row's instance and hosts a saved one; `State::pending_plugin` one from its defaults).
fn put_replaced(s: &mut State, r: Replaced) {
    let Replaced { row, ch, host, .. } = r;
    let Some(c) = s.project.channels.get_mut(row) else { return };
    *c = ch;
    s.hosted_rows.retain(|&x| x != row);
    s.sample_loads.retain(|&(x, _)| x != row);
    if s.pending_plugin.is_some_and(|(x, _)| x == row) {
        s.pending_plugin = None;
    }
    let map = (0..s.project.channels.len()).map(|x| (x != row).then_some(x)).collect();
    let back = match &host {
        Some((index, Some(blob))) => vec![(row, *index, blob.clone())],
        _ => Vec::new(),
    };
    s.rows_moved.push((map, back));
    if let Some((index, None)) = host {
        s.pending_plugin = Some((row, index));
    }
    s.selected_channel = row;
    s.rack.select_only(row);
}

=======
/// Puts Replace's side `r` back (`Snap::Replace`): the channel, and on the next tick its instrument (`State::rows_moved`
/// drops the row's instance and hosts a saved one; `State::pending_plugin` one from its defaults).
fn put_replaced(s: &mut State, r: Replaced) {
    let Replaced { row, ch, host, modulation, .. } = r;
    let Some(c) = s.project.channels.get_mut(row) else { return };
    *c = ch;
    s.project.plugin_modulation=modulation;
    s.hosted_rows.retain(|&x| x != row);
    s.sample_loads.retain(|&(x, _)| x != row);
    if s.pending_plugin.is_some_and(|(x, _)| x == row) {
        s.pending_plugin = None;
    }
    let map = (0..s.project.channels.len()).map(|x| (x != row).then_some(x)).collect();
    let back = match &host {
        Some((index, Some(blob))) => vec![(row, *index, blob.clone())],
        _ => Vec::new(),
    };
    s.rows_moved.push((map, back));
    if let Some((index, None)) = host {
        s.pending_plugin = Some((row, index));
    }
    s.selected_channel = row;
    s.rack.select_only(row);
}

>>>>>>> ml-new
/// The model's value of a knob: the channels' volume and pan as stored (exact), the others as the knob reads them.
pub(crate) fn knob_value(s: &State, id: KnobId) -> Option<f64> {
    Some(match id {
        KnobId::ChanVol(i) => s.project.channels.get(i).map_or(0.0, |c| c.volume),
        KnobId::ChanPan(i) => s.project.channels.get(i).map_or(0.0, |c| c.pan),
        // The level the container's list holds (the knob shows the chain's, an automated one included).
        KnobId::Member(t, k, id, wet) => crate::container::level(s, t, k, id, wet).map_or(0.0, f64::from),
        // A route with no level record: the knob shows unity, and the record is what the step must put back.
        KnobId::Send(a, b) => return crate::mixer::track(s, a).map_or(Some(0.8), |m| m.send_levels.iter().find(|(d, _)| *d == b).map(|&(_, l)| l)),
        // The stored level, not the knob's reading of it (that over 16000, rounded): the step puts back exactly what it
        // found, a project without one included. The same for the main pitch in cents and the swing.
        KnobId::MasterVol => return s.project.main_volume.map(f64::from),
        KnobId::MasterPitch => return s.project.main_pitch.map(f64::from),
        KnobId::Swing => return s.project.swing.map(f64::from),
        _ => f64::from(s.knob(id)),
    })
}

fn set_knob_value(s: &mut State, id: KnobId, v: Option<f64>) {
    let Some(v) = v else {
        match id {
            KnobId::Send(a, b) => {
                if let Some(m) = crate::mixer::track_mut(s, a) {
                    m.send_levels.retain(|&(d, _)| d != b);
                    s.piano.dirty = true;
                }
            }
            KnobId::MasterVol => s.project.main_volume = None,
            KnobId::MasterPitch => s.project.main_pitch = None,
            KnobId::Swing => s.project.swing = None,
            _ => {}
        }
        return;
    };
    match id {
        KnobId::ChanVol(i) => s.project.channels.get_mut(i).into_iter().for_each(|c| c.volume = v),
        KnobId::ChanPan(i) => s.project.channels.get_mut(i).into_iter().for_each(|c| c.pan = v),
        KnobId::MasterVol => s.project.main_volume = Some(v.round().clamp(0.0, 16000.0) as u16),
        KnobId::MasterPitch => s.project.main_pitch = Some(v.round().clamp(-32768.0, 32767.0) as i16),
        KnobId::Swing => s.project.swing = Some(v.round().clamp(0.0, 255.0) as u8),
        _ => s.set_knob(id, v as f32),
    }
}

/// A knob step's name.
fn knob_name(id: KnobId) -> &'static str {
    match id {
        KnobId::ChanVol(_) => "Channel volume",
        KnobId::ChanPan(_) => "Channel panning",
        KnobId::MasterVol => "Main volume",
        KnobId::MasterPitch => "Main pitch",
        KnobId::Varispeed => "Varispeed",
        KnobId::ChanPitch(_) => "Channel pitch",
        KnobId::MixPan(_) => "Mixer track panning",
        KnobId::MixSep(_) => "Mixer track stereo separation",
        KnobId::SlotMix(..) => "Effect mix level",
        KnobId::Send(..) => "Send level",
        KnobId::Swing => "Main swing",
        KnobId::Strip(..) => "Channel strip processing",
        KnobId::StandardPreamp(_) => "Standard mic pre gain",
        KnobId::ConsolePreamp(_) => "Console preamp level",
        KnobId::Eq(..) => "Mixer track equalizer",
        KnobId::Strum(_) => "Piano roll strum",
        KnobId::Arp(_) => "Piano roll arpeggiate",
        KnobId::NoteProp(_) => "Note properties",
        KnobId::PianoDlg(_) => "Piano roll tool",
        KnobId::AutoLfo(..) => "Automation clip LFO",
        KnobId::MidiOut(..) => "MIDI Out setting",
        KnobId::Member(..) => crate::container::LEVEL,
    }
}

fn to_session(snap: Snap) -> session_history::Snap {
    match snap {
        Snap::Session(s) => *s,
        Snap::Commands(commands) => session_history::Snap::Commands(commands),
        // A pattern edit goes in as the session's own kind, so the control plane's `settle` can turn it into
        // `set_notes` and `set_pattern` commands (`os_session::history::pattern_to_commands`).
        Snap::Pattern { number, notes, controls, length, loops } => session_history::Snap::Pattern { number, notes, controls, length, loops },
        snap => {
            let playlist = snap.has_playlist();
            let bytes = crate::plugin_state_undo::bytes(&snap);
            session_history::Snap::App(session_history::AppSnapshot::new(snap, playlist, bytes))
        }
    }
}

fn for_app(snap: &session_history::Snap) -> Option<&Snap> {
    match snap {
        session_history::Snap::App(snapshot) => snapshot.get(),
        _ => None,
    }
}

<<<<<<< HEAD
fn from_session(snap: session_history::Snap) -> Snap {
    match snap {
        session_history::Snap::App(snapshot) => snapshot.get::<Snap>().expect("AQUILA step").clone(),
        session_history::Snap::Commands(commands) => Snap::Commands(commands),
        snap => Snap::Session(Box::new(snap)),
||||||| 1e1823b5
impl History {
    /// Collapse successful steps from one synchronous custom action sequence.
    pub(crate) fn begin_sequence(&mut self) -> Self {
        let previous = std::mem::take(self);
        self.sequence = true;
        previous
    }
    pub(crate) fn end_sequence(&mut self, previous: Self) {
        self.end_sequence_named(previous,"Custom action sequence");
    }
    pub(crate) fn end_sequence_named(&mut self, previous: Self,name: &'static str) {
        let sequence = std::mem::replace(self, previous);
        let snaps: Vec<_> = sequence.steps.into_iter().take(sequence.done).map(|step|step.snap).collect();
        if snaps.is_empty() { return; }
        self.steps.truncate(self.done);
        self.steps.push(Step { name, snap: Snap::Several(snaps), expected:None });
        self.done = self.steps.len();
        self.undid = false;
        self.wheel = None;
        self.fresh = true;
        self.trim();
=======
impl History {
    /// Collapse successful steps from one synchronous custom action sequence.
    pub(crate) fn begin_sequence(&mut self) -> Self {
        let previous = std::mem::take(self);
        self.sequence = true;
        previous
    }
    pub(crate) fn end_sequence(&mut self, previous: Self) {
        self.end_sequence_named(previous,"Custom action sequence");
    }
    pub(crate) fn end_sequence_named(&mut self, previous: Self,name: &'static str) {
        let sequence = std::mem::replace(self, previous);
        let mut snaps = sequence.steps.into_iter().take(sequence.done).map(|step|step.snap);
        let Some(first) = snaps.next() else { return };
        let snap = if name == "Custom action sequence" && matches!(first, Snap::MixerInsert { .. }) {
            Snap::WithMixerInsert { insert: Box::new(first), edit: Box::new(Snap::Several(snaps.collect())) }
        } else {
            Snap::Several(std::iter::once(first).chain(snaps).collect())
        };
        self.steps.truncate(self.done);
        self.steps.push(Step { name, snap, expected:None });
        self.done = self.steps.len();
        self.undid = false;
        self.wheel = None;
        self.fresh = true;
        self.trim();
>>>>>>> ml-new
    }
}

pub fn end_sequence(s: &mut State, previous: History, name: &'static str) {
    let snapshots: Vec<_> = s.history.take_sequence(previous).into_iter().map(from_session).collect();
    if !snapshots.is_empty() {
        record(s, name, Snap::Several(snapshots));
    }
}

pub fn wrap_attached_instrument(s: &mut State, playlist: crate::playlist::Snapshot, n: u16, selected: u16) {
    let snapshots = s.history.steps.drain(..).map(|step| from_session(step.snap)).collect();
    record(s, "Insert instrument track", Snap::AttachedInstrument {
        generator: Box::new(Snap::Several(snapshots)),
        playlist: Box::new(playlist),
        mixer: None,
        n,
        selected,
    });
}

/// Records step `name`: `snap` holds what the edit is about to change. Undone steps are dropped (a new action ends
/// their branch), and the oldest step past Maximum undo levels.
pub fn record(s: &mut State, name: &'static str, snap: Snap) {
    record_named(s, Cow::Borrowed(name), snap);
}

/// `record` with a name made at run time (a client's step: "Assistant: build drum kit").
pub fn record_named(s: &mut State, name: Cow<'static, str>, snap: Snap) {
    protect_collaboration_step(s);
    session_history::record_named(&mut s.session, name, to_session(snap));
    // A step of its own: a step-sequencer paint right after it opens another (`rack::set_step`).
    s.rack.paint_at = Some(s.session.history.changes());
}

/// Adds to the newest step's commands (a plugin's values joining its step, `control::param_edit`), when it is done
/// and holds commands.
pub fn extend_newest(s: &mut State, f: impl FnOnce(&mut Vec<crate::control::Command>)) {
    session_history::extend_newest(&mut s.session, f);
}

/// The plugin state side numbered `fill` (`PluginSide::fill`), in whichever step holds it, takes the state and preset
/// the app found in the plugin as it put the other side in (`App::host_commands`).
pub fn fill_plugin_side(s: &mut State, fill: u64, state: &[u8], preset: Option<&std::path::Path>) {
    session_history::fill_plugin_side(&mut s.session, fill, state, preset);
}

/// The newest step is done with: no button release drops it (`settle`), a client's change, made without a press.
pub fn done_with(s: &mut State) {
    session_history::done_with(&mut s.session);
}

pub fn native_state(s: &mut State, snapshot: crate::plugin_state_undo::Snapshot) {
    record(s, "Plugin editor", Snap::NativeState(snapshot));
    s.history.fresh = false;
}

/// Names the newest step `name` while its press is held (recorded since the last release): a gesture that turned into
/// another edit, as a held click's clone (`crate::hold`). The step keeps what it holds.
pub fn rename(s: &mut State, name: &'static str) {
    session_history::rename(&mut s.session, name);
}

/// Drops the newest step: its edit changed nothing after all.
pub fn unrecord(s: &mut State) {
    session_history::unrecord(&mut s.session);
}

/// A button was released: the step recorded since the last release goes when its edit changed nothing (a click on a
/// note that did not move it, a knob clicked without a turn).
pub fn settle(s: &mut State) {
    let h = &s.history;
    if h.fresh && h.done > 0 && h.done == h.steps.len() {
        if let Some(snap) = for_app(&h.steps[h.done - 1].snap) {
            if !matches!(snap, Snap::RackOrder(..)) && &snap.now(s) == snap {
                unrecord(s);
            }
        } else if !s.collaborating {
            session_history::settle(&mut s.session);
        }
    }
    protect_collaboration_step(s);
    s.history.fresh = false;
}

/// Before a sample loads into channel `row` (the file dialog, a drop, the browser's send): one step, "Load channel
/// sample(s)", holding what the load changes. `row` past the last channel: the load makes that channel.
pub fn load_sample(s: &mut State, row: usize) {
    let snap = Snap::sample(s, row).unwrap_or(Snap::Channel { row: s.project.channels.len(), ch: None });
    record(s, LOAD_SAMPLE, snap);
}

/// A mixer track's input, output, record source and monitor mode.
fn track_io_of(m: &os_model::MixerTrack) -> [i32; 4] {
    [m.audio_in, m.audio_out, i32::from(m.rec_source), i32::from(m.monitor)]
}

/// Before a generator is added at the bottom of the rack.
pub fn add_channel(s: &mut State, plugin: Option<usize>, route: Option<(u16, bool)>) {
    let side = RackSide::now(s, s.project.channels.len());
    let edit = Snap::Generator(Box::new(side), plugin);
    record(s, ADD_CHANNEL, crate::sample_route::with_route(edit, route));
}

<<<<<<< HEAD
/// Before mixer track `track`'s audio input, output, record source or monitor mode changes: a step, "Mixer track audio
/// input / output".
pub fn track_io(s: &mut State, track: u16) {
    let Some(m) = crate::mixer::track(s, track) else { return };
    let snap = Snap::TrackIo(track, track_io_of(m));
    record(s, MIXER_TRACK_IO, snap);
||||||| 1e1823b5
/// Before channel rows `gone` are deleted (the channel menu's Delete..., Delete on the rack, Purge unused audio
/// clips): one step, "Delete channel", holding the rack and `back`, the rows' instruments (row, `Plugins::available`
/// index, saved state); undone, the channels, their notes and clips and their instruments come back.
pub fn delete_channels(s: &mut State, mut gone: Vec<usize>, back: Vec<(usize, usize, Vec<u8>)>) {
    gone.sort_unstable();
    gone.dedup();
    let snap = Snap::Rows(Box::new(Rows::now(s, true, gone, back)));
    record(s, DELETE_CHANNEL, snap);
=======
/// Before channel rows `gone` are deleted (the channel menu's Delete..., Delete on the rack, Purge unused audio
/// clips): one step, "Delete channel", holding the rack and `back`, the rows' instruments (row, `Plugins::available`
/// index, saved state); undone, the channels, their notes and clips and their instruments come back.
pub fn delete_channels(s: &mut State, gone: Vec<usize>, back: Vec<(usize, usize, Vec<u8>)>) {
    delete_channels_and_inserts(s, gone, back, None);
}

pub(crate) fn delete_channels_and_inserts(s: &mut State, mut gone: Vec<usize>, back: Vec<(usize, usize, Vec<u8>)>, mixer: Option<Box<crate::mixer::DeleteSnapshot>>) {
    gone.sort_unstable();
    gone.dedup();
    let mut rows = Rows::now(s, true, gone, back);
    rows.mixer = mixer;
    record(s, DELETE_CHANNEL, Snap::Rows(Box::new(rows)));
>>>>>>> ml-new
}


/// Before generator `plugin` (`None`: Lemon Sampler) is inserted as rack row `row`, above the last (a channel's Insert
/// ▸): one step, "Add channel", holding the rack as it is; undone, the channel and its instance go and the rows under
/// it move back up, redone, it comes back and its generator starts from its defaults.
pub fn insert_channel(s: &mut State, row: usize, plugin: Option<usize>, route: Option<(u16, bool)>) {
    let snap = Snap::Insert(Box::new(Rows::now(s, false, vec![row], Vec::new())), plugin);
    record(s, ADD_CHANNEL, crate::sample_route::with_route(snap, route));
}

/// Before Replace ▸ puts generator `plugin` (`None`: Lemon Sampler) on rack row `row`: one step, "Replace channel",
/// holding the channel and `old`, its instrument as Replace finds it (`Plugins::available` index, saved state).
/// Undone, the channel and its old instrument come back; redone, the new generator starts again from its defaults.
pub fn replace_channel(s: &mut State, row: usize, old: Option<(usize, Vec<u8>)>, plugin: Option<usize>) {
    let Some(ch) = s.project.channels.get(row).cloned() else { return };
    let (host, other) = (old.map(|(i, blob)| (i, Some(blob))), plugin.map(|i| (i, None)));
    let id=ch.index;
    record(s, REPLACE_CHANNEL, Snap::Replace(Box::new(Replaced { row, ch, host, other, modulation:s.project.plugin_modulation.clone() })));
    s.project.plugin_modulation.retain(|p|p.owner!=os_model::modulation::Owner::Channel(id));
}

/// Record a synth switch without removing the automation and modulation assigned
/// to the other synths' parameter banks.
pub(crate) fn arcade_synth(s: &mut State, row: usize, old: Option<(usize, Vec<u8>)>) {
    let Some(ch) = s.project.channels.get(row).cloned() else { return };
    record(s, "Change Arcade synth", Snap::Replace(Box::new(Replaced {
        row,
        ch,
        host: old.map(|(i, data)| (i, Some(data))),
        other: None,
        modulation: s.project.plugin_modulation.clone(),
    })));
}

/// After Settings > Info's text changed from `before` (a box's accepted edit, the genre menu, a new project's Save as
/// form): one step, "Project info", unless it stays the same.
pub fn project_info(s: &mut State, before: os_model::ProjectInfo) {
    if s.project.info != before {
        record(s, PROJECT_INFO, Snap::Info(Box::new(before)));
    }
}

/// Before Settings > Project changes a value (`Settings`): one step, "Project settings". With Automatic crossfades,
/// which sets the clips' crossfades, the step holds the playlist too.
pub fn project_settings(s: &mut State, crossfades: bool) {
    let snap = Snap::Settings(Settings::now(s));
    if crossfades {
        crate::playlist::snapshot_with(s, PROJECT_SETTINGS, snap);
    } else {
        record(s, PROJECT_SETTINGS, snap);
    }
}


/// Before mixer track `track`'s volume fader moves (a drag, a typed value, the wheel): a step, "Mixer track volume",
/// unless Undo knob tweaks is off (a fader is a knob here; an OS choice). `wheel`: a mouse-wheel notch, which joins the
/// step of the notches just before it on the same fader.
pub fn fader(s: &mut State, track: u16, wheel: bool) {
    if !prefs::check(&prefs::UNDO_KNOB_TWEAKS) {
        return;
    }
    let run = Run::Fader(track);
    if wheel && s.history.joins(run) {
        return;
    }
    let Some(m) = crate::mixer::track(s, track) else { return };
    let snap = Snap::Fader(track, m.volume);
    record(s, MIXER_VOLUME, snap);
    if wheel {
        s.history.set_run(run);
    }
}

/// After Lemon Studio set parameter `index` of plugin instance `key` from `before` to `to` (Type in value, the
/// parameter menu's Set... and Paste value): a step, "Plugin parameter", unless Undo knob tweaks is off or the value
/// stays. Editor gestures use the same entry, once at the first changed value.
pub fn param(s: &mut State, key: usize, index: usize, before: Option<f64>, to: f64) {
    let Some(v) = before.filter(|&v| v != to && prefs::check(&prefs::UNDO_KNOB_TWEAKS)) else { return };
    record(s, PLUGIN_PARAMETER, Snap::Param(key, index, v));
    // A plugin may take the value on its next idle, so the button's release does not judge the step (`settle`).
    s.history.fresh = false;
}

/// Before knob `id` turns: a step unless Undo knob tweaks is off. `wheel`: a mouse-wheel notch, which joins the step
/// of the notches just before it on the same knob.
pub fn knob(s: &mut State, id: KnobId, wheel: bool) {
    // The piano roll tool dialogs' knobs only preview; their Accept is the step (spec: ui/piano-strum.md §1).
    if !prefs::check(&prefs::UNDO_KNOB_TWEAKS) || matches!(id, KnobId::Strum(_) | KnobId::Arp(_) | KnobId::PianoDlg(_)) {
        return;
    }
    // A knob naming a row or track that is not there turns nothing: no step.
    let missing = match id {
        KnobId::MixPan(t) | KnobId::MixSep(t) | KnobId::Eq(t, ..) | KnobId::SlotMix(t, ..) => crate::mixer::track(s, t).is_none(),
        KnobId::ChanVol(r) | KnobId::ChanPan(r) => s.project.channels.get(r).is_none(),
        _ => false,
    };
    if missing {
        return;
    }
    let h = &s.history;
    if wheel && h.joins(Run::AppWheel(crate::motion::key(id))) {
        return;
    }
    let snap = if id == KnobId::Varispeed {
        Snap::Varispeed(s.project.varispeed_cents, s.project.varispeed_tuning_millihz)
    } else {
        Snap::Knob(id, knob_value(s, id))
    };
    record(s, knob_name(id), snap);
    if wheel {
        s.history.set_run(Run::AppWheel(crate::motion::key(id)));
    }
}

/// Seal a completed local edit before applying remote data. A later undo must still match it.
pub(crate) fn protect_collaboration_step(s: &mut State) {
    let h = &s.history;
    let Some(i) = h.done.checked_sub(1).filter(|_| s.collaborating) else { return };
    let step = &h.steps[i];
    if h.fresh || step.expected.is_none() {
        let expected = if let Some(snap) = for_app(&step.snap) {
            to_session(snap.now(s))
        } else {
            step.snap.now(&s.session)
        };
        s.history.steps[i].expected = Some(Box::new(expected));
    }
}
pub(crate) fn collaboration_received(s:&mut State){
    protect_collaboration_step(s);
    // A remote commit ends local coalescing. Later mouse releases or keyboard
    // actions must not re-seal the old step against someone else's new values.
    s.history.fresh=false;
    s.history.end_run();
}
fn permitted(s: &State, i: usize) -> bool {
    let step = &s.history.steps[i];
    if !s.collaborating { return true; }
    let Some(expected) = &step.expected else { return true };
    if let Some(snap) = for_app(&step.snap) {
        for_app(expected).is_some_and(|expected| *expected == snap.now(s))
    } else {
        **expected == step.snap.now(&s.session)
    }
}
fn swap_app(s: &mut State, i: usize, snap: Snap, redo: bool) {
    let opposite = to_session(snap.now(s));
    let expected = s.collaborating.then(|| Box::new(to_session(snap.clone())));
    snap.put(s);
    let h = &mut s.history;
    h.steps[i].snap = opposite;
    h.steps[i].expected = expected;
    h.after_app_swap(redo);
}

/// Undoes the newest done step; its name, or `None` when nothing is done.
pub fn undo(s: &mut State) -> Option<String> {
    protect_collaboration_step(s);
    let i = s.history.done.checked_sub(1)?;
    swap(s, i, false)
}

/// Redoes the oldest undone step; its name, or `None` when nothing is undone.
pub fn redo(s: &mut State) -> Option<String> {
    let i = s.history.done;
    (i < s.history.steps.len()).then_some(i).and_then(|i| swap(s, i, true))
}

fn swap(s: &mut State, i: usize, redo: bool) -> Option<String> {
    if !permitted(s, i) { return None; }
    crate::vocal::history_changed(s);
    s.motion.borrow_mut().ripples_over();
    if let Some(snap) = for_app(&s.history.steps[i].snap).cloned() {
        let name = s.history.steps[i].name.to_string();
        swap_app(s, i, snap, redo);
        trim(s);
        Some(name)
    } else {
        let expected = s.collaborating.then(|| Box::new(s.history.steps[i].snap.clone()));
        // Pattern clips of the whole length follow a pattern the step lengthens or shortens, as the edit fitted them
        // (`piano::finish_edit`); the session's step holds the notes only.
        // Only for a piano roll edit (the session's `Snap::Pattern`, not yet turned into commands), as the edit fitted
        // them: a command (`set_notes`, `set_project`) fits no clips when applied, so its undo and redo fit none either.
        let piano_edit = matches!(s.history.steps[i].snap, session_history::Snap::Pattern { .. });
        let lengths: Vec<(u16, u32)> = s.project.patterns.iter().map(|p| (p.number, s.project.pattern_length(p.number))).collect();
        let clips: Vec<Vec<os_model::Clip>> = s.project.arrangements.iter().map(|a| a.clips.clone()).collect();
        let result = crate::follow::around(s, |s| {
            if redo { session_history::redo_in(&mut s.session) }
            else { session_history::undo_in(&mut s.session) }
        });
        let same_clips = s.project.arrangements.len() == clips.len() && s.project.arrangements.iter().zip(&clips).all(|(a, c)| &a.clips == c);
        let same_patterns = s.project.patterns.len() == lengths.len() && s.project.patterns.iter().zip(&lengths).all(|(p, l)| p.number == l.0);
        if piano_edit && same_clips && same_patterns {
            for (n, old) in lengths {
                if s.project.pattern_length(n) != old {
                    crate::playlist::refit_pattern_clips(s, n, old);
                }
            }
        }
        if result.is_some() { s.history.steps[i].expected = expected; }
        s.piano.dirty = true;
        result
    }
}

/// "Step seq edit" as a menu entry writes it after Undo / Redo: "step seq edit".
fn lower(name: &str) -> String {
    let mut c = name.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

fn did(s: &mut State, redo_it: bool) -> String {
    let (verb, name) = if redo_it { ("Redo", redo(s)) } else { ("Undo", undo(s)) };
    match name {
        Some(n) => format!("{verb}: {}", lower(&n)),
        None if s.collaborating => "Undo/redo unavailable: another edit changed the affected item, or session history is empty.".into(),
        None => format!("Nothing to {}", verb.to_lowercase()),
    }
}

/// Ctrl+Z (and EDIT's first entry): with Alternate undo mode on, one more step back; off, it toggles the last move
/// (undo, redo, undo). With Show undo history in the browser when undoing changes on, the browser shows the history.
/// Returns the hint bar's message.
pub fn ctrl_z(s: &mut State) -> Option<String> {
    let m = did(s, s.history.ctrl_z_redoes(&s.session.settings));
    shown_in_browser(s);
    Some(m)
}

/// Ctrl+Alt+Z (and EDIT's Redo): with Alternate undo mode on, redo; off, one more step back.
pub fn ctrl_alt_z(s: &mut State) -> Option<String> {
    let m = did(s, prefs::check(&prefs::ALTERNATE_UNDO));
    shown_in_browser(s);
    Some(m)
}

/// Ctrl+Shift+Z (Command+Shift+Z, macOS's usual redo): redo, in either mode. A Lemon Studio addition: FL redoes with
/// Ctrl+Alt+Z only.
pub fn ctrl_shift_z(s: &mut State) -> String {
    let m = did(s, true);
    shown_in_browser(s);
    m
}

fn shown_in_browser(s: &mut State) {
    if prefs::check(&prefs::UNDO_HISTORY_IN_BROWSER) {
        crate::browser::show_history(s);
    }
}

/// A click on entry `p` of the browser's History folder: undoes or redoes up to it.
pub fn go_to(s: &mut State, p: usize) -> Option<String> {
    let p = p.min(s.history.steps.len());
    while s.history.done > p {
        if undo(s).is_none(){return Some("History stopped to preserve shared edits".into());}
    }
    while s.history.done < p {
        if redo(s).is_none(){return Some("History stopped to preserve shared edits".into());}
    }
    let name = if p == 0 { LAST_RESET } else { &s.history.steps[p - 1].name };
    Some(format!("History: {}", lower(name)))
}

/// The EDIT menu's entries (spec: ui/menus.md "EDIT"): the first says what Ctrl+Z does next ("Undo step seq edit",
/// "Redo step seq edit" with Alternate undo mode off after an undo), `redo` the second (Ctrl+Alt+Z's redo, Alternate
/// undo mode only). Without a step to act on, plain "Undo" / "Redo".
pub fn edit_label(s: &State, redo_entry: bool) -> String {
    let h = &s.history;
    let redo_it = redo_entry || h.ctrl_z_redoes(&s.session.settings);
    let (verb, step) = if redo_it { ("Redo", h.steps.get(h.done)) } else { ("Undo", h.done.checked_sub(1).and_then(|i| h.steps.get(i))) };
    match step {
        Some(st) => format!("{verb} {}", lower(&st.name)),
        None => verb.into(),
    }
}

/// Whether EDIT's entry has a step to act on.
pub fn edit_enabled(s: &State, redo_entry: bool) -> bool {
    let h = &s.history;
    if redo_entry || h.ctrl_z_redoes(&s.session.settings) { h.done < h.steps.len() } else { h.done > 0 }
}

/// Whether EDIT shows its Redo entry: Alternate undo mode on and a history to act on (only Undo while it is empty).
pub fn redo_shown(s: &State) -> bool {
    prefs::check(&prefs::ALTERNATE_UNDO) && !s.history.steps.is_empty()
}

/// Maximum undo levels changed: the history keeps that many.
pub fn trim(s: &mut State) {
    session_history::trim(&mut s.session);
}

/// Another arrangement is shown: the playlist's steps belong to the one left (spec: ui/playlist.md §10).
pub fn forget_playlist(s: &mut State) {
    session_history::forget_playlist(&mut s.session);
}

/// The timebase changed from `from` to `to` ticks per quarter: the steps' notes, control points, lengths, clips and
/// markers follow, so no undo brings back ticks of the old timebase (a timebase step keeps its own, `Timebase`).
pub fn rescale(s: &mut State, from: u16, to: u16) {
    fn step(snap: &mut session_history::Snap, from: u16, to: u16) {
        if let Some(mut original) = for_app(snap).cloned() {
            original.rescale(from, to);
            *snap = to_session(original);
        } else {
            snap.rescale(from, to);
        }
    }
    for st in &mut s.history.steps {
        step(&mut st.snap, from, to);
        if let Some(expected) = &mut st.expected { step(expected, from, to); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    fn note_count(s: &State) -> usize {
        s.project.pattern(s.pattern).map_or(0, |p| p.notes.len())
    }

    /// Two recorded edits: undo and redo swap them back and forth; a new action drops the undone branch; past
    /// Maximum undo levels the oldest step goes (spec: ui/settings-choices.md "Undo history: the four checks").
    #[test]
    fn steps_swap_branch_and_limit() {
        let mut app = App::new(None);
        let s = &mut app.state;
        let start = note_count(s);
        for k in 0..2 {
            let snap = Snap::pattern(s, s.pattern);
            record(s, STEP_SEQ_EDIT, snap);
            crate::rack::set_step(s, 0, 10 + k, true);
        }
        assert_eq!(note_count(s), start + 2);
        assert_eq!((undo(s).as_deref(), note_count(s)), (Some(STEP_SEQ_EDIT), start + 1));
        assert_eq!((undo(s).as_deref(), note_count(s)), (Some(STEP_SEQ_EDIT), start));
        assert_eq!(undo(s), None);
        assert_eq!((redo(s).as_deref(), note_count(s)), (Some(STEP_SEQ_EDIT), start + 1));
        assert!(s.history.undone(2) && s.history.current(1) && !s.history.undone(1));
        // A new action: the undone step is gone.
        let snap = Snap::pattern(s, s.pattern);
        record(s, "Piano roll add note", snap);
        crate::rack::set_step(s, 0, 14, true);
        assert_eq!(s.history.entries(&s.session.settings).iter().map(|e| e.1).collect::<Vec<_>>(), [LAST_RESET, STEP_SEQ_EDIT, "Piano roll add note"]);
        assert_eq!(redo(s), None);
        // Three levels kept: the oldest go.
        prefs::set_number(&prefs::MAX_UNDO_LEVELS, 3);
        for k in 0..3 {
            let snap = Snap::pattern(s, s.pattern);
            record(s, "Piano roll edit", snap);
            crate::rack::set_step(s, 0, 20 + k, true);
        }
        assert_eq!(s.history.len(), 3);
        assert!(s.history.entries(&s.session.settings).iter().skip(1).all(|e| e.1 == "Piano roll edit"), "{:?}", s.history.entries(&s.session.settings));
        prefs::set_number(&prefs::MAX_UNDO_LEVELS, 2);
        trim(s);
        assert_eq!((s.history.len(), s.history.done), (2, 2));
        prefs::set_number(&prefs::MAX_UNDO_LEVELS, prefs::MAX_UNDO_LEVELS.default);
    }

    /// A step whose edit changed nothing is dropped when the button comes up (a step of an earlier press stays); a
    /// knob's wheel notches make one step.
    #[test]
    fn settle_and_wheel_runs() {
        let mut app = App::new(None);
        let s = &mut app.state;
        let snap = Snap::pattern(s, s.pattern);
        record(s, "Piano roll edit", snap);
        settle(s);
        assert_eq!(s.history.len(), 0, "nothing changed");
        let snap = Snap::pattern(s, s.pattern);
        record(s, "Piano roll edit", snap);
        crate::rack::set_step(s, 0, 9, !crate::rack::row_steps(s, 0, 10)[9]);
        settle(s);
        crate::rack::set_step(s, 0, 9, !crate::rack::row_steps(s, 0, 10)[9]);
        settle(s);
        assert_eq!(s.history.len(), 1, "an earlier press's step stays");
        s.history.reset();
        let id = KnobId::ChanVol(0);
        let v0 = s.project.channels[0].volume;
        for _ in 0..3 {
            knob(s, id, true);
            let v = s.knob(id) - 0.03;
            s.set_knob(id, v);
        }
        assert_eq!(s.history.len(), 1, "one step for the notches");
        assert_eq!(undo(s).as_deref(), Some("Channel volume"));
        assert_eq!(s.project.channels[0].volume, v0, "exactly back");
    }

    // ---------------------------------------------------------------------------------------------------------------
    // Through the app, as the spec measured it: two step-sequencer clicks (row 0 step 1, row 1 step 2), Ctrl+Z,
    // Ctrl+Alt+Z, the first channel's volume knob and the EDIT menu (spec: ui/settings-choices.md "Undo history: the
    // four checks (2026-10-16)").

    use crate::app::Action;
    use crate::icons::Icon;
    use crate::views::browser::Item;
    use crate::views::menus::{bar_model, EDIT_MENU};
    use winit::keyboard::Key;

    /// A click on step `k` of rack row `row`: press and release.
    fn click_step(app: &mut App, row: usize, k: u32) {
        app.act(Action::Step(row, k));
        app.mouse_up();
    }

    /// Rack rows 0 and 1, their first steps.
    fn steps(app: &App) -> [Vec<bool>; 2] {
        [0, 1].map(|r| crate::rack::row_steps(&app.state, r, 4))
    }

    fn ctrl_z(app: &mut App) {
        app.key(&Key::Character("z".into()), true, false);
    }

    fn ctrl_alt_z(app: &mut App) {
        app.key(&Key::Character("z".into()), true, true);
    }

    fn ctrl_shift_z(app: &mut App) {
        app.shift = true;
        app.key(&Key::Character("Z".into()), true, false);
        app.shift = false;
    }

    /// A drag on knob `id`, `dy` pixels down.
    fn turn(app: &mut App, id: KnobId, dy: f32) {
        app.mouse_move(100.0, 300.0);
        app.act(Action::Knob(id));
        app.mouse_move(100.0, 300.0 + dy);
        app.mouse_up();
    }

    /// EDIT as it shows now: (entry, shortcut, can be chosen).
    fn edit_menu(app: &App) -> Vec<(String, &'static str, bool)> {
        bar_model(&app.state)[EDIT_MENU].rows.iter().map(|r| (r.label.clone(), r.shortcut, r.enabled)).collect()
    }

    fn entry(label: &str, shortcut: &'static str, enabled: bool) -> (String, &'static str, bool) {
        (label.into(), shortcut, enabled)
    }

    /// The browser's Current project ▸ History, opened: (name, mirrored arrow, drawn grey, where the project is).
    fn history_rows(app: &mut App) -> Vec<(String, bool, bool, bool)> {
        app.state.browser_tab = 1;
        app.state.browser_open.extend(["1:Current project".to_string(), "1:Current project/History".to_string()]);
        let h = &app.state.history;
        crate::views::browser::rows(&app.state)
            .into_iter()
            .filter_map(|r| match r.item {
                Item::History(e) => Some((r.label, r.icon == Icon::Redo, h.undone(e), r.bright)),
                _ => None,
            })
            .collect()
    }

    /// Alternate undo mode on (classic): each Ctrl+Z steps one further back, the third does nothing; Ctrl+Alt+Z
    /// redoes; EDIT shows "Undo step seq edit  Ctrl+Z" and "Redo step seq edit  Ctrl+Alt+Z" (spec:
    /// ui/settings-choices.md "Undo history: the four checks (2026-10-16)", Alternate undo mode On).
    #[test]
    fn alternate_mode_on_steps_back_and_redoes() {
        let mut app = App::new(None);
        assert!(prefs::check(&prefs::ALTERNATE_UNDO), "on by default");
        let start = steps(&app);
        click_step(&mut app, 0, 0);
        let one = steps(&app);
        click_step(&mut app, 1, 1);
        let two = steps(&app);
        assert!(start != one && one != two);
        assert_eq!(edit_menu(&app), [entry("Undo step seq edit", "Ctrl+Z", true), entry("Redo", "Ctrl+Alt+Z", false), entry("Undo history", "", true)]);
        ctrl_z(&mut app);
        assert_eq!(steps(&app), one, "the second click undone");
        assert_eq!(edit_menu(&app), [entry("Undo step seq edit", "Ctrl+Z", true), entry("Redo step seq edit", "Ctrl+Alt+Z", true), entry("Undo history", "", true)]);
        ctrl_z(&mut app);
        assert_eq!(steps(&app), start, "then the first");
        assert_eq!(edit_menu(&app), [entry("Undo", "Ctrl+Z", false), entry("Redo step seq edit", "Ctrl+Alt+Z", true), entry("Undo history", "", true)]);
        ctrl_z(&mut app);
        assert_eq!((steps(&app), app.state.message.as_deref()), (start.clone(), Some("Nothing to undo")), "a third does nothing");
        ctrl_alt_z(&mut app);
        assert_eq!(steps(&app), one, "Ctrl+Alt+Z redoes");
        // EDIT's Redo does what Ctrl+Alt+Z does.
        app.menu_item(EDIT_MENU, 1);
        assert_eq!(steps(&app), two);
        app.menu_item(EDIT_MENU, 0);
        assert_eq!(steps(&app), one);
    }

    /// Alternate undo mode off: Ctrl+Z three times undoes the second click, redoes it and undoes it again; Ctrl+Alt+Z
    /// then undoes the first. EDIT has one entry naming what Ctrl+Z does next, "Redo step seq edit  Ctrl+Z" after an
    /// undo (spec: ui/settings-choices.md "Undo history: the four checks (2026-10-16)", Alternate undo mode Off).
    #[test]
    fn alternate_mode_off_toggles_the_last_step() {
        let mut app = App::new(None);
        prefs::set_check(&prefs::ALTERNATE_UNDO, false);
        let start = steps(&app);
        click_step(&mut app, 0, 0);
        let one = steps(&app);
        click_step(&mut app, 1, 1);
        let two = steps(&app);
        assert_eq!(edit_menu(&app), [entry("Undo step seq edit", "Ctrl+Z", true), entry("Undo history", "", true)]);
        ctrl_z(&mut app);
        assert_eq!(steps(&app), one, "undid the second click");
        assert_eq!(edit_menu(&app), [entry("Redo step seq edit", "Ctrl+Z", true), entry("Undo history", "", true)]);
        ctrl_z(&mut app);
        assert_eq!(steps(&app), two, "redid it");
        assert_eq!(edit_menu(&app), [entry("Undo step seq edit", "Ctrl+Z", true), entry("Undo history", "", true)]);
        ctrl_z(&mut app);
        assert_eq!(steps(&app), one, "undid it again");
        ctrl_alt_z(&mut app);
        assert_eq!(steps(&app), start, "Ctrl+Alt+Z steps back further: the first click undone");
        ctrl_z(&mut app);
        assert_eq!(steps(&app), one, "Ctrl+Z toggles that back");
        // EDIT's one entry does what Ctrl+Z does.
        app.menu_item(EDIT_MENU, 0);
        assert_eq!(steps(&app), start);
        prefs::set_check(&prefs::ALTERNATE_UNDO, true);
    }

    /// Ctrl+Shift+Z (Command+Shift+Z on macOS) redoes in either mode, where Ctrl+Z alone would undo or toggle (a Lemon
    /// Studio addition; spec: ui/settings-choices.md "Undo history: the four checks (2026-10-16)").
    #[test]
    fn ctrl_shift_z_redoes_in_either_mode() {
        for alternate in [true, false] {
            let mut app = App::new(None);
            prefs::set_check(&prefs::ALTERNATE_UNDO, alternate);
            click_step(&mut app, 0, 0);
            let one = steps(&app);
            click_step(&mut app, 1, 1);
            let two = steps(&app);
            ctrl_z(&mut app);
            assert_eq!(steps(&app), one, "alternate undo mode {alternate}: undone");
            ctrl_shift_z(&mut app);
            assert_eq!(steps(&app), two, "alternate undo mode {alternate}: redone");
            ctrl_shift_z(&mut app);
            let nothing = (two.clone(), Some("Nothing to redo"));
            assert_eq!((steps(&app), app.state.message.as_deref()), nothing, "alternate undo mode {alternate}");
        }
        prefs::set_check(&prefs::ALTERNATE_UNDO, true);
    }

    /// EDIT with an empty history: only Undo, greyed out (spec: ui/menus.md "EDIT"; ui/settings-choices.md "Undo
    /// history: the four checks (2026-10-16)").
    #[test]
    fn edit_menu_with_no_history() {
        let app = App::new(None);
        assert_eq!(edit_menu(&app), [entry("Undo", "Ctrl+Z", false), entry("Undo history", "", true)]);
    }

    #[test]
    fn undoing_a_send_level_leaves_no_level_record() {
        // A route with no level record plays at unity; turning its send knob writes one, and undo takes it away again
        // instead of leaving one at unity (equivalence harness, System/Render tests/Hardcore.flp).
        let mut app = App::new(None);
        let s = &mut app.state;
        let t = s.project.mixer.iter().position(|m| m.index == 1).expect("track 1");
        s.project.mixer[t].routes = vec![0];
        s.project.mixer[t].send_levels.clear();
        let id = KnobId::Send(1, 0);
        knob(s, id, true);
        s.set_knob(id, 0.5);
        assert_eq!(s.project.mixer[t].send_levels, vec![(0, 0.5)]);
        assert!(undo(s).is_some());
        assert_eq!(s.project.mixer[t].send_levels, vec![], "no record left behind");
        assert!(redo(s).is_some());
        assert_eq!(s.project.mixer[t].send_levels, vec![(0, 0.5)]);
    }

    #[test]
    fn undo_and_redo_of_a_pattern_edit_leave_the_pattern_shown() {
        // As in FL 24.1.1 (2026-11-09): a note added in pattern 1, pattern 2 shown, undo and redo change pattern 1's
        // notes and leave pattern 2 shown (equivalence harness, redo to the end showed the pattern edited).
        let mut app = App::new(None);
        let s = &mut app.state;
        s.pattern = 1;
        crate::piano::snapshot_as(s, "Piano roll edit");
        crate::patterns::pat_mut(s, 1).notes.push(os_model::Note::step(0, 0));
        let edited = s.project.pattern(1).map(|p| p.notes.clone());
        s.pattern = 2;
        assert!(undo(s).is_some());
        assert_eq!((s.pattern, s.project.pattern(1).map(|p| p.notes.len())), (2, Some(0)));
        assert!(redo(s).is_some());
        assert_eq!((s.pattern, s.project.pattern(1).map(|p| p.notes.clone())), (2, edited));
    }

    #[test]
    fn a_knob_turn_stays_a_step_when_a_track_before_it_is_deleted() {
        // Track 3's separation wheeled, then track 2 deleted: track 3's place now holds track 4's separation, the
        // value track 3 had before the wheel. The wheel's step was judged on that and dropped as a no-op; both steps
        // stay, and undoing them gives the project back (equivalence harness, nucleon - Fruity Delay 3).
        let mut app = App::new(None);
        let id = KnobId::MixSep(3);
        let start = app.state.project.clone();
        knob(&mut app.state, id, true);
        app.state.set_knob(id, 0.25);
        let steps = app.state.history.len();
        crate::mixer::run(&mut app, crate::mixer::MCmd::Delete(2));
        assert_eq!(app.state.history.len(), steps + 1, "the wheel's step stays");
        while undo(&mut app.state).is_some() {}
        assert_eq!(app.state.project.mixer, start.mixer);
    }

    /// Undo knob tweaks: on, a turn of a channel knob is a step and Ctrl+Z puts the knob back, the click before it
    /// staying; off, the turn makes no step and Ctrl+Z leaves the knob, undoing the click made before it (spec:
    /// ui/settings-choices.md "Undo history: the four checks (2026-10-16)", Undo knob tweaks).
    #[test]
    fn knob_tweaks_on_and_off() {
        let id = KnobId::ChanVol(0);
        for on in [true, false] {
            let mut app = App::new(None);
            prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, on);
            let start = steps(&app);
            click_step(&mut app, 0, 0);
            let clicked = steps(&app);
            let v0 = app.state.project.channels[0].volume;
            turn(&mut app, id, 40.0);
            let v1 = app.state.project.channels[0].volume;
            assert_ne!(v1, v0, "the knob turned");
            assert_eq!(app.state.history.len(), if on { 2 } else { 1 });
            ctrl_z(&mut app);
            let vol = app.state.project.channels[0].volume;
            if on {
                assert_eq!((vol, steps(&app)), (v0, clicked), "the knob back, the click kept");
            } else {
                assert_eq!((vol, steps(&app)), (v1, start), "the knob kept, the click undone");
            }
        }
        prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, true);
    }

    /// The browser's History: "Last reset" then the steps, oldest first; undone steps grey with the mirrored arrow; a
    /// new action drops them; newest first with Show recent changes at the top; a click on an entry goes there (spec:
    /// ui/settings-choices.md "Undo history: the four checks (2026-10-16)", Show undo history in the browser, Show
    /// recent changes at the top).
    #[test]
    fn history_folder_lists_greys_and_drops() {
        let mut app = App::new(None);
        let start = steps(&app);
        assert_eq!(history_rows(&mut app), [(LAST_RESET.into(), false, false, true)]);
        click_step(&mut app, 0, 0);
        click_step(&mut app, 1, 1);
        ctrl_z(&mut app);
        let seq = |undone: bool, now: bool| (STEP_SEQ_EDIT.to_string(), undone, undone, now);
        assert_eq!(history_rows(&mut app), [(LAST_RESET.into(), false, false, false), seq(false, true), seq(true, false)]);
        // Newest first: "Last reset" at the bottom.
        prefs::set_check(&prefs::RECENT_CHANGES_TOP, true);
        assert_eq!(history_rows(&mut app), [seq(true, false), seq(false, true), (LAST_RESET.into(), false, false, false)]);
        prefs::set_check(&prefs::RECENT_CHANGES_TOP, false);
        // A new action (a knob turn) drops the undone step: nothing to redo.
        turn(&mut app, KnobId::ChanVol(0), 40.0);
        let names: Vec<String> = history_rows(&mut app).into_iter().map(|r| r.0).collect();
        assert_eq!(names, [LAST_RESET, STEP_SEQ_EDIT, "Channel volume"]);
        assert!(history_rows(&mut app).iter().all(|r| !r.2), "none undone");
        ctrl_alt_z(&mut app);
        assert_eq!(app.state.message.as_deref(), Some("Nothing to redo"));
        // A click on "Last reset" undoes everything; on the newest entry, redoes it all.
        let rows = crate::views::browser::rows(&app.state);
        let at = |e: usize| rows.iter().position(|r| r.item == Item::History(e)).expect("history row");
        let (first, last) = (at(0), at(2));
        app.act(Action::BrowserRow(first));
        app.mouse_up();
        assert_eq!(steps(&app), start);
        assert!(app.state.history.undone(1) && app.state.history.undone(2) && app.state.history.current(0));
        assert!(app.drag.is_none(), "a history entry is not dragged");
        app.act(Action::BrowserRow(last));
        app.mouse_up();
        assert!(app.state.history.current(2));
    }

    /// Show undo history in the browser when undoing changes: off, Ctrl+Z leaves the browser where it is; on, the
    /// browser shows Current project ▸ History, opened (spec: ui/settings-choices.md "Undo history: the four checks
    /// (2026-10-16)").
    #[test]
    fn ctrl_z_shows_the_history_in_the_browser() {
        let mut app = App::new(None);
        click_step(&mut app, 0, 0);
        click_step(&mut app, 1, 1);
        app.state.show_browser = false;
        app.state.browser_tab = 2;
        let open = app.state.browser_open.clone();
        ctrl_z(&mut app);
        assert_eq!((app.state.show_browser, app.state.browser_tab, &app.state.browser_open), (false, 2, &open), "off by default");
        prefs::set_check(&prefs::UNDO_HISTORY_IN_BROWSER, true);
        ctrl_z(&mut app);
        assert!(app.state.show_browser);
        assert_eq!(app.state.browser_tab, 1);
        assert!(app.state.browser_open.contains("1:Current project/History"));
        assert_eq!(app.state.browser_sel.as_deref(), Some("1:Current project/History/0"), "where the project now is");
        prefs::set_check(&prefs::UNDO_HISTORY_IN_BROWSER, false);
    }

    /// Maximum undo levels: past it the oldest steps go, so those edits stay; the General page shows the value (spec:
    /// ui/settings-choices.md "Undo history: the four checks (2026-10-16)").
    #[test]
    fn max_levels_drop_the_oldest() {
        let mut app = App::new(None);
        assert_eq!(prefs::number(&prefs::MAX_UNDO_LEVELS), 100, "100 by default");
        prefs::set_number(&prefs::MAX_UNDO_LEVELS, 3);
        let shown = crate::views::settings::page(crate::views::settings::GENERAL, &app.state)
            .into_iter()
            .flat_map(|g| g.rows)
            .any(|r| matches!(r, crate::views::settings::Row::Value(v, "Maximum undo levels") if v == "3"));
        assert!(shown, "the General page shows the value");
        let start = crate::rack::row_steps(&app.state, 0, 5);
        for k in 0..5 {
            click_step(&mut app, 0, k);
        }
        assert_eq!(app.state.history.len(), 3);
        for _ in 0..4 {
            ctrl_z(&mut app);
        }
        let now = crate::rack::row_steps(&app.state, 0, 5);
        assert_eq!(now[..2], start[..2].iter().map(|b| !b).collect::<Vec<_>>()[..], "the two oldest clicks can no longer be undone");
        assert_eq!(now[2..], start[2..]);
        prefs::set_number(&prefs::MAX_UNDO_LEVELS, prefs::MAX_UNDO_LEVELS.default);
    }

    /// A drag on mixer track `t`'s volume fader, `dy` pixels down.
    fn fade(app: &mut App, t: u16, dy: f32) {
        app.mouse_move(100.0, 300.0);
        app.act(Action::Fader(t));
        app.mouse_move(100.0, 300.0 + dy);
        app.mouse_up();
    }

    fn names(s: &State) -> Vec<&str> {
        s.history.entries(&s.session.settings).into_iter().map(|e| e.1).collect()
    }

    /// A mixer fader drag is one step, "Mixer track volume", as EDIT names it; Ctrl+Z puts the fader back exactly and
    /// Ctrl+Alt+Z redoes it. A click without a move makes none, and with Undo knob tweaks off nor does a drag (OS).
    #[test]
    fn mixer_fader_drag_is_one_step() {
        let mut app = App::new(None);
        let vol = |app: &App| crate::mixer::track(&app.state, 1).map(|m| m.volume);
        let v0 = vol(&app);
        assert!(v0.is_some(), "insert 1 exists");
        fade(&mut app, 1, -30.0);
        let v1 = vol(&app);
        assert_ne!(v1, v0, "the fader moved");
        assert_eq!(names(&app.state), [LAST_RESET, MIXER_VOLUME]);
        assert_eq!(edit_menu(&app)[0], entry("Undo mixer track volume", "Ctrl+Z", true));
        ctrl_z(&mut app);
        assert_eq!(vol(&app), v0, "exactly back");
        ctrl_alt_z(&mut app);
        assert_eq!(vol(&app), v1, "redone");
        fade(&mut app, 1, 0.0);
        assert_eq!(app.state.history.len(), 1, "a click without a move");
        prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, false);
        fade(&mut app, 1, 20.0);
        assert_ne!(vol(&app), v1);
        assert_eq!(app.state.history.len(), 1, "Undo knob tweaks off");
        prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, true);
    }

    /// The mixer's faders `ts`, as values.
    fn volumes<const N: usize>(app: &App, ts: [u16; N]) -> [f64; N] {
        ts.map(|t| crate::mixer::track(&app.state, t).and_then(|m| m.volume).unwrap())
    }

    /// Puts tracks 1, 2, 3 at 0.2, 0.5 and 0.7, with 4 left alone, and selects `sel` with `current` as the current one.
    fn spread(app: &mut App, current: u16, sel: &[u16]) {
        group(app, [0.2, 0.5, 0.7], current, sel);
    }

    /// Puts tracks 1, 2, 3 at `levels` and selects `sel` with `current` as the current one.
    fn group(app: &mut App, levels: [f64; 3], current: u16, sel: &[u16]) {
        for (t, v) in [1, 2, 3].into_iter().zip(levels) {
            crate::mixer::track_mut(&mut app.state, t).unwrap().volume = Some(v);
        }
        app.state.selected_mixer = current;
        app.state.mixer.sel = sel.to_vec();
    }

    /// A fader's value in dB.
    fn db(v: f64) -> f64 {
        20.0 * os_engine::laws::fader_gain(v).log10()
    }

    /// Tracks 1, 2 and 3 are `want` dB apart, each measured from track 2.
    fn apart(app: &App, want: [f64; 3]) {
        let [a, b, c] = volumes(app, [1, 2, 3]).map(db);
        for (got, want) in [a - b, 0.0, c - b].into_iter().zip(want) {
            assert!((got - want).abs() < 1e-6, "{got} dB apart, want {want} ({a}, {b}, {c})");
        }
    }

    /// Each fader stops at the top on its own while the others go on, and when the pressed one reaches -INF they all do.
    /// Back at the press point in the same drag, they are all exactly where they were. Spec: ui/mixer.md §4.
    #[test]
    fn mixer_group_fader_at_the_ends_of_the_range() {
        let mut app = App::new(None);
        let before = [0.712, 0.592, 0.48];
        group(&mut app, before, 1, &[1, 2, 3]);
        app.mouse_move(100.0, 300.0);
        app.act(Action::Fader(2));
        app.mouse_move(100.0, -700.0);
        let [a, b, c] = volumes(&app, [1, 2, 3]);
        assert_eq!((a, b), (1.0, 1.0), "at the top");
        assert!((db(c) - db(before[2]) - (db(1.0) - db(before[1]))).abs() < 1e-6, "the lowest went on by the same dB: {c}");
        app.mouse_move(100.0, 1300.0);
        assert_eq!(volumes(&app, [1, 2, 3]), [0.0; 3], "the pressed one at -INF takes them all there");
        app.mouse_move(100.0, 300.0);
        assert_eq!(volumes(&app, [1, 2, 3]), before, "back at the press point");
        app.mouse_up();
    }

    /// A fader at -INF stays there while the others move, and a press on it sends them to the top. Spec: ui/mixer.md §4.
    #[test]
    #[ignore = "Lemon Studio group-fader semantics; AQUILA keeps ML Studio's group fader (current track, step name and gain law differ)"]
    fn mixer_group_fader_at_minus_inf() {
        let mut app = App::new(None);
        let before = [0.6, 0.5, 0.0];
        group(&mut app, before, 1, &[1, 2, 3]);
        fade(&mut app, 2, 20.0);
        let [a, b, c] = volumes(&app, [1, 2, 3]);
        assert!(a < before[0] && b < before[1] && c == 0.0, "{a}, {b}, {c}");
        fade(&mut app, 2, -40.0);
        let [a, b, c] = volumes(&app, [1, 2, 3]);
        assert!(a > before[0] && b > before[1] && c == 0.0, "{a}, {b}, {c}");
        ctrl_z(&mut app);
        ctrl_z(&mut app);
        assert_eq!(volumes(&app, [1, 2, 3]), before);
        fade(&mut app, 3, -40.0);
        let [a, b, c] = volumes(&app, [1, 2, 3]);
        assert_eq!((a, b), (1.0, 1.0), "the others at the top");
        assert!(c > 0.0 && c < 0.2, "the pressed one follows the mouse: {c}");
        ctrl_z(&mut app);
        assert_eq!(volumes(&app, [1, 2, 3]), before, "one step");
    }

    /// A fader stopped at the top stays there through new drags until the others have come down far enough, then they are
    /// as far apart as they were. A press on it brings the others back at once. Spec: ui/mixer.md §4.
    #[test]
    #[ignore = "Lemon Studio group-fader semantics; AQUILA keeps ML Studio's group fader (current track, step name and gain law differ)"]
    fn mixer_group_fader_keeps_the_differences_between_drags() {
        let before = [0.712, 0.592, 0.48];
        let want = [db(before[0]) - db(before[1]), 0.0, db(before[2]) - db(before[1])];
        let mut app = App::new(None);
        group(&mut app, before, 1, &[1, 2, 3]);
        fade(&mut app, 2, -1000.0);
        assert_eq!(volumes(&app, [1, 2])[..], [1.0, 1.0]);
        let mut stopped = false;
        while volumes(&app, [1])[0] == 1.0 {
            fade(&mut app, 2, 10.0);
            let [a, b, c] = volumes(&app, [1, 2, 3]);
            assert!(b < 1.0);
            assert!((db(c) - db(b) - want[2]).abs() < 1e-6, "the lowest stays as far from the pressed one");
            stopped |= a == 1.0;
        }
        assert!(stopped, "it stayed at the top for a drag at least");
        apart(&app, want);

        group(&mut app, before, 1, &[1, 2, 3]);
        app.state.mixer.faders = Default::default();
        fade(&mut app, 2, -1000.0);
        fade(&mut app, 1, 10.0);
        let a = volumes(&app, [1])[0];
        assert!(a < 1.0);
        apart(&app, want);
    }

    /// A group taken to -INF and released comes back as it was on the next drag. Spec: ui/mixer.md §4.
    #[test]
    #[ignore = "Lemon Studio group-fader semantics; AQUILA keeps ML Studio's group fader (current track, step name and gain law differ)"]
    fn mixer_group_fader_comes_back_from_minus_inf() {
        let before = [0.712, 0.592, 0.48];
        let want = [db(before[0]) - db(before[1]), 0.0, db(before[2]) - db(before[1])];
        let mut app = App::new(None);
        group(&mut app, before, 1, &[1, 2, 3]);
        fade(&mut app, 3, 1000.0);
        assert_eq!(volumes(&app, [1, 2, 3]), [0.0; 3]);
        fade(&mut app, 3, -60.0);
        assert!(volumes(&app, [3])[0] > 0.0);
        apart(&app, want);
    }

    /// Making the selection again starts from the faders as they are, even with the same tracks. So does anything else
    /// that moved a fader since the last drag. Spec: ui/mixer.md §4.
    #[test]
    fn mixer_group_fader_forgets_the_differences() {
        let before = [0.712, 0.592, 0.48];
        let mut app = App::new(None);
        group(&mut app, before, 1, &[1, 2, 3]);
        fade(&mut app, 2, -1000.0);
        crate::mixer::select(&mut app.state, 1, false);
        for t in [2, 3] {
            crate::mixer::select(&mut app.state, t, true);
        }
        let [_, _, c] = volumes(&app, [1, 2, 3]);
        fade(&mut app, 2, 10.0);
        let [a, b, c2] = volumes(&app, [1, 2, 3]);
        assert!(b < 1.0);
        assert!((a - b).abs() < 1e-9, "both were at the top, and that is what counts now: {a}, {b}");
        assert!((db(c2) - db(b) - (db(c) - db(1.0))).abs() < 1e-6);

        group(&mut app, before, 1, &[1, 2, 3]);
        fade(&mut app, 2, -1000.0);
        let c = volumes(&app, [3])[0];
        crate::mixer::track_mut(&mut app.state, 3).unwrap().volume = Some(c / 2.0);
        fade(&mut app, 2, 10.0);
        let [a, b, c2] = volumes(&app, [1, 2, 3]);
        assert!((a - b).abs() < 1e-9, "the fader moved by something else: they start from what they show: {a}, {b}");
        assert!((db(c2) - db(b) - (db(c / 2.0) - db(1.0))).abs() < 1e-6);

        group(&mut app, before, 1, &[1, 2, 3]);
        app.state.mixer.faders = Default::default();
        fade(&mut app, 2, -1000.0);
        ctrl_z(&mut app);
        assert_eq!(volumes(&app, [1, 2, 3]), before);
        fade(&mut app, 2, 10.0);
        apart(&app, [db(before[0]) - db(before[1]), 0.0, db(before[2]) - db(before[1])]);
    }

    /// The Master moves with the others when selected, and a press on its fader moves them all. Spec: ui/mixer.md §4.
    #[test]
    #[ignore = "Lemon Studio group-fader semantics; AQUILA keeps ML Studio's group fader (current track, step name and gain law differ)"]
    fn mixer_group_fader_with_the_master() {
        let mut app = App::new(None);
        spread(&mut app, 1, &[0, 1, 2]);
        let before = volumes(&app, [0, 1, 2, 3]);
        fade(&mut app, 1, 20.0);
        let after = volumes(&app, [0, 1, 2, 3]);
        assert!(after[0] < before[0] && after[2] < before[2], "{after:?}");
        assert_eq!(after[3], before[3]);
        fade(&mut app, 0, 20.0);
        let again = volumes(&app, [0, 1, 2, 3]);
        assert!(again[0] < after[0] && again[1] < after[1] && again[2] < after[2], "{again:?}");
        assert_eq!(app.state.selected_mixer, 0);
        assert_eq!(crate::mixer::selected(&app.state).len(), 3, "the selection stays");
    }

    /// A plain drag on the fader of a selected track moves every selected one by the same number of dB, and the others
    /// stay. The press keeps the selection and makes that track current. All of it is one step: Ctrl+Z puts every
    /// fader back exactly and Ctrl+Alt+Z redoes them. Spec: ui/mixer.md §2, §4.
    #[test]
    #[ignore = "Lemon Studio group-fader semantics; AQUILA keeps ML Studio's group fader (current track, step name and gain law differ)"]
    fn mixer_group_fader_drag_is_one_step() {
        let mut app = App::new(None);
        spread(&mut app, 1, &[1, 2, 3]);
        let (before, steps) = (volumes(&app, [1, 2, 3, 4]), app.state.history.len());
        fade(&mut app, 2, 40.0);
        let after = volumes(&app, [1, 2, 3, 4]);
        assert!(after[1] < before[1], "the pressed fader moved");
        assert_eq!(after[3], before[3], "a track outside the selection stays");
        let db = |v: f64| 20.0 * os_engine::laws::fader_gain(v).log10();
        let moved = db(after[1]) - db(before[1]);
        for i in [0, 2] {
            assert!((db(after[i]) - db(before[i]) - moved).abs() < 1e-9, "fader {i} moved {moved} dB too");
        }
        assert_eq!(app.state.selected_mixer, 2, "the pressed track is current");
        assert_eq!(crate::mixer::selected(&app.state), [2, 1, 3], "the selection stays");
        assert_eq!(app.state.history.len(), steps + 1, "one step");
        assert_eq!(edit_menu(&app)[0], entry("Undo mixer track volume", "Ctrl+Z", true));
        ctrl_z(&mut app);
        assert_eq!(volumes(&app, [1, 2, 3, 4]), before, "exactly back");
        ctrl_alt_z(&mut app);
        assert_eq!(volumes(&app, [1, 2, 3, 4]), after, "redone");
    }

    /// A click on the fader of a selected track moves nothing and makes no step, and the selection stays. A drag there
    /// with Undo knob tweaks off moves them all without one (OS, as for one fader).
    #[test]
    #[ignore = "Lemon Studio group-fader semantics; AQUILA keeps ML Studio's group fader (current track, step name and gain law differ)"]
    fn mixer_group_fader_click_and_no_undo_knob_tweaks() {
        let mut app = App::new(None);
        spread(&mut app, 1, &[1, 2, 3]);
        let (before, steps) = (volumes(&app, [1, 2, 3]), app.state.history.len());
        fade(&mut app, 3, 0.0);
        assert_eq!(volumes(&app, [1, 2, 3]), before, "nothing moved");
        assert_eq!(app.state.history.len(), steps, "no step");
        assert_eq!((app.state.selected_mixer, crate::mixer::selected(&app.state)), (3, vec![3, 1, 2]));
        prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, false);
        fade(&mut app, 3, 20.0);
        prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, true);
        let after = volumes(&app, [1, 2, 3]);
        assert!((0..3).all(|i| after[i] < before[i]), "all moved");
        assert_eq!(app.state.history.len(), steps, "Undo knob tweaks off");
    }

    /// A drag on a fader outside the selection moves that one alone, and it alone is selected now.
    #[test]
    fn mixer_fader_drag_outside_the_selection_moves_one() {
        let mut app = App::new(None);
        spread(&mut app, 1, &[1, 2]);
        let before = volumes(&app, [1, 2, 3]);
        fade(&mut app, 3, 20.0);
        let after = volumes(&app, [1, 2, 3]);
        assert_eq!(after[..2], before[..2], "the selection's faders stay");
        assert!(after[2] < before[2]);
        assert_eq!(crate::mixer::selected(&app.state), [3], "it alone is selected now");
    }

    /// Press and release on fader `t` with Alt held, moving the mouse in between. Returns the hint bar's text right after
    /// the press.
    fn alt_click_fader(app: &mut App, t: u16) -> String {
        app.alt = true;
        app.mouse_move(100.0, 300.0);
        app.act(Action::Fader(t));
        let hint = app.hint.to_string();
        app.mouse_move(100.0, 360.0);
        app.mouse_up();
        app.alt = false;
        hint
    }

    /// Alt+click puts a fader back at unity, from below or above it, as a step of its own: Ctrl+Z brings back the value
    /// before the click, a second one undoes the drag before that, and Ctrl+Alt+Z redoes them. No drag follows the press.
    /// A fader already at unity makes no step, and with Undo knob tweaks off it resets without one (OS). Spec:
    /// ui/mixer.md §4.
    #[test]
    #[ignore = "Lemon Studio group-fader semantics; AQUILA keeps ML Studio's group fader (current track, step name and gain law differ)"]
    fn mixer_fader_alt_click_is_one_step() {
        const UNITY: Option<f64> = Some(0.8);
        let mut app = App::new(None);
        let vol = |app: &App, t| crate::mixer::track(&app.state, t).and_then(|m| m.volume);
        let v0 = vol(&app, 1);
        assert_eq!(v0, UNITY, "a new track is at unity");
        fade(&mut app, 1, 40.0);
        let v1 = vol(&app, 1);
        assert_ne!(v1, UNITY, "the fader moved");
        assert_eq!(alt_click_fader(&mut app, 1), "Volume: 100%  0.0dB  1.00");
        assert_eq!(vol(&app, 1), UNITY, "at unity, and the mouse moving after the press did not move it");
        assert!(app.state.mixer.sel.is_empty());
        assert_eq!(app.state.selected_mixer, 1, "the strip is selected");
        assert_eq!(names(&app.state), [LAST_RESET, MIXER_VOLUME, MIXER_VOLUME], "a step of its own");
        assert_eq!(edit_menu(&app)[0], entry("Undo mixer track volume", "Ctrl+Z", true));
        ctrl_z(&mut app);
        assert_eq!(vol(&app, 1), v1, "the value before the click");
        ctrl_z(&mut app);
        assert_eq!(vol(&app, 1), v0, "the drag undone");
        ctrl_alt_z(&mut app);
        assert_eq!(vol(&app, 1), v1);
        ctrl_alt_z(&mut app);
        assert_eq!(vol(&app, 1), UNITY, "redone");
        let steps = app.state.history.len();
        alt_click_fader(&mut app, 1);
        assert_eq!(app.state.history.len(), steps, "nothing changed");
        fade(&mut app, 2, -30.0);
        assert!(vol(&app, 2) > UNITY, "above unity");
        alt_click_fader(&mut app, 2);
        assert_eq!(vol(&app, 2), UNITY, "from above");
        fade(&mut app, 0, 30.0);
        assert_ne!(vol(&app, 0), UNITY, "the Master's fader moved");
        alt_click_fader(&mut app, 0);
        assert_eq!(vol(&app, 0), UNITY, "the Master's too");
        fade(&mut app, 3, 40.0);
        let steps = app.state.history.len();
        prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, false);
        alt_click_fader(&mut app, 3);
        assert_eq!(vol(&app, 3), UNITY);
        assert_eq!(app.state.history.len(), steps, "Undo knob tweaks off");
        prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, true);
    }

    /// With several tracks selected, Alt+click on the fader of a selected one resets nothing: the selection stays and
    /// that track becomes current. On any other fader it resets that one, which becomes the only one selected. No undo
    /// step where nothing moved (OS: the original adds one). Spec: ui/mixer.md §4.
    #[test]
    fn mixer_fader_alt_click_with_several_selected() {
        let mut app = App::new(None);
        for (t, v) in [(1, 0.2), (2, 0.3), (3, 0.4)] {
            crate::mixer::track_mut(&mut app.state, t).unwrap().volume = Some(v);
        }
        let vols = |app: &App| [1, 2, 3].map(|t| crate::mixer::track(&app.state, t).and_then(|m| m.volume).unwrap());
        app.state.selected_mixer = 1;
        app.state.mixer.sel = vec![1, 2];
        let steps = app.state.history.len();
        alt_click_fader(&mut app, 2);
        assert_eq!(vols(&app), [0.2, 0.3, 0.4], "nothing resets");
        assert_eq!(app.state.history.len(), steps, "no step");
        assert_eq!(app.state.selected_mixer, 2, "the pressed track is current");
        assert_eq!(crate::mixer::selected(&app.state), [2, 1], "the selection stays");
        alt_click_fader(&mut app, 3);
        assert_eq!(vols(&app), [0.2, 0.3, 0.8], "only the one outside the selection");
        assert_eq!(app.state.history.len(), steps + 1);
        assert_eq!(crate::mixer::selected(&app.state), [3], "it alone is selected now");
    }

    /// Press and release on knob `id` with Alt held, moving the mouse in between. Returns the hint bar's text right after
    /// the press.
    fn alt_click_knob(app: &mut App, id: KnobId) -> String {
        app.alt = true;
        app.mouse_move(100.0, 300.0);
        app.act(Action::Knob(id));
        let hint = app.hint.to_string();
        app.mouse_move(100.0, 360.0);
        app.mouse_up();
        app.alt = false;
        hint
    }

    /// Alt+click puts a mixer track's pan or stereo separation knob back at its default, from either side, as a step of
    /// its own: Ctrl+Z brings back the value before the click, a second one undoes the drag before that, and Ctrl+Alt+Z
    /// redoes them. No drag follows the press. A knob already at its default makes no step, and with Undo knob tweaks off
    /// it resets without one (OS). Spec: ui/mixer.md §4.
    #[test]
    fn mixer_knob_alt_click_is_one_step() {
        let knobs: [(fn(u16) -> KnobId, &str, &str, &str); 2] = [
            (KnobId::MixPan, "Mixer track panning", "Undo mixer track panning", "Panning: Centered"),
            (KnobId::MixSep, "Mixer track stereo separation", "Undo mixer track stereo separation", "Stereo separation: Original"),
        ];
        for (knob, name, undo_entry, default) in knobs {
            let mut app = App::new(None);
            let text = |app: &App, id| app.state.knob_text(id);
            let k = knob(1);
            assert_eq!(text(&app, k), default, "a new track's");
            turn(&mut app, k, 40.0);
            let moved = text(&app, k);
            assert_ne!(moved, default, "the knob moved");
            assert_eq!(alt_click_knob(&mut app, k), default);
            assert_eq!(app.state.knob(k), 0.5, "at its default, and the mouse moving after the press did not move it");
            assert_eq!(names(&app.state), [LAST_RESET, name, name], "a step of its own");
            assert_eq!(edit_menu(&app)[0], entry(undo_entry, "Ctrl+Z", true));
            ctrl_z(&mut app);
            assert_eq!(text(&app, k), moved, "the value before the click");
            ctrl_z(&mut app);
            assert_eq!(text(&app, k), default, "the drag undone");
            ctrl_alt_z(&mut app);
            assert_eq!(text(&app, k), moved);
            ctrl_alt_z(&mut app);
            assert_eq!(text(&app, k), default, "redone");
            let steps = app.state.history.len();
            alt_click_knob(&mut app, k);
            assert_eq!(app.state.history.len(), steps, "nothing changed");
            turn(&mut app, knob(2), -30.0);
            assert_ne!(text(&app, knob(2)), default, "the other side");
            alt_click_knob(&mut app, knob(2));
            assert_eq!(app.state.knob(knob(2)), 0.5, "from the other side");
            turn(&mut app, knob(0), 30.0);
            assert_ne!(text(&app, knob(0)), default, "the Master's knob moved");
            alt_click_knob(&mut app, knob(0));
            assert_eq!(app.state.knob(knob(0)), 0.5, "the Master's too");
            turn(&mut app, knob(3), 40.0);
            let steps = app.state.history.len();
            prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, false);
            alt_click_knob(&mut app, knob(3));
            assert_eq!(app.state.knob(knob(3)), 0.5);
            assert_eq!(app.state.history.len(), steps, "Undo knob tweaks off");
            prefs::set_check(&prefs::UNDO_KNOB_TWEAKS, true);
        }
    }

    /// With several tracks selected, Alt+click on a pan or stereo separation knob resets only that knob, unlike a fader's,
    /// and the selection stays, in it or outside it. The step undoes only that knob. Spec: ui/mixer.md §4.
    #[test]
    fn mixer_knob_alt_click_with_several_selected() {
        const OFF: f32 = 0.25;
        const DEFAULT: f32 = 0.5;
        let mut app = App::new(None);
        for t in 1..=4 {
            app.state.set_knob(KnobId::MixPan(t), OFF);
            app.state.set_knob(KnobId::MixSep(t), OFF);
        }
        let at = |app: &App| [1, 2, 3, 4].map(|t| [app.state.knob(KnobId::MixPan(t)), app.state.knob(KnobId::MixSep(t))]);
        app.state.selected_mixer = 1;
        app.state.mixer.sel = vec![1, 2, 3];
        let steps = app.state.history.len();
        assert_eq!(alt_click_knob(&mut app, KnobId::MixPan(2)), "Panning: Centered");
        assert_eq!(at(&app), [[OFF, OFF], [DEFAULT, OFF], [OFF, OFF], [OFF, OFF]], "a selected track's pan, only that one");
        assert_eq!(app.state.history.len(), steps + 1);
        assert_eq!(crate::mixer::selected(&app.state), [1, 2, 3], "the selection stays");
        assert_eq!(alt_click_knob(&mut app, KnobId::MixSep(1)), "Stereo separation: Original");
        assert_eq!(at(&app), [[OFF, DEFAULT], [DEFAULT, OFF], [OFF, OFF], [OFF, OFF]], "the current track's separation, only that one");
        assert_eq!(app.state.history.len(), steps + 2);
        assert_eq!(crate::mixer::selected(&app.state), [1, 2, 3], "the selection stays");
        alt_click_knob(&mut app, KnobId::MixPan(4));
        assert_eq!(at(&app), [[OFF, DEFAULT], [DEFAULT, OFF], [OFF, OFF], [DEFAULT, OFF]], "a knob outside the selection");
        assert_eq!(crate::mixer::selected(&app.state), [1, 2, 3], "the selection stays");
        ctrl_z(&mut app);
        assert_eq!(at(&app), [[OFF, DEFAULT], [DEFAULT, OFF], [OFF, OFF], [OFF, OFF]], "the step undoes that knob alone");
    }

    /// A generator added to the rack is one step, "Add channel" (`control::edit_app`): undone, the channel goes and its
    /// instance is kept; redone, the channel comes back with it (`control::host`).
    #[test]
    fn an_added_generator_is_one_step() {
        let mut a = App::new(None);
        a.plugins = crate::plugins::Plugins::default();
        a.plugins.available = crate::plugins::builtin();
        let n = a.state.project.channels.len();
        let sampler = a.plugins.index_of(crate::plugins::LEMON_SAMPLER).unwrap();
        let trio = a.plugins.index_of(crate::osc3::LEMON_TRIO).unwrap();
        crate::plugin_menu::add_generator(&mut a, sampler, None);
        crate::plugin_menu::add_generator(&mut a, trio, None);
        assert_eq!(a.state.project.channels.len(), n + 2);
        assert_eq!(names(&a.state), [LAST_RESET, ADD_CHANNEL, ADD_CHANNEL]);
        a.plugin_tick();
        assert!(a.plugins.hosted.contains_key(&(n + 1)), "the Trio is hosted");
        assert_eq!(undo(&mut a.state).as_deref(), Some(ADD_CHANNEL));
        a.plugin_tick();
        assert_eq!((a.state.project.channels.len(), a.state.selected_channel), (n + 1, n), "the Trio channel went");
        assert!(!a.plugins.hosted.contains_key(&(n + 1)), "and its instance");
        assert_eq!(redo(&mut a.state).as_deref(), Some(ADD_CHANNEL));
        a.plugin_tick();
        assert_eq!(a.state.project.channels.len(), n + 2);
        assert!(a.plugins.hosted.contains_key(&(n + 1)), "its instance is back");
        assert_eq!(a.state.project.channels[n + 1].plugin, Some(crate::osc3::file_name(crate::osc3::LEMON_TRIO).to_string()));
        undo(&mut a.state);
        undo(&mut a.state);
        assert_eq!(a.state.project.channels.len(), n, "both gone");
    }

    /// A channel delete is one step, "Delete channel": undone, the channel is back in its row with its notes and the
    /// rows below move back down; redone, it goes again (OS). Its instrument follows (`control::host`).
    #[test]
    fn a_channel_delete_is_one_step() {
        let mut app = App::new(None);
        assert!(app.state.project.channels.len() >= 3);
        app.state.project.patterns[0].notes = vec![os_model::Note::step(1, 0), os_model::Note::step(2, 4)];
        let (chans, pats) = (app.state.project.channels.clone(), app.state.project.patterns.clone());
        crate::rack::delete_step(&mut app, &[1]);
        let (gone_chans, gone_pats) = (app.state.project.channels.clone(), app.state.project.patterns.clone());
        assert_eq!(gone_chans.len(), chans.len() - 1);
        assert_eq!(names(&app.state), [LAST_RESET, DELETE_CHANNEL]);
        ctrl_z(&mut app);
        assert_eq!((&app.state.project.channels, &app.state.project.patterns), (&chans, &pats), "all back");
        ctrl_alt_z(&mut app);
        assert_eq!((&app.state.project.channels, &app.state.project.patterns), (&gone_chans, &gone_pats), "deleted again");
    }

    /// Settings > Project: the bar, its mode and the panning law are steps, named as the control plane's commands
    /// name them ("Time signature"), put back by Ctrl+Z (OS).
    #[test]
    fn project_settings_are_steps() {
        let mut app = App::new(None);
        let now = |app: &App| {
            let p = &app.state.project;
            (p.bar, p.bar_as_signature, p.panning_law)
        };
        let start = now(&app);
        app.set_panning_law(2);
        app.set_bar(3, 4);
        app.set_time_mode(!app.state.project.bar_is_signature());
        let sig = crate::control::command::TIME_SIGNATURE;
        assert_eq!(names(&app.state), [LAST_RESET, "Panning law", sig, sig]);
        app.set_panning_law(2);
        assert_eq!(app.state.history.len(), 3, "the same value again makes no step");
        assert_eq!(edit_menu(&app)[0], entry("Undo time signature", "Ctrl+Z", true));
        ctrl_z(&mut app);
        assert_eq!(app.state.project.bar(), (3, 4), "the mode back");
        ctrl_z(&mut app);
        ctrl_z(&mut app);
        assert_eq!(now(&app), start);
        ctrl_alt_z(&mut app);
        assert_eq!(app.state.project.panning_law, Some(2));
    }

    /// The timebase is a "Project settings" step: undone, the ticks a lower timebase rounded come back exactly; redone,
    /// the rounded ones; the same timebase again makes no step (OS).
    #[test]
    fn a_timebase_change_is_a_step() {
        let mut app = App::new(None);
        app.set_timebase(96);
        app.state.project.patterns[0].notes = vec![os_model::Note { length: 7, ..os_model::Note::step(0, 5) }];
        let before = app.state.project.clone();
        app.set_timebase(24);
        app.set_timebase(24);
        assert_eq!(names(&app.state), [LAST_RESET, PROJECT_SETTINGS]);
        let n = app.state.project.patterns[0].notes[0];
        assert_eq!((n.position, n.length), (1, 2), "rounded to the new ticks");
        let after = app.state.project.clone();
        ctrl_z(&mut app);
        assert_eq!(app.state.project, before, "every tick back");
        assert!(app.state.retimed, "playback stops");
        ctrl_alt_z(&mut app);
        assert_eq!(app.state.project, after);
        app.plugin_tick();
        assert!(!app.state.retimed);
    }

    /// Settings > Info: an accepted box edit and a genre picked are each one step (`control::edit`); an edit that changes
    /// nothing and one dropped with Escape make none (OS).
    #[test]
    fn project_info_edits_are_steps() {
        use crate::views::settings::InfoField;
        use winit::keyboard::{Key, NamedKey};
        let mut app = App::new(None);
        let start = app.state.project.info.clone();
        let type_in = |app: &mut App, field: InfoField, text: &str| {
            app.info_act(field);
            app.state.settings.info_edit.as_mut().unwrap().text.set(text);
        };
        type_in(&mut app, InfoField::Title, "  Song ");
        crate::project_info::accept_info(&mut app.state);
        type_in(&mut app, InfoField::Title, "Song");
        crate::project_info::accept_info(&mut app.state);
        type_in(&mut app, InfoField::Author, "Someone");
        app.state.settings.info_edit = None;
        app.info_act(InfoField::Author);
        app.state.settings.open = true;
        app.state.settings.tab = crate::views::settings::INFO;
        app.info_key(&Key::Named(NamedKey::Escape), false, false);
        app.set_genre(Some(crate::project_info::GENRES[0]));
        let info = crate::control::command::SONG_INFO;
        assert_eq!(names(&app.state), [LAST_RESET, info, info]);
        assert_eq!(app.state.project.info.title.as_deref(), Some("Song"));
        ctrl_z(&mut app);
        assert_eq!(app.state.project.info.genre, start.genre, "the genre back");
        ctrl_z(&mut app);
        assert_eq!(app.state.project.info, start);
        ctrl_alt_z(&mut app);
        assert_eq!(app.state.project.info.title.as_deref(), Some("Song"));
    }

    /// A generator inserted higher up the rack is one step, "Add channel": undone, it goes and the rows under it move
    /// back up with their notes; redone, it comes back in its row with its instance (`control::host`).
    #[test]
    fn an_inserted_generator_is_one_step() {
        let mut a = App::new(None);
        a.plugins = crate::plugins::Plugins::default();
        a.plugins.available = crate::plugins::builtin();
        let trio = a.plugins.index_of(crate::osc3::LEMON_TRIO).unwrap();
        assert!(a.state.project.channels.len() >= 3);
        a.state.project.patterns[0].notes = vec![os_model::Note::step(1, 0), os_model::Note::step(2, 4)];
        let (chans, pats) = (a.state.project.channels.clone(), a.state.project.patterns.clone());
        crate::plugin_menu::add_generator(&mut a, trio, Some(0));
        a.plugin_tick();
        let trio_name = Some(crate::osc3::LEMON_TRIO.to_string());
        assert_eq!(a.plugins.descriptor(1).map(|d| d.name), trio_name, "hosted in its row");
        let (more, moved) = (a.state.project.channels.clone(), a.state.project.patterns.clone());
        assert_eq!((more.len(), a.state.selected_channel), (chans.len() + 1, 1));
        assert_ne!(moved, pats, "the notes follow their rows");
        assert_eq!(names(&a.state), [LAST_RESET, ADD_CHANNEL]);
        ctrl_z(&mut a);
        a.plugin_tick();
        assert_eq!((&a.state.project.channels, &a.state.project.patterns), (&chans, &pats), "all as before");
        assert_ne!(a.plugins.descriptor(1).map(|d| d.name), trio_name, "the instance goes");
        ctrl_alt_z(&mut a);
        a.plugin_tick();
        assert_eq!((&a.state.project.channels, &a.state.project.patterns), (&more, &moved), "inserted again");
        assert_eq!(a.plugins.descriptor(1).map(|d| d.name), trio_name, "with its instance");
    }

    /// Replace is one step, "Replace channel": undone, the channel and its old instrument come back; redone, the new
    /// one (`control::host`: the channel takes a new id, the old instrument is kept by the old one's).
    #[test]
    fn replace_is_one_step() {
        let mut a = App::new(None);
        a.plugins = crate::plugins::Plugins::default();
        a.plugins.available = crate::plugins::builtin();
        a.plugin_tick();
        a.plugin_tick();
        let ticks = |a: &mut App| (0..3).for_each(|_| a.plugin_tick());
        let name = |a: &App| a.plugins.descriptor(0).map(|d| d.name);
        let (old, old_name) = (a.state.project.channels[0].clone(), name(&a));
        assert!(old_name.is_some());
        let trio = a.plugins.index_of(crate::osc3::LEMON_TRIO).unwrap();
        crate::plugin_menu::replace_generator(&mut a, trio, 0);
        ticks(&mut a);
        let new = a.state.project.channels[0].clone();
        assert_ne!(new, old);
        assert_eq!(names(&a.state), [LAST_RESET, REPLACE_CHANNEL]);
<<<<<<< HEAD
        assert_eq!(name(&a), Some(crate::osc3::LEMON_TRIO.to_string()));
||||||| 1e1823b5
        (a.state.pending_plugin, a.state.rows_moved) = (None, Vec::new());
        ctrl_z(&mut a);
        assert_eq!(a.state.project.channels[0], old);
        let map: Vec<Option<usize>> = (0..a.state.project.channels.len()).map(|r| (r > 0).then_some(r)).collect();
        assert_eq!(a.state.rows_moved.last().unwrap(), &(map, back), "the new instance goes, the old one comes back");
        assert_eq!(a.state.pending_plugin, None);
        ctrl_alt_z(&mut a);
        assert_eq!(a.state.project.channels[0], new);
        assert_eq!((a.state.pending_plugin, a.state.rows_moved.last().unwrap().1.is_empty()), (Some((0, trio)), true), "from its defaults");
        // A saved state is handed over each way: undone again, the same one.
        let ch = a.state.project.channels[1].clone();
        record(&mut a.state, REPLACE_CHANNEL, Snap::Replace(Box::new(Replaced { row: 1, ch, host: Some((7, Some(vec![1, 2]))), other: None })));
        a.state.project.channels[1].name = Some("New".into());
=======
        (a.state.pending_plugin, a.state.rows_moved) = (None, Vec::new());
        ctrl_z(&mut a);
        assert_eq!(a.state.project.channels[0], old);
        let map: Vec<Option<usize>> = (0..a.state.project.channels.len()).map(|r| (r > 0).then_some(r)).collect();
        assert_eq!(a.state.rows_moved.last().unwrap(), &(map, back), "the new instance goes, the old one comes back");
        assert_eq!(a.state.pending_plugin, None);
        ctrl_alt_z(&mut a);
        assert_eq!(a.state.project.channels[0], new);
        assert_eq!((a.state.pending_plugin, a.state.rows_moved.last().unwrap().1.is_empty()), (Some((0, trio)), true), "from its defaults");
        // A saved state is handed over each way: undone again, the same one.
        let ch = a.state.project.channels[1].clone();
        record(&mut a.state, REPLACE_CHANNEL, Snap::Replace(Box::new(Replaced { row: 1, ch, host: Some((7, Some(vec![1, 2]))), other: None, modulation:Vec::new() })));
        a.state.project.channels[1].name = Some("New".into());
>>>>>>> ml-new
        for _ in 0..2 {
            ctrl_z(&mut a);
            ticks(&mut a);
            assert_eq!((&a.state.project.channels[0], name(&a)), (&old, old_name.clone()), "the old instrument back");
            ctrl_alt_z(&mut a);
            ticks(&mut a);
            assert_eq!((&a.state.project.channels[0], name(&a)), (&new, Some(crate::osc3::LEMON_TRIO.to_string())));
            assert_eq!(a.state.hosted_rows.iter().filter(|&&r| r == 0).count(), 1);
        }
    }

    /// Put undone recordings in the recycle bin: stored and shown, on by default; Lemon Studio does not record yet
    /// (spec: ui/settings-choices.md "Undo history: the four checks (2026-10-16)").
    #[test]
    fn recycle_bin_check_is_kept() {
        assert!(prefs::check(&prefs::UNDONE_RECORDINGS_TO_BIN));
        assert!(!prefs::toggle(&prefs::UNDONE_RECORDINGS_TO_BIN));
        assert!(!prefs::check(&prefs::UNDONE_RECORDINGS_TO_BIN));
        prefs::set_check(&prefs::UNDONE_RECORDINGS_TO_BIN, true);
    }
}

/// A plugin parameter set by Lemon Studio (type-in, Set..., Paste value).
pub const PLUGIN_PARAMETER: &str = "Plugin parameter";

/// Settings > Info's text changed (`project_info`).
pub const PROJECT_INFO: &str = "Project info";

/// The rack's last rows, from row `from` on, with its filter groups, filter and selection: what FILE ▸ Import ▸ MIDI
/// file adds to the open project (spec: ui/midi-files.md §10.7). Rows only come and go at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Tail {
    pub from: usize,
    pub chans: Vec<os_model::Channel>,
    pub groups: Vec<crate::rack::Group>,
    pub filter: crate::rack::Filter,
    pub unsorted_at: Option<usize>,
    pub sel: std::collections::BTreeSet<usize>,
    pub selected: usize,
}

/// Channel `row` on one side of Replace ▸ (`crate::plugin_menu::replace_generator`). Put back, its instrument is hosted
/// as `host` says: (`Plugins::available` index, saved state; no state: from its defaults); `None`: none is, or Lemon
/// Sampler hosts from the channel's settings. `other` is how the other side's is hosted: a swap hands it over, as the
/// instance's state at the swap is out of the history's reach.
#[derive(Debug, Clone, PartialEq)]
pub struct Replaced {
    pub row: usize,
    pub ch: os_model::Channel,
    pub host: Option<(usize, Option<Vec<u8>>)>,
    pub other: Option<(usize, Option<Vec<u8>>)>,
}

/// What Settings > Project changes besides the timebase (`Timebase`): the bar and its
/// mode, the panning law, Play truncated notes in clips and Automatic crossfades (spec: ui/settings-choices.md
/// "Project"). An OS addition: FL's history was not checked for these.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub bar: Option<(u16, u16)>,
    pub bar_as_signature: Option<bool>,
    pub panning_law: Option<u8>,
    pub play_truncated: bool,
    pub auto_crossfades: Option<bool>,
}

/// The rack on one side of a channel delete (`crate::rack::delete_rows`): the channels and everything that refers to
/// them (notes, control points, automation clips, playlist clips, initial values), the rack's groups, filter and
/// selection. `full`: this side has the deleted rows, `gone` (rows of the full rack). `back`: the deleted rows'
/// instruments as the delete found them (row, `Plugins::available` index, saved state), hosted again by an undo.
#[derive(Debug, Clone, PartialEq)]
pub struct Rows {
    pub ara_links: Vec<(u16, usize, os_model::SlotPlugin)>,
    pub vocal_edits:Vec<os_model::vocal::Edit>,
    pub audio_edits:Vec<os_model::audio_edit::Document>,
    pub mpe_channels:Vec<(u16,os_model::mpe::Config)>,
    pub clip_fx_channels:Vec<u16>,
    pub clip_picker_order: Vec<os_model::ClipSource>,
    pub original_values: std::collections::HashMap<u16, f64>,
    pub full: bool,
    pub gone: Vec<usize>,
    pub back: Vec<(usize, usize, Vec<u8>)>,
    pub channels: Vec<os_model::Channel>,
    pub patterns: Vec<os_model::Pattern>,
    pub automations: Vec<os_model::Automation>,
    pub arrangements: Vec<os_model::Arrangement>,
    pub init_controls: Vec<os_model::InitControl>,
    pub groups: Vec<crate::rack::Group>,
    pub filter: crate::rack::Filter,
    pub unsorted_at: Option<usize>,
    pub sel: std::collections::BTreeSet<usize>,
    pub selected: usize,
}

/// Puts Replace's side `r` back (`Snap::Replace`): the channel, and on the next tick its instrument (`State::rows_moved`
/// drops the row's instance and hosts a saved one; `State::pending_plugin` one from its defaults).
fn put_replaced(s: &mut State, r: Replaced) {
    let Replaced { row, ch, host, .. } = r;
    let Some(c) = s.project.channels.get_mut(row) else { return };
    *c = ch;
    s.hosted_rows.retain(|&x| x != row);
    s.sample_loads.retain(|&(x, _)| x != row);
    if s.pending_plugin.is_some_and(|(x, _)| x == row) {
        s.pending_plugin = None;
    }
    let map = (0..s.project.channels.len()).map(|x| (x != row).then_some(x)).collect();
    let back = match &host {
        Some((index, Some(blob))) => vec![(row, *index, blob.clone())],
        _ => Vec::new(),
    };
    s.rows_moved.push((map, back));
    if let Some((index, None)) = host {
        s.pending_plugin = Some((row, index));
    }
    s.selected_channel = row;
    s.rack.select_only(row);
}

/// Before channel rows `gone` are deleted (the channel menu's Delete..., Delete on the rack, Purge unused audio
/// clips): one step, "Delete channel", holding the rack and `back`, the rows' instruments (row, `Plugins::available`
/// index, saved state); undone, the channels, their notes and clips and their instruments come back.
pub fn delete_channels(s: &mut State, mut gone: Vec<usize>, back: Vec<(usize, usize, Vec<u8>)>) {
    gone.sort_unstable();
    gone.dedup();
    let snap = Snap::Rows(Box::new(Rows::now(s, true, gone, back)));
    record(s, DELETE_CHANNEL, snap);
}
