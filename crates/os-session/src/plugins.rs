// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Hosted plugins (any format, through the `os-host` layer): the plugins known (built in, and found by the plugin scan,
//! `plugin_db` / `plugin_scan`), one instance per plugin channel or mixer slot, their windows, and the instrument /
//! effect lists the transport plays.
//!
// spec: plugins/plugin-formats.md (hosting, Lemon Sampler state), ui/plugin-manager.md §4 (scan results, loading for
// use), ui/plugin-window.md, plugins/host-link.md (Lemon plugins join the window strip)


#[path = "knob_text.rs"]
pub mod knob_text;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use os_host::{Descriptor, Library, SharedPlugin};
use os_engine::{SharedEffect, SharedInstrument};


/// A plugin the host knows (offered in the plugin menus unless hidden or combined away).
#[derive(Clone)]
pub struct Available {
    pub lib: Arc<dyn Library>,
    pub desc: Descriptor,
}

/// Nested hosts (ML Patch) keep the same first-load containment as ordinary Mixer slots.
pub fn create_nested(a: &Available) -> Result<SharedPlugin, String> {
    #[cfg(feature = "fl-native")]
    if !cfg!(any(test, feature = "test-util")) && a.desc.format == os_host::Format::Native && !crate::project_plugins::is_builtin(&a.desc) {
        static CHECKS: OnceLock<std::sync::Mutex<os_native::check::Checks>> = OnceLock::new();
        let checks = CHECKS.get_or_init(|| std::sync::Mutex::new(os_native::check::Checks::load(os_paths::user_file(NATIVE_CHECKS))));
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        match checks.lock().map_err(|_| "Native plugin check unavailable")?.verdict(&program, &a.desc.path) {
            os_native::check::Verdict::Works => {},
            os_native::check::Verdict::Fails(why) => return Err(format!("{} can't load ({why})", a.desc.name)),
        }
    }
    a.lib.clone().create(&a.desc.id)
}

/// A new instance, and the parameters a built-in one shares with this program: the interface follows its editor
/// without locking or reading the state of a playing instance.
struct Made {
    plugin: SharedPlugin,
    #[cfg(feature = "stock-parametric-eq-2")]
    mixer_eq: Option<Arc<lemon_parametric_eq_2::params::EqParams>>,
    #[cfg(feature = "stock-trio")]
    trio_params: Option<Arc<lemon_3x_osc::params::Osc3Params>>,
}

impl Made {
    fn new(plugin: SharedPlugin) -> Made {
        Made {
            plugin,
            #[cfg(feature = "stock-parametric-eq-2")]
            mixer_eq: None,
            #[cfg(feature = "stock-trio")]
            trio_params: None,
        }
    }

    /// Effect `a`: the built-in EQ shares its parameters with the mixer strip's small EQ.
    fn effect(a: &Available) -> Result<Made, String> {
        let create = || a.lib.clone().create(&a.desc.id);
        #[cfg(feature = "stock-parametric-eq-2")]
        if a.desc.name == LEMON_EQ && crate::project_plugins::is_builtin(&a.desc) {
            let (plugin, params) = lemon_parametric_eq_2::with_mixer_params(create);
            return Ok(Made { mixer_eq: params, ..Made::new(plugin?) });
        }
        Ok(Made::new(create()?))
    }

    /// Instrument `a`: the built-in Trio shares its parameters with the channel's oscillator page.
    fn instrument(a: &Available) -> Result<Made, String> {
        let create = || a.lib.clone().create(&a.desc.id);
        #[cfg(feature = "stock-trio")]
        if a.desc.name == crate::osc3::LEMON_TRIO && crate::project_plugins::is_builtin(&a.desc) {
            let (plugin, params) = lemon_3x_osc::with_linked_params(create);
            return Ok(Made { trio_params: params, ..Made::new(plugin?) });
        }
        Ok(Made::new(create()?))
    }

    /// The instance as `Plugins::hosted` keeps it.
    fn host(self) -> Hosted {
        #[allow(unused_mut)]
        let mut hosted = Hosted::new(self.plugin);
        #[cfg(feature = "stock-parametric-eq-2")]
        {
            hosted.mixer_eq = self.mixer_eq;
        }
        #[cfg(feature = "stock-trio")]
        {
            hosted.trio_params = self.trio_params;
        }
        hosted
    }
}

/// Whether `desc` goes through the child-process check of FL Studio's native plugins: the stock instruments and
/// effects that run in this program as `Format::Native` do not.
fn requires_native_check(desc: &Descriptor) -> bool {
    desc.format == os_host::Format::Native
        && desc.id != crate::ml_patch::ID
        && !(desc.id == crate::midi_out_instrument::NAME && crate::project_plugins::is_builtin(desc))
        && !crate::arcade::is_builtin(desc)
}

pub struct Hosted {
    /// What the instance is, read once when it was made (`Plugins::descriptor` never waits for a playing one).
    descriptor: Option<Descriptor>,
    /// The project asks for this VST3 insert in a process of its own (ML Studio on Windows). It plays in this program
    /// here; the wish is kept for the save (`os_flp::wrapper::set_isolated`).
    pub isolated: bool,
    /// The parameters of a built-in EQ, shared with its instance (the mixer strip's small EQ).
    #[cfg(feature = "stock-parametric-eq-2")]
    pub mixer_eq: Option<Arc<lemon_parametric_eq_2::params::EqParams>>,
    /// The parameters of a built-in Trio, shared with its instance (the channel's oscillator page).
    #[cfg(feature = "stock-trio")]
    pub trio_params: Option<Arc<lemon_3x_osc::params::Osc3Params>>,
    /// Last ARA archive represented in the project model, used to reconcile undo/reload.
    pub ara_saved: Option<Vec<u8>>,
    pub ara_dirty: bool,
    pub ara_source: Option<String>,
    pub preset_program: Option<(u32, u32, String)>,
    pub native_import_edited: bool,
    pub plugin: SharedPlugin,
    /// The channel or slot plugin it plays (`os_model::Id`): the control plane keeps it with them when rows or slots
    /// move under it (`App::follow_ids`). `Id::NONE` until the next tick takes the id of what is under its key.
    pub owner: os_model::Id,
    /// Processing time and voices, read without locking the instance (spec: ui/plugin-performance.md §3,
    /// audio/voices.md §5).
    pub meter: Option<Arc<os_host::Meter>>,
    /// The plugin's name (the performance monitor).
    pub name: String,
    /// When it was made, for one out of a file ([`SETTLES`]).
    made: Option<Instant>,
    /// The app was told that the instance stopped after a crash.
    stop_told: bool,
    /// A native instance started from a project's state that it did not give back byte for byte: a save keeps the
    /// file's bytes instead of this instance's state (spec: plugins/fruity-abi.md "Saved state").
    pub keep_file_state: bool,
    /// A copy in another format standing in for the wrapped plugin a project names (`project_plugins::switched_format`),
    /// not edited by the user yet: a save leaves the channel's or slot's wrapper bytes as the file had them, so the named
    /// plugin and its settings stay in the project. Playback and automation moving its parameters are not edits; the
    /// user's own are (`Plugins::mark_edited`). Spec: flp/events/plugins.md §4, "copy in another format".
    pub stand_in: bool,
    /// Its attention count, read without locking it (`os_host::Attention`); `None`: looked at on every tick.
    pub attention: Option<Arc<os_host::Attention>>,
    /// The count and time `idle` last looked at it (`Hosted::due`).
    seen: Look,
    /// Its spare state (window or slot menu ▸ Copy to B; `presets::PCmd::StoreSpare`): a second copy of its
    /// state that Swap A / B swaps with the one in use. Lemon Studio's choice: kept in memory with the
    /// instance only, not in the project (spec: ui/plugin-window.md "Spare state").
    pub spare: Option<Vec<u8>>,
    /// "Display preset name in preset selector" unticked: its window's Presets box shows no preset name.
    pub hide_preset: bool,
}

/// When the UI last locked an instance for one of its per-tick jobs: the attention count it acted on, and when.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub count: u64,
    pub at: Instant,
}

impl Look {
    /// Never looked at yet: due at once.
    pub fn never() -> Look {
        Look { count: u64::MAX, at: Instant::now() }
    }
}

/// An instance whose count did not move is still looked at this often (anything a plugin did not report).
const LOOK_EVERY: Duration = Duration::from_millis(250);


/// How long a whole-state read waits for its moment (`lock_between_blocks`): two blocks of 256 frames and more.
pub const STATE_WAIT: Duration = Duration::from_millis(12);
/// How long the UI's per-tick work may wait for such moments, all instances together, per `TICK_WINDOW`: the wait is on
/// the UI thread, and a project has many instances. Past it, an instance not free at once skips the tick.
const TICK_BUDGET: Duration = Duration::from_millis(3);
const TICK_WINDOW: Duration = Duration::from_millis(16);

thread_local! {
    /// When the current `TICK_WINDOW` started and what it has waited.
    static TICK_WAITED: std::cell::Cell<Option<(Instant, Duration)>> = const { std::cell::Cell::new(None) };
}

/// Locks `m` for the UI's per-tick work on an instance (its idle, its parameters), `None` to skip
/// the tick. One whose holds are short (`Meter::holds_long`) is taken if free, with no wait; a long one waits for the
/// moment between two blocks (`lock_between_blocks`), out of `TICK_BUDGET`.
pub fn lock_for_tick<'a, T: ?Sized>(m: &'a std::sync::Mutex<T>, meter: Option<&os_host::Meter>) -> Option<std::sync::MutexGuard<'a, T>> {
    if !meter.is_some_and(os_host::Meter::holds_long) {
        return m.try_lock().ok();
    }
    let t0 = Instant::now();
    let (start, waited) = TICK_WAITED.get().filter(|(s, _)| t0.duration_since(*s) < TICK_WINDOW).unwrap_or((t0, Duration::ZERO));
    let got = lock_between_blocks(m, meter, TICK_BUDGET.saturating_sub(waited));
    TICK_WAITED.set(Some((start, waited + t0.elapsed())));
    got
}

/// Locks `m` for a UI call that may hold it a few ms: right after the audio thread processed it (`meter`), when it will
/// not need it again for most of a block (it gives up on an instance it waits for over 2 ms: a late plugin), else at
/// once when nothing is processing it. Waits up to `wait` for that moment; `None` when it did not come.
pub fn lock_between_blocks<'a, T: ?Sized>(m: &'a std::sync::Mutex<T>, meter: Option<&os_host::Meter>, wait: Duration) -> Option<std::sync::MutexGuard<'a, T>> {
    const JUST: Duration = Duration::from_millis(1);
    const IDLE: Duration = Duration::from_millis(50);
    let t0 = Instant::now();
    loop {
        let free = match meter.and_then(|m| m.since_processed()) {
            None => true,
            Some(d) => d <= JUST || d >= IDLE,
        };
        if free {
            // The audio thread holds it only while processing: a short wait if it just started another block.
            return m.lock().ok();
        }
        if t0.elapsed() >= wait {
            return None;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

impl Hosted {

    /// A newly hosted instance, without a window.
    pub fn new(plugin: SharedPlugin) -> Hosted {
        let (descriptor, meter, attention, name) = plugin.lock()
            .map(|p| (Some(p.desc().clone()), p.meter(), p.attention(), canonical_name(&p.desc().name).to_owned()))
            .unwrap_or_default();
        let made = descriptor.as_ref().filter(|d| !crate::project_plugins::is_builtin(d)).map(|_| Instant::now());
        Hosted {
            descriptor,
            isolated: false,
            #[cfg(feature = "stock-parametric-eq-2")]
            mixer_eq: None,
            #[cfg(feature = "stock-trio")]
            trio_params: None,
            ara_saved: None,
            ara_dirty: false,
            ara_source: None,
            preset_program: None,
            native_import_edited: false,
            plugin,
            owner: os_model::Id::NONE,
            meter,
            name,
            made,
            stop_told: false,
            keep_file_state: false,
            stand_in: false,
            attention,
            seen: Look::never(),
            spare: None,
            hide_preset: false,
        }
    }

    /// Locks the instance to read its whole state (a save, an autosave): between two of its blocks
    /// ([`lock_between_blocks`]), else once the audio thread lets go of it. Never fails for want of the moment.
    pub fn lock_for_state(&self) -> Option<std::sync::MutexGuard<'_, dyn os_host::Plugin + 'static>> {
        self.lock_between_blocks().or_else(|| self.plugin.lock().ok())
    }

    /// Locks the instance for a UI call that may hold it a few ms (reading its state), between two of its blocks
    /// ([`lock_between_blocks`]).
    pub fn lock_between_blocks(&self) -> Option<std::sync::MutexGuard<'_, dyn os_host::Plugin + 'static>> {
        lock_between_blocks(&self.plugin, self.meter.as_deref(), STATE_WAIT)
    }

    /// How often the instance has asked for attention (a parameter changed in its window, a state to save...); None
    /// for one that never says.
    pub fn attention_count(&self) -> Option<u64> {
        self.attention.as_ref().map(|a| a.count())
    }

    /// Whether a per-tick job last done at `last` should lock the instance now, and the look to remember if it does:
    /// its attention count moved, its editor is open, it has no count, or `LOOK_EVERY` passed. Otherwise the UI leaves
    /// it to the audio thread (spec: audio/implementing.md "Playing live").
    pub fn due(&self, last: Look, editor: bool) -> Option<Look> {
        let now = Instant::now();
        let Some(a) = &self.attention else {
            return Some(Look { count: 0, at: now });
        };
        let count = a.count();
        (count != last.count || editor || now.duration_since(last.at) >= LOOK_EVERY).then_some(Look { count, at: now })
    }

    /// The instance stopped after a crash.
    pub fn stopped(&self) -> bool {
        self.stop_told
    }

}

/// What happened to an instance that its editor window follows: recorded by the host, replayed in order by the
/// interface's `EditorHost` (step 7.3b: the windows are the interface's).
#[derive(Debug, Clone, PartialEq)]
pub enum EditorEvent {
    /// The user added the instance under `.0`: its window opens detached (`.1`) or docked.
    Detached(usize, bool),
    /// The instance under `.0` went: its window closes.
    Drop(usize),
    /// Show the preset name of the instance under `.0` in its open window.
    PresetShown(usize),
    /// Slot instances moved: (old key, new key), in the order they moved.
    FxMoves(Vec<(usize, usize)>),
    /// The rack rows' instances moved: each hosted row's new row, `None` for one that went.
    Remap(Vec<(usize, Option<usize>)>),
    /// Every instance went (the hosted keys there were).
    Clear(Vec<usize>),
}

/// Keys from here up are mixer slots, not rack rows: `FX_KEY + track * 16 + slot` (spec: ui/mixer.md §7).
pub const FX_KEY: usize = 1 << 24;

/// Keys from here up are the effects inside containers (`crate::container`), numbered in the order they were made
/// (`Plugins::next_member`): neither rack rows nor slots, hosted for their windows, parameters, presets and
/// housekeeping. Automation and links name them by their container's slot and their id instead (`params::target_of`).
pub const MEMBER_KEY: usize = 1 << 26;

/// Plugin editor windows open at once under "Limit the number of open plugin editors" (FL's hint: 25; spec:
/// ui/settings-choices.md "Miscellaneous: naming, detached plugins and startup").
pub const MAX_EDITORS: usize = 25;

/// The `hosted` key of mixer track `track`'s slot `slot`.
pub fn fx_key(track: u16, slot: u8) -> usize {
    FX_KEY + usize::from(track) * 64 + usize::from(slot)
}

/// The mixer (track, slot) of a `hosted` key, `None` for rack rows and container members.
pub fn fx_of(key: usize) -> Option<(u16, u8)> {
    (FX_KEY..MEMBER_KEY).contains(&key).then(|| (((key - FX_KEY) / 64) as u16, ((key - FX_KEY) % 64) as u8))
}

#[derive(Default)]
pub struct Plugins {
    pub settings: crate::settings_file::SettingsStore,
    pub edit_revision: u64,
    pub defer_editor_scale: bool,
    managed_effects: HashSet<String>,
    #[cfg(any(test, feature = "test-util"))]
    pub state_fail: std::collections::BTreeSet<usize>,
    pub available: Vec<Available>,
    /// Effect plugins found (offered for mixer slots).
    pub effects: Vec<Available>,
    /// By rack row, or by `fx_key` for mixer slots.
    pub hosted: BTreeMap<usize, Hosted>,

    /// What happened to the instances that their editor windows follow (`crate::editor_host`), oldest first.
    pub editor_events: Vec<EditorEvent>,
    /// The keys whose editor window is open, as the interface last said (`EditorHost::open_keys`): an instance with an
    /// open editor is looked at every tick.
    pub editors_open: std::collections::BTreeSet<usize>,
    /// Main window handle (owner of plugin windows).
    pub owner: isize,
    pub scale: f32,
    /// The preset file each instance last loaded or saved (spec: plugins/presets.md), by `hosted` key.
    pub presets: BTreeMap<usize, PathBuf>,
    /// Presets dropped where a new instance is being made: they load once it is hosted (`presets::pending_tick`).
    pub preset_waits: Vec<(usize, PathBuf, std::time::Instant)>,
    /// Plugins (uids) whose file the last scan no longer found: not listed, kept so indices stay valid.
    pub missing: HashSet<String>,
    /// The file and stamp each found plugin was listed from (uid -> path, size, time): an unchanged file keeps its
    /// library (and a library loaded for use stays loaded).
    stamps: HashMap<String, (String, u64, u64)>,
    /// The rate new instances start at; 0 until the first one asks the output device. An instance handed a block at any
    /// other rate stays silent until the UI moves it, and the device's rate depends on the machine: a test that
    /// processes at a literal rate pins it first (`set_rate`).
    rate: u32,
    /// Verdicts of the one-time child-process check a native plugin passes before its first load here (spec:
    /// plugins/fruity-abi.md "Crash containment"). `None`: no check (tests, where this program is the test harness).
    #[cfg(feature = "fl-native")]
    native_checks: Option<os_native::check::Checks>,
    /// Instances that went with their channel or slot, by its id: (an effect, the plugin's uid, its saved state).
    /// Only those whose channel or slot went (`keep`); an undo that brings it back hosts it again from here
    /// (`App::follow_ids`); the oldest go past `STASH_MAX`.
    pub stash: Vec<(os_model::Id, bool, String, Vec<u8>)>,
    /// A plugin menu's Scaling ▸ (Lemon Studio's design, session only), by `hosted` key: the scale its window and
    /// editor are drawn at instead of the program's (`scale_for`).
    pub editor_scales: BTreeMap<usize, f32>,
    /// The containers playing mixer slots, by `fx_key` (`crate::container`).
    pub containers: BTreeMap<usize, crate::container::Live>,
    /// The next container member's key, counted from `MEMBER_KEY`.
    pub next_member: usize,
    /// The Lemon MIDI Out instruments, by rack row (`App::sync_midi_outs`; spec: plugins/midi-out.md §6).
    pub midi_outs: BTreeMap<usize, std::sync::Arc<std::sync::Mutex<crate::lemon_midi_out::MidiOutInstrument>>>,
    /// Sampler channel rows whose Lemon Sampler instance could not be created (not retried).
    pub sampler_failed: Vec<usize>,
    /// Mixer slots (`plugins::fx_key`) whose Lemon Parametric EQ could not start (not retried).
    pub fx_failed: Vec<usize>,
    /// Wrapped plugin channels (rows) and slots (`fx_key`) whose plugin was not found or did not start (not retried).
    pub wrap_failed: Vec<usize>,
    /// Plugin channels (rows) and slots (`fx_key`) naming a native plugin that is not installed or did not start
    /// (not retried; spec: plugins/fruity-abi.md "Opened projects").
    pub native_failed: Vec<usize>,
    /// While a project loads: when the plugin hosts stop for this tick (`host_plugins`), and whether one stopped with
    /// instances left to start.
    pub host_deadline: Option<std::time::Instant>,
    pub host_more: bool,
    /// Plugins the project names that are not installed or did not start (`project_plugins::sync_wrapped`,
    /// `host_native`), each once: the missing files box lists them.
    pub not_found: Vec<String>,
}

impl Plugins {
    /// One instance's tick on the UI thread (`EditorHost::idle`, and without windows `idle_headless`): its plugin's
    /// idle, a crash told once, and what its editor shows. `menu_at` places a menu the plugin asks for (`None`: no
    /// window to show it over, closed at once); `prepare` reads the plugin while it is locked (the size its editor asks
    /// for). Work on native windows may block in the system: what the plugin has of it (`take_ui_job`) runs here after
    /// the instance is unlocked, and `prepare` leaves its own to the caller. Returns what to tell the user of a crash,
    /// the menu to show and what `prepare` read (`None`: the instance was left alone this time).
    pub fn tick_row<T>(h: &mut Hosted, row: usize, open: bool, menu_at: impl FnOnce(&os_host::Menu) -> Option<(i32, i32)>, prepare: impl FnOnce(&mut dyn os_host::Plugin) -> T) -> (Option<String>, Option<(os_host::Menu, (i32, i32))>, Option<T>) {
        let look = h.due(h.seen, open);
        let mut stopped = None;
        let mut menu = None;
        let mut read = None;
        if let Some(mut p) = look.and_then(|_| lock_for_tick(&h.plugin, h.meter.as_deref())) {
            // The dropout log is Linux only; elsewhere the hold is only timed.
            #[cfg(target_os = "linux")]
            let t0 = crate::dropout_log::Hold::start();
            #[cfg(not(target_os = "linux"))]
            let t0 = std::time::Instant::now();
            h.seen = look.unwrap_or(h.seen);
            // A crash stopped it (spec: plugins/plugin-formats.md, "Crash containment"): said once, window closed.
            if let (Some(code), false) = (p.stopped(), h.stop_told) {
                h.stop_told = true;
                stopped = Some(stopped_message(&p.desc().name, code, row >= FX_KEY));
            }
            let ui_job = p.take_ui_job();
            p.idle_audio_state();
            // A menu the plugin asked to pop up over its editor: at its point on the screen, or closed at once
            // without a window to show it over (spec: plugins/vst3-hosting.md §9).
            if let Some(m) = p.take_menu() {
                match menu_at(&m) {
                    Some(at) => menu = Some((m, at)),
                    None => p.menu_done(m.id, None),
                }
            }
            read = Some(prepare(&mut *p));
            drop(p);
            if let Some(m) = &h.meter {
                m.note_hold(t0.elapsed());
            }
            #[cfg(target_os = "linux")]
            crate::dropout_log::held(&h.name, "the UI's tick", t0);
            if let Some(job) = ui_job {
                job();
            }
        }
        (stopped, menu, read)
    }

    /// The UI tick's plugin housekeeping without windows (`--render`, `--serve`).
    pub fn idle_headless(&mut self) {
        sweep_retired();
        os_host::guard::watch_windows(false);
        #[cfg(target_os = "linux")]
        os_host::runloop::dispatch();
        for (&row, h) in &mut self.hosted {
            let _ = Self::tick_row(h, row, false, |_| None, |_| ());
        }
        self.editor_events.clear();
    }

    /// Adds plugin names to `not_found` (each once; "Serum (error text)" counts as its own entry).
    pub fn add_not_found(&mut self, names: &[String]) {
        for n in names {
            if !self.not_found.contains(n) {
                self.not_found.push(n.clone());
            }
        }
    }

    /// While a project loads, the hosting of this tick is over (`host_deadline`): it goes on at the next.
    pub fn past_deadline(&mut self) -> bool {
        let past = self.host_deadline.is_some_and(|d| std::time::Instant::now() >= d);
        self.host_more |= past;
        past
    }
}

/// How many gone instances `Plugins::stash` keeps.
const STASH_MAX: usize = 64;

/// A stock plugin's CLAP entry table when its feature is on (`None`: not in this build).
macro_rules! stock {
    ($feature:literal, $krate:ident) => {{
        #[cfg(feature = $feature)]
        let e = Some(&$krate::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void);
        #[cfg(not(feature = $feature))]
        let e = None;
        e
    }};
}

/// Lemon Sampler compiled into Lemon Studio and hosted through its own CLAP entry, so sampler channels never depend on
/// finding a `.clap` file (spec: plugins/lemon-sampler.md §7); Lemon Trio, Citrus, Smith, Lemon Slicer and Lemon Drum
/// Sampler likewise (spec: plugins/lemon-3x-osc.md §6, plugins/citrus.md, plugins/smith.md, plugins/lemon-slicer.md §6,
/// plugins/lemon-drum-sampler.md §4).
pub fn builtin() -> Vec<Available> {
    static LIB: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static OSC3: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static CITRUS: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static SMITH: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static SLICER: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static DRUMS: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static SOUNDFONT: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static ML_DRUMS: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static AMBIENT: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static WAVE: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static CHOP: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    static SAMPLER12: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    let mut v = linked(&LIB, &lemon_sampler::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, LEMON_SAMPLER);
    v.extend(stock!("stock-trio", lemon_3x_osc).map(|e| linked(&OSC3, e, crate::osc3::LEMON_TRIO)).unwrap_or_default());
    v.extend(stock!("stock-citrus", citrus).map(|e| linked(&CITRUS, e, crate::citrus::CITRUS)).unwrap_or_default());
    v.extend(stock!("stock-smith", smith).map(|e| linked(&SMITH, e, crate::smith::SMITH)).unwrap_or_default());
    v.extend(stock!("stock-slicer", lemon_slicer).map(|e| linked(&SLICER, e, crate::slicer::LEMON_SLICER)).unwrap_or_default());
    v.extend(stock!("stock-drum-sampler", lemon_drum_sampler).map(|e| linked(&DRUMS, e, crate::drums::LEMON_DRUMS)).unwrap_or_default());
    v.extend(stock!("stock-soundfont", lemon_soundfont).map(|e| linked(&SOUNDFONT, e, crate::soundfont::LEMON_SOUNDFONT)).unwrap_or_default());
    v.extend(linked(&ML_DRUMS, &ml_drums::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, ml_drums::NAME));
    v.extend(linked(&AMBIENT, &ml_ambient::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, ml_ambient::NAME));
    v.extend(pure_player());
    v.extend(linked(&WAVE, &lemon_wave::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Wave"));
    v.extend(linked(&CHOP, &lemon_chop::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Chop"));
    v.extend(linked(&SAMPLER12, &lemon_chop::sampler12::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, lemon_chop::sampler12::NAME));
    static OWN: [OnceLock<Option<Arc<os_clap::Library>>>; LINKED_INSTRUMENTS.len()] = [const { OnceLock::new() }; LINKED_INSTRUMENTS.len()];
    let mut own: Vec<(*const std::ffi::c_void, &'static str)> = vec![
        (&ml_analog::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Analog"),
        (&ml_keys::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Keys"),
        (&ml_organ::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Organ"),
        (&ml_pluck::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Pluck"),
        (&ml_mallet::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Mallet"),
        (&ml_drum_synth::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Drum Synth"),
    ];
    let aq_inst = aq_suite::registry::instrument_entries();
    let aq_base = own.len();
    assert_eq!(aq_base + aq_inst.len(), LINKED_INSTRUMENTS.len(), "AQ instrument registry and LINKED_INSTRUMENTS are out of sync");
    for (k, (name, entry)) in aq_inst.iter().enumerate() {
        assert_eq!(*name, LINKED_INSTRUMENTS[aq_base + k], "AQ instrument order differs between aq-suite and os-session");
        own.push((*entry, *name));
    }
    for (lib, (entry, name)) in OWN.iter().zip(own) { v.extend(linked(lib, entry, name)); }
    match ml_plasma::library() {
        Ok(lib) => v.extend(lib.plugins.iter().cloned().map(|desc| Available { lib: lib.clone(), desc })),
        Err(error) => eprintln!("ML Plasma stock instrument: {error}"),
    }
    v.extend(crate::midi_out_instrument::builtin());
    v.extend(crate::arcade::builtin());
    v
}

fn pure_player() -> Vec<Available> {
    static PURE: OnceLock<Option<Arc<os_clap::Library>>> = OnceLock::new();
    linked(&PURE, &ml_pure_player::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Pure Player")
}

#[cfg(feature = "vst3")]
mod time12;
pub mod included;

/// These effects can still restore saved projects with their original processor and state, but no menu offers them.
pub fn legacy_only_effect(d: &Descriptor) -> bool {
    #[cfg(feature = "vst3")]
    if d.id.eq_ignore_ascii_case(time12::LEGACY_ID) {
        return true;
    }
    canonical_uid(&d.id) == "com.aquila.studio.tuner"
        || d.id.eq_ignore_ascii_case("4D4C53747564696F54756E6572303031")
        || d.id.eq_ignore_ascii_case("74534C4D64756F6954756E6572303031")
}

/// Lemon Parametric EQ, Pulp Filter and Press, compiled in the same way (`FILE_MAPPED`): offered for every mixer slot,
/// and they play the slots a project saved with the original EQ, Love Philter and Maximus (spec:
/// plugins/lemon-parametric-eq-2.md §8, plugins/lemon-pulp-filter.md §6, plugins/lemon-press.md §6). Then Lemon Studio's other effects (`LINKED_EFFECTS`), compiled in too, so
/// they need no plugin file either.
pub fn builtin_effects() -> Vec<Available> {
    const N: usize = FILE_MAPPED.len() + LINKED_EFFECTS.len();
    static LIBS: [OnceLock<Option<Arc<os_clap::Library>>>; N] = [const { OnceLock::new() }; N];
    let mut entries: Vec<Option<*const std::ffi::c_void>> = vec![
        stock!("stock-parametric-eq-2", lemon_parametric_eq_2),
        stock!("stock-pulp-filter", pulp_filter),
        stock!("stock-press", press),
        stock!("stock-limiter", lemon_limiter),
        stock!("stock-reverb", lemon_reverb),
        stock!("stock-delay", lemon_delay),
        stock!("stock-soft-clipper", lemon_soft_clipper),
        stock!("stock-fast-distortion", lemon_fast_distortion),
        stock!("stock-balance", lemon_balance),
        stock!("stock-stereo-enhancer", lemon_stereo_enhancer),
        stock!("stock-transient-processor", lemon_transient_processor),
        stock!("stock-chorus", lemon_chorus),
        stock!("stock-stereo-shaper", lemon_stereo_shaper),
        stock!("stock-filter", lemon_filter),
        Some(&tesla::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&lemon_tape::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&lemon_hall::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        stock!("stock-flanger", lemon_flanger),
        stock!("stock-phaser", lemon_phaser),
        stock!("stock-peak-controller", lemon_peak_controller),
        stock!("stock-formula-controller", lemon_formula_controller),
        stock!("stock-vocoder", lemon_vocoder),
        stock!("stock-drop", lemon_drop),
        Some(&ml_phase::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_de_esser::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_meter::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_pitch_shift::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_convolver::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_vocoder::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_reference::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_split::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_waveshaper::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_tuner::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_frequency_shift::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_multiband_delay::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_time_shaper::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_vocal_tune::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_amp::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_riser::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_video_player::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_utility_core::compressorlab::ml11766::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_utility_core::compressorlab::ml_la2aa::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_utility_core::gain::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_channel_mix::vocals::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_channel_mix::guitars::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_channel_mix::drum_mix::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_spacer::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&lemon_chop::sampler12::fx::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_utility_core::ott::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_spectral_duck::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_orbit::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_gate::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_bus_comp::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_saturator::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_low_end::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_width::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_rotor::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_denoise::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_pedals::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_vocal_rider::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_air::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_breath::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
        Some(&ml_doubler::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void),
    ];
    let aq = aq_suite::registry::effect_entries();
    let offset = LINKED_EFFECTS.len() - aq.len();
    assert_eq!(offset, 60, "AQ effect registry and LINKED_EFFECTS are out of sync");
    for (k, (name, entry)) in aq.iter().enumerate() {
        assert_eq!(*name, LINKED_EFFECTS[offset + k], "AQ effect order differs between aq-suite and os-session");
        entries.push(Some(*entry));
    }
    let names = FILE_MAPPED.into_iter().chain(LINKED_EFFECTS);
    let effects = LIBS.iter().zip(entries).zip(names)
        .flat_map(|((lib, entry), name)| entry.map(|entry| linked(lib, entry, name)).unwrap_or_default());
    #[cfg(feature = "vst3")]
    let effects = effects.chain(std::iter::once(time12::available()));
    effects.chain(std::iter::once(crate::ml_patch::available())).collect()
}

/// The plugins of a CLAP entry table linked into this program.
fn linked(cell: &OnceLock<Option<Arc<os_clap::Library>>>, entry: *const std::ffi::c_void, name: &str) -> Vec<Available> {
    let lib = cell.get_or_init(|| {
        let path = std::env::current_exe().unwrap_or_default();
        // SAFETY: `entry` is a linked plugin's static CLAP entry table.
        match unsafe { os_clap::Library::from_entry(entry, &path) } {
            Ok(l) => Some(l),
            Err(e) => {
                eprintln!("built-in {name}: {e}");
                None
            }
        }
    });
    lib.iter().flat_map(|l| l.plugins.iter().map(|d| Available { lib: l.clone(), desc: d.clone() })).collect()
}

/// Loads plugin file `path` of `format` under the crash guard (spec: plugins/plugin-formats.md, "Crash containment").
pub fn load_file(path: &Path, format: os_host::Format) -> Result<Arc<dyn Library>, String> {
    let load = || -> Result<Arc<dyn Library>, String> {
        match format {
            os_host::Format::Clap => os_clap::Library::load(path).map(|l| l as Arc<dyn Library>),
            os_host::Format::AudioUnit => {
                #[cfg(target_os = "macos")]
                { os_host::audio_unit::Registry::load(path).map(|l| l as Arc<dyn Library>) }
                #[cfg(not(target_os = "macos"))]
                { Err("Audio Unit plug-ins require macOS".into()) }
            },
            #[cfg(feature = "vst3")]
            os_host::Format::Vst3 => os_vst3::Module::load(path).map(|l| l as Arc<dyn Library>),
            #[cfg(not(feature = "vst3"))]
            os_host::Format::Vst3 => Err(format!("{}: VST 3 is not in this build", path.display())),
            #[cfg(feature = "vst2")]
            os_host::Format::Vst2 => os_vst2::Module::load(path).map(|l| l as Arc<dyn Library>),
            #[cfg(not(feature = "vst2"))]
            os_host::Format::Vst2 => Err(format!("{}: VST 2 is not in this build", path.display())),
            #[cfg(feature = "fl-native")]
            os_host::Format::Native => os_native::NativeLibrary::load(path).map(|l| l as Arc<dyn Library>),
            #[cfg(not(feature = "fl-native"))]
            os_host::Format::Native => Err(format!("{}: native plugins are not in this build", path.display())),
        }
    };
    os_host::guard::catch(load).unwrap_or_else(|c| Err(format!("{}: crashed while loading ({})", path.display(), os_host::guard::describe(c))))
}

/// The installed native plugin files (generators and effects), when the experimental native host is opted into
/// (`native::enabled()`, Settings > Plugins or `OPENSTUDIO_NATIVE=1`): they are loaded through an unverified
/// interop path (spec plugins/fruity-abi.md), so they stay off by default. Each is tried in a child process before
/// its first load here (`Plugins::native_check`).
pub fn native_files() -> Vec<PathBuf> {
    #[cfg(feature = "fl-native")]
    if crate::native::enabled() {
        return os_native::dll_files();
    }
    Vec::new()
}

/// A plugin file known from the scan cache: lists the cached plugins without loading the file, and loads it the first
/// time an instance is created (spec: ui/plugin-manager.md §4, "Loading for use").
struct LazyLibrary {
    path: PathBuf,
    format: os_host::Format,
    plugins: Vec<Descriptor>,
    real: OnceLock<Arc<dyn Library>>,
    load: std::sync::Mutex<()>,
    settings: crate::settings_file::SettingsStore,
    /// It came with the program, and is unpacked before it is loaded.
    pack: Option<&'static included::Pack>,
}

impl Library for LazyLibrary {
    fn path(&self) -> &Path {
        &self.path
    }

    fn plugins(&self) -> &[Descriptor] {
        &self.plugins
    }

    fn create(self: Arc<Self>, id: &str) -> Result<SharedPlugin, String> {
        if self.settings.flag("external_plugins_disabled", false) {
            return Err("External plug-ins are disabled for recovery. Enable them in Settings > Plugins and reopen the project to restore them.".into());
        }
        let real = match self.real.get() {
            Some(lib) => lib.clone(),
            None => {
                // Two instances made at the same moment open the file once.
                let _load = self.load.lock().unwrap_or_else(|e| e.into_inner());
                match self.real.get() {
                    Some(lib) => lib.clone(),
                    None => {
                        if let Some(pack) = self.pack { pack.unpack()?; }
                        let lib = load_file(&self.path, self.format)?;
                        self.real.get_or_init(|| lib).clone()
                    }
                }
            }
        };
        if !real.plugins().iter().any(|d| d.id == id) {
            return Err(format!("{} no longer offers this plugin: scan for plugins again", self.path.display()));
        }
        real.create(id)
    }
}

/// A descriptor from an installed product manifest. The native module is opened on first use.
pub fn lazy_available(settings: &crate::settings_file::SettingsStore, desc: Descriptor) -> Available {
    let lib = Arc::new(LazyLibrary {
        path: desc.path.clone(),
        format: desc.format,
        plugins: vec![desc.clone()],
        real: OnceLock::new(),
        load: Default::default(),
        settings: settings.clone(),
        pack: None,
    });
    Available { lib, desc }
}

/// A format's name as the UI shows it.
pub fn format_name(f: os_host::Format) -> &'static str {
    match f {
        os_host::Format::Clap => "CLAP",
        os_host::Format::Vst3 => "VST3",
        os_host::Format::Vst2 => "VST2",
        os_host::Format::AudioUnit => "AU",
        os_host::Format::Native => "native",
    }
}

impl Plugins {
    /// Internal Arranger rows only require the linked player. Discovering every
    /// VST effect here can load unrelated libraries on every transport start.
    pub fn arranger_player(rate: u32) -> Plugins {
        Plugins { available: pure_player(), rate, scale: 1.0, ..Plugins::default() }
    }

    /// The built-in plugins only (what the app knows before the scan cache is read).
    pub fn builtins() -> Plugins {
        Plugins::builtins_for(Default::default())
    }

    /// `builtins` for a session with these `settings`.
    pub fn builtins_for(settings: crate::settings_file::SettingsStore) -> Plugins {
        let mut available = builtin();
        available.extend(crate::arcade::bundled(&settings));
        Plugins {
            settings,
            available,
            effects: builtin_effects(),
            scale: 1.0,
            #[cfg(feature = "fl-native")]
            native_checks: (!cfg!(any(test, feature = "test-util"))).then(|| os_native::check::Checks::load(os_paths::user_file(NATIVE_CHECKS))),
            ..Plugins::default()
        }
    }

    /// Adds an effect the program brings beside itself (Master Assistant, Visualizer): a scan never replaces it.
    pub fn add_managed_effect(&mut self, effect: Available) {
        self.managed_effects.insert(effect.desc.uid());
        if let Some(old) = self.effects.iter_mut().find(|entry| entry.desc.uid() == effect.desc.uid()) {
            *old = effect;
        } else {
            self.effects.push(effect);
        }
    }

    /// Takes a scan's results (spec: ui/plugin-manager.md §4, "Results"): plugins new to this run are appended, so the
    /// indices the lists, channels and slots use stay valid for the whole run; a plugin whose file changed gets a new
    /// lazily loaded library; plugins no longer found are marked missing (not listed). The first file wins for a
    /// plugin id. Built-in plugins are never replaced.
    pub fn merge(&mut self, cache: &crate::plugin_db::Cache) {
        let builtin: HashSet<String> = self.available.iter().chain(&self.effects).filter(|a| crate::project_plugins::is_builtin(&a.desc) || crate::arcade::is_managed(&a.desc)).map(|a| a.desc.uid()).collect();
        let mut seen = builtin;
        seen.extend(self.managed_effects.iter().cloned());
        let scanned = cache.files.iter().filter(|f| f.status == crate::plugin_db::Status::Ok).filter_map(|f| {
            let format = os_host::Format::parse(&f.format).filter(|format| *format != os_host::Format::AudioUnit || cfg!(target_os = "macos"))?;
            let path = PathBuf::from(&f.path);
            let descs: Vec<Descriptor> = f.plugins.iter().map(|r| r.descriptor(format, &path)).collect();
            Some((path, format, descs, (f.path.clone(), f.size, f.modified), None))
        });
        // What came with the program goes after what the user has installed.
        let packs = if self.settings.flag(included::SETTING, true) { included::packs() } else { &[] };
        let included = packs.iter().flat_map(|pack| pack.files().into_iter().map(move |(path, format, descs)| {
            let stamp = (path.to_string_lossy().into_owned(), 0, 0);
            (path, format, descs, stamp, Some(pack))
        }));
        for (path, format, descs, stamp, pack) in scanned.chain(included) {
            let lib: Arc<dyn Library> = Arc::new(LazyLibrary { path, format, plugins: descs.clone(), real: OnceLock::new(), load: Default::default(), settings: self.settings.clone(), pack });
            for d in descs {
                let uid = d.uid();
                let list = match d.kind {
                    os_host::Kind::Instrument => &mut self.available,
                    os_host::Kind::Effect => &mut self.effects,
                    os_host::Kind::Other => continue,
                };
                if !seen.insert(uid.clone()) {
                    continue;
                }
                match list.iter().position(|a| a.desc.uid() == uid) {
                    Some(i) if self.stamps.get(&uid) == Some(&stamp) && list[i].desc == d => {}
                    Some(i) => list[i] = Available { lib: lib.clone(), desc: d },
                    None => list.push(Available { lib: lib.clone(), desc: d }),
                }
                self.stamps.insert(uid, stamp.clone());
            }
        }
        self.missing = self.available.iter().chain(&self.effects).map(|a| a.desc.uid()).filter(|u| !seen.contains(u)).collect();
        if std::env::var_os("OS_DEBUG").is_some() {
            eprintln!("[plugins] {} instruments, {} effects, {} missing", self.available.len(), self.effects.len(), self.missing.len());
        }
    }

    /// Native plugins load into this process only once a child process tried them (`os_native::check`): one that
    /// crashes, hangs or stops with an error there is refused with the reason.
    fn native_check(&mut self, desc: &Descriptor) -> Result<(), String> {
        if !requires_native_check(desc) {
            return Ok(());
        }
        #[cfg(not(feature = "fl-native"))]
        return Err(format!("{}: native plugins are not in this build", desc.name));
        #[cfg(feature = "fl-native")]
        {
            let (Some(checks), Ok(program)) = (&mut self.native_checks, std::env::current_exe()) else { return Ok(()) };
            match checks.verdict(&program, &desc.path) {
                os_native::check::Verdict::Works => Ok(()),
                os_native::check::Verdict::Fails(why) => Err(format!("{} can't load ({why})", desc.name)),
            }
        }
    }

    /// Whether effect `index` can be created without waiting: anything but a native effect whose check has not run
    /// yet, and one that came with the program and is still packed. Either is set about in the background; ask again on
    /// a later tick.
    pub fn effect_ready(&mut self, index: usize) -> bool {
        if let Some(pack) = self.effects.get(index).and_then(|a| included::holding(&a.desc)) { return pack.ready(); }
        let path = self.effects.get(index).filter(|a| requires_native_check(&a.desc)).map(|a| a.desc.path.clone());
        path.is_none_or(|p| self.native_ready(&p))
    }

    /// `effect_ready` for instrument `index` (of `available`).
    pub fn instrument_ready(&mut self, index: usize) -> bool {
        if let Some(pack) = self.available.get(index).and_then(|a| included::holding(&a.desc)) { return pack.ready(); }
        let path = self.available.get(index).filter(|a| requires_native_check(&a.desc)).map(|a| a.desc.path.clone());
        path.is_none_or(|p| self.native_ready(&p))
    }

    fn native_ready(&mut self, dll: &std::path::Path) -> bool {
        #[cfg(not(feature = "fl-native"))]
        return {
            let _ = dll;
            true
        };
        #[cfg(feature = "fl-native")]
        {
            let (Some(checks), Ok(program)) = (&mut self.native_checks, std::env::current_exe()) else { return true };
            checks.ready(&program, dll)
        }
    }

    /// The built-in plugins plus every plugin file in the standard folders, scanned in this process at once (tests).
    #[cfg(any(test, feature = "test-util"))]
    pub fn scan() -> Plugins {
        use crate::plugin_db as db;
        let prefs = db::Prefs::default();
        let found = db::discover(&db::search_dirs(&prefs), native_files());
        let scan = |p: &Path, f: os_host::Format| crate::plugin_scan::scan_here(p, f);
        let cache = db::sweep(&found, &db::Cache::default(), db::Mode::All, false, 1, &scan, &|_, _, _| {});
        let mut pl = Plugins::builtins();
        pl.merge(&cache);
        pl
    }

    /// A new instance of instrument `a` (ML Arcade takes the synths of its bank that are installed).
    fn create_generator(&self, a: &Available) -> Result<Made, String> {
        if crate::arcade::is_builtin(&a.desc) {
            return Ok(Made::new(crate::arcade::instance(self, a.desc.clone()).share()));
        }
        Made::instrument(a)
    }

    /// Creates an instance of available plugin `index` for rack row `row` and activates it at the device rate.
    pub fn create(&mut self, row: usize, index: usize) -> Result<String, String> {
        self.create_with(row, index, None)
    }

    /// `create` with a starting state (the plugin's own saved state format).
    pub fn create_with(&mut self, row: usize, index: usize, state: Option<&[u8]>) -> Result<String, String> {
        #[cfg(feature = "vst3")]
        if let Some(st)=state.filter(|st|os_vst3::ara::State::is(st)) {
            let saved=os_vst3::ara::State::decode(st)?;
            return self.create_ara(row,&saved.plugin_path,&saved.class_id,&saved.source_path,Some(st),None);
        }
        let (made, desc, name) = self.make_instrument(index, state)?;
        let hosted = made.host();
        warm_up(&hosted.plugin, &desc, self.rate, false);
        self.hosted.insert(row, hosted);
        Ok(name)
    }

    /// An instance of instrument `index` (of `available`) started from `state`, activated at the device rate, not
    /// hosted under any key (`create_with` hosts it; a channel's container's member, `crate::container`).
    pub fn instantiate(&mut self, index: usize, state: Option<&[u8]>) -> Result<(SharedPlugin, String), String> {
        let (made, desc, name) = self.make_instrument(index, state)?;
        warm_up(&made.plugin, &desc, self.rate, false);
        Ok((made.plugin, name))
    }

    fn make_instrument(&mut self, index: usize, state: Option<&[u8]>) -> Result<(Made, Descriptor, String), String> {
        let a = self.available.get(index).ok_or("no such plugin")?.clone();
        self.native_check(&a.desc)?;
        let made = self.create_generator(&a)?;
        let mut p = made.plugin.lock().map_err(|_| "plugin busy")?;
        self.start(&mut *p, &a.desc.name, state)?;
        // Trimmed audio clips start their note further into the sample (spec: plugins/lemon-sampler.md §7).
        p.use_start_param(SAMPLE_START);
        // A note's own pan and mod X / Y reach the built-in Lemon instruments only (spec: audio/voice-levels.md); audio
        // clips' fades and gain reach Lemon Sampler's voices one by one, so overlapping clips of one sample crossfade
        // (spec: audio/audio-clips.md "Fades and clip gain"); the instruments work the channel's volume and pan into
        // their voices' final levels (spec: audio/voice-levels.md "Final levels").
        // A third-party plugin gets the channel's levels as FL's plugin wrapper gives them (spec: audio/voice-levels.md
        // "A plugin's output").
        if !crate::project_plugins::is_builtin(&a.desc) {
            p.use_wrapper_levels();
        }
        if crate::project_plugins::is_builtin(&a.desc) {
            p.use_note_levels();
            if a.desc.name == LEMON_SAMPLER {
                p.use_voice_gains();
                // Each audio clip's voice ends at its trimmed end, in the sampler (spec: audio/audio-clips.md "What a
                // clip plays").
                p.use_end_param(CLIP_END);
                // A reversed clip's voice plays backwards, in the sampler (spec: ui/audio-clip-pitch-reverse.md).
                p.use_reverse_param(lemon_sampler::params::CLIP_REVERSE);
            }
            if [LEMON_SAMPLER, crate::osc3::LEMON_TRIO, crate::citrus::CITRUS].contains(&a.desc.name.as_str()) {
                p.use_channel_levels();
            }
            if a.desc.name == crate::citrus::CITRUS {
                p.use_param_aliases(crate::citrus::SYTRUS_PARAMS);
            }
        }
        drop(p);
        let name = a.desc.name.clone();
        Ok((made, a.desc, name))
    }

    #[cfg(feature = "vst3")]
    pub fn create_ara(&mut self,row:usize,path:&Path,id:&str,source:&str,state:Option<&[u8]>,owner:Option<(u16,u32)>)->Result<String,String> {
        if self.settings.flag("external_plugins_disabled", false) { return Err("External ARA plug-ins are disabled for recovery. Enable them in Settings > Plugins and reopen the project.".into()); }
        let saved=state.map(os_vst3::ara::State::decode).transpose()?;
        let module=os_host::guard::catch(||os_vst3::Module::load(path)).map_err(|c|format!("ARA plugin crashed while loading: {}",os_host::guard::describe(c)))??;
        let plugin=module.create_ara(id,Path::new(&resolve_sample(&self.settings, source)),saved.as_ref(),owner)?;
        let mut p=plugin.lock().map_err(|_|"ARA editor busy")?;
        if self.rate==0 {self.rate=crate::transport::Transport::device_rate().unwrap_or(48000);}
        if !p.activate(self.rate){return Err("ARA audio renderer could not start".into());}
        if !p.has_editor(){return Err("This ARA plugin has no compatible editor window".into());}
        let name=canonical_name(&p.desc().name).to_owned();
        let blob=match state {Some(st)=>st.to_vec(),None=>p.save_state().ok_or("ARA editor could not create its initial archive")?};
        drop(p);
        self.drop_key(row);
        let mut host=Hosted::new(plugin);host.ara_saved=Some(blob);host.ara_source=Some(resolve_sample(&self.settings, source));
        self.hosted.insert(row,host);Ok(name)
    }

    /// The pitch-bend range (semitones) instrument `row` takes glides over when it has no tuning of a note (spec:
    /// audio/channel-voices.md).
    pub fn set_bend_range(&self, row: usize, semitones: u32) {
        if let Some(Ok(mut p)) = self.hosted.get(&row).map(|h| h.plugin.lock()) {
            p.set_bend_range(semitones);
        }
    }

    /// Creates effect `index` (of `effects`) in mixer track `track`'s slot `slot`, replacing what was there.
    pub fn create_effect(&mut self, track: u16, slot: u8, index: usize, state: Option<&[u8]>) -> Result<String, String> {
        self.create_effect_inner(track,slot,index,state,false)
    }

    pub fn create_rack_effect(&mut self, track:u16, slot:u8,index:usize,state:Option<&[u8]>) -> Result<String,String> {
        self.create_effect_inner(track,slot,index,state,true)
    }

    fn create_effect_inner(&mut self, track:u16,slot:u8,index:usize,state:Option<&[u8]>,strict:bool)->Result<String,String> {
        let key = fx_key(track, slot);
        if self.effects.get(index).is_none() {
            return Err("no such effect".into());
        }
        self.drop_key(key);
        let hosted = self.prepare_effect(index, state, strict)?;
        let name = hosted.name.clone();
        self.hosted.insert(key, hosted);
        Ok(name)
    }

    pub fn prepare_effect(&mut self, index: usize, state: Option<&[u8]>, strict: bool) -> Result<Hosted, String> {
        self.prepare_effect_mode(index, state, strict, false)
    }

    /// `prepare_effect` for an insert the project asks to run in a process of its own (`Hosted::isolated`).
    pub fn prepare_effect_mode(&mut self, index: usize, state: Option<&[u8]>, _strict: bool, isolated: bool) -> Result<Hosted, String> {
        crate::ml_patch::set_catalog(&self.effects);
        let (made, desc, _) = self.make_effect(index, state)?;
        let mut hosted = made.host();
        warm_up(&hosted.plugin, &desc, self.rate, true);
        hosted.isolated = isolated;
        Ok(hosted)
    }

    /// A replacement for the instance under `key` with preset `data` loaded: a new instance of the same library,
    /// made without holding the playing one. An instance whose library is no longer listed cannot be made anew
    /// (`NO_LIBRARY`), and an ARA document's state goes through its project editor.
    pub fn prepare_preset(&mut self, key: usize, data: &[u8]) -> Result<Hosted, String> {
        let Some(old) = self.hosted.get(&key) else { return Err("Plugin no longer exists".into()) };
        #[cfg(feature = "vst3")]
        let ara = os_vst3::ara::State::is(data);
        #[cfg(not(feature = "vst3"))]
        let ara = false;
        if old.ara_source.is_some() || ara {
            return Err("ARA document state must be restored through its project editor".into());
        }
        let Some(desc) = self.descriptor(key) else { return Err("Plugin unavailable".into()) };
        let listed = self.available.iter().chain(&self.effects).any(|a| a.desc.uid() == desc.uid());
        let same = |a: &Available| a.desc.uid() == desc.uid() && a.desc.path == desc.path;
        // The list the slot's kind names first, then the other: an instrument may play in an effect slot and the
        // other way round, as ML Studio found the library in either list.
        let (in_effects, in_available) = (self.effects.iter().position(same), self.available.iter().position(same));
        let found = if fx_of(key).is_some() {
            in_effects.map(|i| (i, true)).or(in_available.map(|i| (i, false)))
        } else {
            in_available.map(|i| (i, false)).or(in_effects.map(|i| (i, true)))
        };
        let Some((index, effect)) = found else {
            return Err(if listed { "The playing plugin's library changed; reopen it before loading a preset" } else { NO_LIBRARY }.into());
        };
        let isolated = old.isolated;
        let (made, made_desc, _) = if effect { self.make_effect(index, Some(data))? } else { self.make_instrument(index, Some(data))? };
        let mut next = made.host();
        warm_up(&next.plugin, &made_desc, self.rate, effect);
        next.isolated = isolated;
        Ok(next)
    }

    /// Puts `next` in place of the instance under `key`; the old one is retired (`sweep_retired`).
    pub fn install_preset(&mut self, key: usize, next: Hosted) {
        self.hosted.insert(key, next);
    }

    /// An instance of effect `index` (of `effects`) started from `state`, activated at the device rate, not hosted under
    /// any key (a container's member, `crate::container`).
    pub fn instantiate_effect(&mut self, index: usize, state: Option<&[u8]>) -> Result<(SharedPlugin, String), String> {
        let (made, desc, name) = self.make_effect(index, state)?;
        warm_up(&made.plugin, &desc, self.rate, true);
        Ok((made.plugin, name))
    }

    fn make_effect(&mut self, index: usize, state: Option<&[u8]>) -> Result<(Made, Descriptor, String), String> {
        let a = self.effects.get(index).ok_or("no such effect")?.clone();
        self.native_check(&a.desc)?;
        let made = Made::effect(&a)?;
        let mut p = made.plugin.lock().map_err(|_| "plugin busy")?;
        self.start(&mut *p, &a.desc.name, state)?;
        drop(p);
        let name = a.desc.name.clone();
        Ok((made, a.desc, name))
    }

    /// Starts a new instance: activated at the device rate, then given its starting `state` (issue #458). Activation
    /// gives the plugin its sample rate and block size and turns it on (VST 2 `effSetSampleRate`, `effSetBlockSize`,
    /// `effMainsChanged`; VST 3 `setupProcessing`, `setActive`; CLAP `activate`), and every format takes a state while
    /// active: a plugin that works its state out at the rate it was given (one divided by it) needs that rate first.
    fn start(&mut self, p: &mut dyn os_host::Plugin, name: &str, state: Option<&[u8]>) -> Result<(), String> {
        if self.rate == 0 {
            self.rate = crate::transport::Transport::device_rate().unwrap_or(48000);
        }
        if std::env::var_os("OS_DEBUG").is_some() {
            eprintln!("[plugins] {name} activated at {} Hz", self.rate);
        }
        if !p.activate(self.rate) {
            return Err(format!("{name} could not start"));
        }
        if let Some(st) = state {
            // AQUILA: a plugin that rejects a saved state fails to open, so the project keeps its original state.
            if !p.load_state(st) && !st.is_empty() {
                return Err(format!("{name} rejected its saved settings; the original project state has been preserved"));
            }
        }
        Ok(())
    }

    /// The user just added the instance under `key` (a new channel's plugin, a new effect in a slot): its window opens
    /// detached while "Open new plugin windows floating" is on. Instances a project brings open docked, as before (spec:
    /// ui/settings-choices.md "Miscellaneous: naming, detached plugins and startup").
    pub fn added(&mut self, st: &crate::settings_file::SettingsStore, key: usize) {
        let on = st.check(&crate::prefs::DETACH_NEW);
        if self.hosted.contains_key(&key) {
            self.editor_events.push(EditorEvent::Detached(key, on));
        }
    }

    /// Removes the instance under `key` (closing its window first).
    pub fn drop_key(&mut self, key: usize) {
        self.editor_events.push(EditorEvent::Drop(key));
        self.hosted.remove(&key);
        self.presets.remove(&key);
    }

    /// Keeps the state of the instance under `key`, about to go with its channel or slot, in `stash` by its owner's id.
    pub fn keep(&mut self, key: usize) {
        if let Some(h) = self.hosted.remove(&key) {
            self.keep_hosted(&h, key >= FX_KEY);
            self.hosted.insert(key, h);
        }
    }

    /// The state of the instance under `key` kept in `stash` for `owner` too (a cloned channel, hosted from it on the
    /// next tick as a channel back from an undo is: `control::host::follow_apply`).
    pub fn stash_copy(&mut self, key: usize, owner: os_model::Id) {
        let Some(h) = self.hosted.get(&key).filter(|h| !h.stopped()) else { return };
        let Some((uid, state)) = h.lock_for_state().and_then(|p| Some((p.desc().uid(), p.save_state()?))) else { return };
        self.stash.retain(|e| e.0 .0 != owner.0);
        self.stash.push((owner, key >= FX_KEY, uid, state));
        if self.stash.len() > STASH_MAX {
            self.stash.remove(0);
        }
    }

    /// `keep` for an instance already taken out of `hosted`.
    fn keep_hosted(&mut self, h: &Hosted, fx: bool) {
        if h.owner.is_none() || h.stopped() {
            return;
        }
        let Some((uid, state)) = h.lock_for_state().and_then(|p| Some((p.desc().uid(), p.save_state()?))) else { return };
        let owner = h.owner;
        self.stash.retain(|e| e.0 .0 != owner.0);
        self.stash.push((owner, fx, uid, state));
        if self.stash.len() > STASH_MAX {
            self.stash.remove(0);
        }
    }

    /// Remembers the preset the instance under `key` holds and shows its name in the window's Presets box.
    pub fn set_preset(&mut self, key: usize, path: Option<PathBuf>) {
        if let Some(hosted) = self.hosted.get_mut(&key) { hosted.preset_program = None; }
        match path {
            Some(p) => self.presets.insert(key, p),
            None => self.presets.remove(&key),
        };
        self.editor_events.push(EditorEvent::PresetShown(key));
    }

    /// The name of the preset the instance under `key` holds.
    pub fn preset_name(&self, key: usize) -> Option<String> {
        self.presets.get(&key).map(|p| crate::presets::shown_name(p))
            .or_else(|| self.hosted.get(&key)?.preset_program.as_ref().map(|(_, _, name)| name.clone()))
    }

    /// What the window's Presets box of the instance under `key` shows: its preset's name, none while "Display preset
    /// name in preset selector" is unticked.
    pub fn shown_preset(&self, key: usize) -> Option<String> {
        self.preset_name(key).filter(|_| !self.hosted.get(&key).is_some_and(|h| h.hide_preset))
    }

    /// Window or slot menu ▸ Display preset name in preset selector: ticks (`show`) or unticks it for the instance under
    /// `key`; the open window's Presets box follows.
    pub fn show_preset_name(&mut self, key: usize, show: bool) {
        let Some(h) = self.hosted.get_mut(&key) else { return };
        h.hide_preset = !show;
        self.editor_events.push(EditorEvent::PresetShown(key));
    }

    /// Moves mixer slot instances: `m(track, slot)` gives the new place, `None` drops the instance.
    pub fn remap_fx(&mut self, m: &dyn Fn(u16, u8) -> Option<(u16, u8)>) {
        let keys: Vec<usize> = self.hosted.keys().copied().filter(|&k| fx_of(k).is_some()).collect();
        let mut moved = Vec::new();
        for k in keys {
            let (t, s) = fx_of(k).unwrap();
            match m(t, s) {
                Some((nt, ns)) if (nt, ns) == (t, s) => {}
                Some((nt, ns)) => {
                    if let Some(p) = self.presets.remove(&k) {
                        self.presets.insert(fx_key(nt, ns), p);
                    }
                    moved.push((fx_key(nt, ns), self.hosted.remove(&k).unwrap(), k))
                }
                None => {
                    self.keep(k);
                    self.drop_key(k);
                }
            }
        }
        self.editor_events.push(EditorEvent::FxMoves(moved.iter().map(|&(k, _, from)| (from, k)).collect()));
        for (k, h, _) in moved {
            if let Some(old) = self.hosted.insert(k, h) {
                self.keep_hosted(&old, true);
            }
        }
    }

    /// The mixer slot instances for the transport: (track, slot, effect).
    pub fn effects(&self) -> Vec<(usize, usize, SharedEffect)> {
        let hosted = self.hosted.range(FX_KEY..MEMBER_KEY).map(|(&k, h)| (k, h.plugin.clone() as SharedEffect));
        // A container's chain plays its slot (after a hosted instance still under the key, which it replaces); a
        // channel's container is an instrument (`instruments`).
        let chains = self.containers.range(FX_KEY..).map(|(&k, c)| (k, c.fx.clone() as SharedEffect));
        hosted
            .chain(chains)
            .map(|(k, fx)| {
                let (t, s) = fx_of(k).unwrap();
                (usize::from(t), usize::from(s), fx)
            })
            .collect()
    }

    /// Index of the available plugin called `name` (the built-in plugins come first).
    pub fn index_of(&self, name: &str) -> Option<usize> {
        let name = canonical_name(name);
        self.available.iter().position(|a| a.desc.name == name)
    }

    /// Index of the effect plugin called `name`.
    pub fn effect_index(&self, name: &str) -> Option<usize> {
        let name = canonical_name(name);
        self.effects.iter().position(|a| a.desc.name == name)
    }

    /// Index of the available instrument with identity `uid` (`Descriptor::uid`, e.g. `vst3:<class id>`).
    pub fn index_of_uid(&self, uid: &str) -> Option<usize> {
        self.available.iter().position(|a| same_uid(&a.desc.uid(), uid))
    }

    /// Index of the effect plugin with identity `uid`.
    pub fn effect_index_of_uid(&self, uid: &str) -> Option<usize> {
        self.effects.iter().position(|a| same_uid(&a.desc.uid(), uid))
    }

    /// What the instance under `key` (rack row or `fx_key`) is: format, id, name, file (for project files).
    pub fn descriptor(&self, key: usize) -> Option<Descriptor> {
        self.hosted.get(&key)?.descriptor.clone()
    }

    /// The saved state of the instance under `key`, in its format's own bytes.
    pub fn state(&self, key: usize) -> Option<Vec<u8>> {
        // An instance that refuses to say what it holds (`state_fail`: a test's stand-in for a plugin whose save
        // fails) has no state to save.
        #[cfg(any(test, feature = "test-util"))]
        if self.state_fail.contains(&key) {
            return None;
        }
        let mut plugin = self.hosted.get(&key)?.lock_for_state()?;
        // A save can arrive before the next audio block or editor tick: deliver queued parameter edits first.
        plugin.idle();
        plugin.save_state()
    }

    /// `state` for a save of the whole project: the instances share one contention budget (`deadline`), and each
    /// available one still gets a turn. `remote_deadline` is for a plugin that answers from another process.
    pub fn state_for_save(&self, key: usize, deadline: Instant, remote_deadline: Instant) -> Option<Vec<u8>> {
        #[cfg(any(test, feature = "test-util"))]
        if self.state_fail.contains(&key) {
            return None;
        }
        let hosted = self.hosted.get(&key)?;
        loop {
            match hosted.plugin.try_lock() {
                Ok(mut plugin) => {
                    plugin.idle();
                    return plugin.save_project_state(remote_deadline.saturating_duration_since(Instant::now()));
                }
                Err(std::sync::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                _ => return None,
            }
        }
    }

    /// Marks the instance under `key`, just created, as a copy standing in for a plugin in another format
    /// (`Hosted::stand_in`).
    pub fn mark_stand_in(&mut self, key: usize) {
        if let Some(h) = self.hosted.get_mut(&key) {
            h.stand_in = true;
        }
    }

    /// The user edited the instance under `key`: in its own window, with the parameter menu, or by loading a preset. A
    /// copy standing in for another format's plugin is saved as itself from then on (`Hosted::stand_in`).
    pub fn mark_edited(&mut self, key: usize) {
        if let Some(h) = self.hosted.get_mut(&key) {
            h.stand_in = false;
            if h.keep_file_state {h.keep_file_state=false;h.native_import_edited=true;}
            self.edit_revision = self.edit_revision.wrapping_add(1);
        }
    }

    /// Restores a `state` blob into the instance under `key`.
    pub fn set_state(&self, key: usize, data: &[u8]) -> bool {
        self.hosted.get(&key).and_then(|h| h.plugin.lock().ok()).is_some_and(|mut p| p.load_state(data))
    }

    /// Sets the parameter named `name` of the instance under `key` to plain value `plain` (the plugin's own range).
    /// False when the instance or the parameter is missing.
    pub fn set_param_named(&self, key: usize, name: &str, plain: f64) -> bool {
        let Some(mut p) = self.hosted.get(&key).and_then(|h| h.plugin.lock().ok()) else { return false };
        let Some(info) = (0..p.param_count()).filter_map(|i| p.param_info(i)).find(|i| i.name == name) else { return false };
        let n = if info.max > info.min { (plain - info.min) / (info.max - info.min) } else { 0.0 };
        p.set_param(info.id, n.clamp(0.0, 1.0))
    }

    /// The parameters of the instance under `key`, in the plugin's order.
    pub fn param_infos(&self, key: usize) -> Vec<os_host::ParamInfo> {
        let Some(p) = self.hosted.get(&key).and_then(|h| h.plugin.lock().ok()) else { return Vec::new() };
        (0..p.param_count()).filter_map(|i| p.param_info(i)).collect()
    }

    /// The normalized value of parameter `id` of the instance under `key`.
    pub fn param_value(&self, key: usize, id: u32) -> Option<f64> {
        self.hosted.get(&key)?.plugin.lock().ok()?.param_value(id)
    }

    /// A parameter-list preset (spec: plugins/presets.md "File format"): every parameter that is not read-only or the
    /// bypass (hidden ones too, which a preset may also list) goes to its default, then each listed one (by name, case ignored where no exact match) to its plain value. Returns the
    /// listed names the plugin does not have; `None` when nothing is hosted under `key`.
    pub fn apply_params(&self, key: usize, list: &[(String, f64)]) -> Option<Vec<String>> {
        let mut p = self.hosted.get(&key)?.plugin.lock().ok()?;
        Some(Self::apply_plugin_params(&mut *p, list))
    }

    /// `apply_params` on an instance not hosted yet.
    /// Sets knobs to what the plugin itself writes beside them ("Threshold", "-38 dB"). Returns those that never read so.
    pub fn apply_plugin_texts(p: &mut dyn os_host::Plugin, list: &[(String, String)]) -> Vec<String> {
        let infos: Vec<os_host::ParamInfo> = (0..p.param_count()).filter_map(|i| p.param_info(i)).collect();
        let mut missing = Vec::new();
        for (name, text) in list {
            let found = infos.iter().find(|i| &i.name == name).and_then(|info| knob_text::place(p, info, text).map(|at| (info.id, at)));
            match found {
                Some((id, at)) => { p.set_param(id, at); }
                None => missing.push(format!("{name}: {text}")),
            }
        }
        missing
    }

    pub fn apply_plugin_params(p: &mut dyn os_host::Plugin, list: &[(String, f64)]) -> Vec<String> {
        let infos: Vec<os_host::ParamInfo> = (0..p.param_count()).filter_map(|i| p.param_info(i)).collect();
        for i in infos.iter().filter(|i| !i.read_only && !i.bypass) {
            p.set_param(i.id, i.default);
        }
        // Parameter-list presets made before the Mode control describe Plate.
        #[cfg(feature = "stock-reverb")]
        if canonical_uid(&p.desc().id) == "com.aquila.studio.lemon-reverb"
            && list.iter().any(|(name, _)| lemon_reverb::params::DEFS.iter().any(|d| d.name.eq_ignore_ascii_case(name)))
            && !list.iter().any(|(name, _)| name.eq_ignore_ascii_case("Mode"))
            && let Some(mode) = infos.iter().find(|info| info.name == "Mode")
        {
            p.set_param(mode.id, 0.0);
        }
        let mut missing = Vec::new();
        for (name, plain) in list {
            let found = infos.iter().find(|i| &i.name == name).or_else(|| infos.iter().find(|i| i.name.eq_ignore_ascii_case(name)));
            match found {
                Some(i) => {
                    let n = if i.max > i.min { (plain - i.min) / (i.max - i.min) } else { 0.0 };
                    p.set_param(i.id, n.clamp(0.0, 1.0));
                }
                None => missing.push(name.clone()),
            }
        }
        missing
    }

    /// The project-file state of the Lemon Parametric EQ in mixer slot `key` (its plugin state converted back),
    /// `None` when the slot hosts something else.
    pub fn eq_file_state(&self, key: usize) -> Option<Vec<u8>> {
        let h = self.hosted.get(&key)?;
        let p = h.lock_for_state()?;
        if p.desc().name != LEMON_EQ {
            return None;
        }
        #[cfg(not(feature = "stock-parametric-eq-2"))]
        return None;
        #[cfg(feature = "stock-parametric-eq-2")]
        lemon_parametric_eq_2::params::fl_from_plugin_state(&p.save_state()?)
    }

    /// Edison's state (the project file's form) of the Tesla hosted under `key`; `None` for any other plugin.
    pub fn edison_file_state(&self, key: usize) -> Option<Vec<u8>> {
        let h = self.hosted.get(&key)?;
        let p = h.lock_for_state()?;
        if p.desc().name != TESLA {
            return None;
        }
        tesla::edison_from_plugin_state(&p.save_state()?)
    }

    /// Love Philter's state (the project file's form) of the Pulp Filter hosted under `key`; `None` for any other
    /// plugin, and for one on its starting state that was never edited.
    pub fn love_philter_file_state(&self, key: usize) -> Option<Vec<u8>> {
        let h = self.hosted.get(&key)?;
        let p = h.lock_for_state()?;
        if p.desc().name != PULP_FILTER {
            return None;
        }
        #[cfg(not(feature = "stock-pulp-filter"))]
        return None;
        #[cfg(feature = "stock-pulp-filter")]
        pulp_filter::fl_from_plugin_state(&p.save_state()?).filter(|b| !b.is_empty())
    }

    /// Maximus's state (the project file's form) of the Press hosted under `key`; `None` for any other plugin, and
    /// for one on its starting state that was never edited.
    pub fn maximus_file_state(&self, key: usize) -> Option<Vec<u8>> {
        let h = self.hosted.get(&key)?;
        let p = h.lock_for_state()?;
        if p.desc().name != PRESS {
            return None;
        }
        #[cfg(not(feature = "stock-press"))]
        return None;
        #[cfg(feature = "stock-press")]
        press::fl_from_plugin_state(&p.save_state()?).filter(|b| !b.is_empty())
    }

    /// The FL state (the project file's form) of the Lemon effect hosted under `key`, when it is the one that plays
    /// slots stored as `file` (`FL_RECREATIONS`); `None` for any other plugin.
    pub fn recreation_file_state(&self, key: usize, file: &str) -> Option<Vec<u8>> {
        let lemon = recreation_of(file)?;
        let h = self.hosted.get(&key)?;
        let p = h.lock_for_state()?;
        if p.desc().name != lemon || !crate::project_plugins::is_builtin(p.desc()) {
            return None;
        }
        fl_from_recreation_state(lemon, &p.save_state()?)
    }

    /// Row `row`'s Lemon Sampler takes the stretch settings `sound` holds (§9b), keeping its other settings.
    pub fn set_sampler_stretch(&mut self, row: usize, sound: &os_model::ChannelSound) -> bool {
        self.set_sampler(row, None, &stretch_params(sound))
    }

    /// Loads sample `path` into row `row`'s Lemon Sampler: its current state with a new `sample-path`, so every other
    /// setting stays. False when the row hosts nothing or the plugin refused the state.
    pub fn load_sample(&mut self, row: usize, path: &str) -> bool {
        self.set_sampler(row, Some(path), &[])
    }

    /// Loads sample `path` into row `row`'s ML Chop or ML 12 Bit. False when the row hosts neither, or the plugin
    /// refused the state.
    pub fn load_slicing_sample(&mut self, row: usize, path: &str) -> bool {
        let Some(h) = self.hosted.get(&row) else { return false };
        let Ok(mut plugin) = h.plugin.lock() else { return false };
        let desc = plugin.desc();
        if !crate::project_plugins::is_builtin(desc)
            || !matches!(desc.name.as_str(), "ML Chop" | lemon_chop::sampler12::NAME)
        {
            return false;
        }
        let is_sampler12 = desc.name == lemon_chop::sampler12::NAME;
        let Some(state) = plugin.save_state() else { return false };
        let state = if is_sampler12 {
            lemon_chop::sampler12::with_sample(&state, &resolve_sample(&self.settings, path))
        } else {
            with_chop_sample(&self.settings, &state, path)
        };
        let Some(state) = state else { return false };
        plugin.load_state(&state)
    }

    /// Row `row`'s Lemon Sampler takes parameters `set` and, with `path`, that sample, in one change of its state:
    /// every other setting stays. False when the row hosts nothing or the plugin refused the state.
    pub fn set_sampler(&mut self, row: usize, path: Option<&str>, set: &[(&str, serde_json::Value)]) -> bool {
        let Some(h) = self.hosted.get(&row) else { return false };
        let Ok(mut p) = h.plugin.lock() else { return false };
        let Some(mut new) = p.save_state() else { return false };
        if let Some(path) = path {
            let Some(b) = with_sample_path(&new, path) else { return false };
            new = b;
        }
        if !set.is_empty() {
            let Some(b) = with_params(&new, set) else { return false };
            new = b;
        }
        p.load_state(&new)
    }

    /// A file dropped on row `row`: `None` when its plugin does not take files itself.
    pub fn channel_file_drop(&mut self, row: usize, path: &str) -> Option<bool> {
        let reply = self.hosted.get(&row)?.plugin.lock().ok()?.load_dropped_file(path);
        if reply == Some(true) { self.mark_edited(row); }
        reply
    }

    /// Closes every window and drops every instance (a new or opened project).
    pub fn clear(&mut self) {
        self.editor_events.push(EditorEvent::Clear(self.hosted.keys().copied().collect()));
        self.hosted.clear();
        self.containers.clear();
        self.presets.clear();
        self.stash.clear();
        self.preset_waits.clear();
        // Scaling ▸ belongs to the project's windows: an opened project brings its own (`lemon_state`).
        self.editor_scales.clear();
        self.midi_outs.clear();
    }

    /// The sample file a Lemon Sampler instance holds (its persisted `sample-path`), `Some("")` when it has none.
    pub fn sampler_path(&self, row: usize) -> Option<String> {
        let h = self.hosted.get(&row)?;
        let blob = h.lock_for_state()?.save_state()?;
        sample_path_of(&blob)
    }

    /// Switches every hosted instance to offline rendering (an export) or back to live playback: plugins that know
    /// the difference use their best quality offline (Lemon Sampler: the resampler's exact weights).
    pub fn set_offline(&mut self, offline: bool) {
        // Lemon MIDI Out sends nothing while a render or export runs.
        crate::lemon_midi_out::set_offline(offline);
        for h in self.hosted.values() {
            if let Ok(mut p) = h.plugin.lock() {
                p.set_offline(offline);
            }
        }
    }

    /// The rate new instances start at.
    pub fn instrument_rate(&self) -> u32 {
        if self.rate != 0 { self.rate } else { crate::transport::Transport::device_rate().unwrap_or(48_000) }
    }

    /// Moves every hosted instance to sample rate `rate` (the audio settings changed); new ones start at it.
    pub fn set_rate(&mut self, rate: u32) {
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        for h in self.hosted.values() {
            if let Ok(mut p) = h.plugin.lock() {
                if !p.activate(rate) {
                    eprintln!("[plugins] an instance did not restart at {rate} Hz");
                }
            }
        }
    }

    /// The voices of every hosted instrument, as their last processed blocks left them (spec: audio/voices.md §5).
    pub fn voices(&self) -> usize {
        self.hosted.range(..FX_KEY).filter_map(|(_, h)| h.meter.as_ref()).map(|m| m.voices()).sum()
    }

    /// The instances for the transport.
    pub fn instruments(&self) -> Vec<(usize, SharedInstrument)> {
        let hosted = self.hosted.range(..FX_KEY).map(|(&r, h)| (r, h.plugin.clone() as SharedInstrument));
        // A channel's container plays its channel (`crate::container`).
        let chains = self.containers.range(..FX_KEY).map(|(&r, c)| (r, c.fx.clone() as SharedInstrument));
        hosted.chain(self.midi_outs.iter().map(|(&r, m)| (r, m.clone() as SharedInstrument))).chain(chains).collect()
    }

    /// Tells instance `key` that its menu `id` closed, with the entry picked: a pick runs now, on this (the UI) thread
    /// (spec: plugins/vst3-hosting.md §9).
    pub fn menu_done(&self, key: usize, id: u64, pick: Option<usize>) {
        if let Some(Ok(mut p)) = self.hosted.get(&key).map(|h| h.plugin.lock()) {
            p.menu_done(id, pick);
        }
    }

    /// The scale row `row`'s window is drawn at where the program would use `scale`: its Scaling ▸ choice, if any.
    pub fn scale_for(&self, row: usize, scale: f32) -> f32 {
        self.editor_scales.get(&row).copied().unwrap_or(scale)
    }

    /// Rack rows were renumbered (`m(old) = new`; `None` drops the instance and its window). The presets the instances
    /// hold go with them.
    pub fn remap(&mut self, m: &dyn Fn(usize) -> Option<usize>) {
        self.midi_outs = std::mem::take(&mut self.midi_outs).into_iter().filter_map(|(r, i)| Some((m(r)?, i))).collect();
        let rows: Vec<usize> = self.presets.range(..FX_KEY).map(|(&r, _)| r).collect();
        let presets: Vec<(usize, PathBuf)> = rows.into_iter().filter_map(|r| Some((r, self.presets.remove(&r)?))).filter_map(|(r, p)| Some((m(r)?, p))).collect();
        self.presets.extend(presets);
        // The editors go with their instances (`EditorEvent::Remap`); one whose instance goes closes first.
        let mut map = Vec::new();

        for (row, h) in std::mem::take(&mut self.hosted) {
            if row >= FX_KEY {
                self.hosted.insert(row, h);
            } else if let Some(n) = m(row) {
                map.push((row, Some(n)));
                // Two instances mapped onto one row: the one there goes, kept.
                if let Some(old) = self.hosted.insert(n, h) {
                    self.keep_hosted(&old, false);
                }
            } else {
                map.push((row, None));
                self.keep_hosted(&h, false);
            }
        }
        self.editor_events.push(EditorEvent::Remap(map));
    }

}

/// What the user is told when instance `name` stopped after exception `code`.
pub fn stopped_message(name: &str, code: u32, effect: bool) -> String {
    let now = if effect { "its slot passes the sound through" } else { "its channel is silent" };
    format!("{}: {now}. Save your project and restart Lemon Studio to use it again", os_host::guard::stopped_text(name, code))
}

impl Drop for Hosted {
    /// The instance is retired, not destroyed here: see [`sweep_retired`]. Its editor was closed by whatever let it
    /// go (`Editor::close`).
    fn drop(&mut self) {
        let plugin = self.plugin.clone();
        let _ = RETIRED.try_with(|r| r.borrow_mut().0.push((plugin, self.made)));
    }
}

/// How long the program waits for a plugin's first blocks; one that takes longer goes on with them by itself, and the
/// engine finds it busy.
const WARMS_UP: Duration = Duration::from_secs(2);

/// Has a new instance out of a file process a few silent blocks before an engine plays it. Some fill their tables, start
/// their threads or read their sounds when they are first processed (Six Sines: 0.3 to 0.9 s): in the engine every
/// channel would be silent for as long. The program's own are quick, and start as they always did.
fn warm_up(plugin: &SharedPlugin, desc: &Descriptor, rate: u32, effect: bool) {
    const FRAMES: usize = 256;
    if crate::project_plugins::is_builtin(desc) {
        return;
    }
    let (plugin, (done, warm)) = (plugin.clone(), std::sync::mpsc::channel());
    let run = move || {
        let _audio = os_engine::parallel::AudioScope::enter();
        if let Ok(mut p) = plugin.lock() {
            for block in 0..4u32 {
                let (mut l, mut r) = ([0f32; FRAMES], [0f32; FRAMES]);
                if effect {
                    p.process_fx(rate, &mut l, &mut r);
                } else {
                    let frame = u64::from(block) * FRAMES as u64;
                    os_engine::Instrument::transport(&mut *p, &os_engine::TransportInfo {
                        playing: false, tempo: 120.0, frame, beats: 0.0, bar_start: 0.0, bar: 0, numerator: 4, denominator: 4, looping: None,
                    });
                    os_engine::Instrument::process(&mut *p, rate, &mut l, &mut r);
                }
            }
        }
        let _ = done.send(());
    };
    if std::thread::Builder::new().name("plugin warm-up".into()).spawn(run).is_ok() {
        let _ = warm.recv_timeout(WARMS_UP);
    }
}

/// How long an instance out of a file lives at least. Some begin work of their own as they are made and do not stop it as
/// they end: Odin 2 draws its pictures to size when it first opens, and the thread that does so brought the whole program
/// down when the instance went before it was done.
const SETTLES: Duration = Duration::from_secs(60);

fn settled(made: Option<Instant>) -> bool { made.is_none_or(|made| made.elapsed() >= SETTLES) }

/// The retired instances of a thread (`RETIRED`), with the time that each was made.
struct RetiredPlugins(Vec<(SharedPlugin, Option<Instant>)>);

impl Drop for RetiredPlugins {
    fn drop(&mut self) {
        let left = std::mem::take(&mut self.0);
        #[cfg(windows)]
        {
            #[link(name = "ntdll")]
            unsafe extern "system" {
                fn RtlDllShutdownInProgress() -> u8;
            }

            // Windows has already stopped the other threads during process detach.
            // Run plug-in destructors during the normal UI sweep, while their workers can still exit.
            // SAFETY: this Windows API only reads the loader's process-shutdown state.
            if unsafe { RtlDllShutdownInProgress() } != 0 {
                std::mem::forget(left);
                return;
            }
        }
        // The program ends: one that has not settled yet goes with it.
        for (plugin, made) in left {
            if !settled(made) { std::mem::forget(plugin); }
        }
    }
}

thread_local! {
    /// Instances the app has let go of while the engine may still hold them (it lets go on its own thread when it
    /// swaps in a new engine). A plugin is destroyed on the UI thread, never on the engine's: plugins free their UI-side
    /// objects in their destructors, and doing it on another thread while the UI thread delivers the plugin's
    /// messages corrupted memory (spec: plugins/plugin-formats.md, "Destroying instances").
    static RETIRED: std::cell::RefCell<RetiredPlugins> = const { std::cell::RefCell::new(RetiredPlugins(Vec::new())) };
}

/// Destroys the retired instances nothing else holds any more, once they have settled (UI thread: every tick, and at
/// exit).
pub fn sweep_retired() {
    let gone: Vec<_> = RETIRED
        .try_with(|r| {
            let mut r = r.borrow_mut();
            let (gone, kept) = std::mem::take(&mut r.0).into_iter().partition(|(p, made)| Arc::strong_count(p) == 1 && settled(*made));
            r.0 = kept;
            gone
        })
        .unwrap_or_default();
    // Outside the borrow: a plugin's destructor may run a message loop that retires another instance.
    drop(gone);
}

/// The program ends (UI thread): what has settled is destroyed. An instance that stays, as it is too new or the engine
/// still holds it, is there when the exit code of its library runs, and that brought the program down on its way out
/// (Sunset Circuits): the process then ends without that code (`os_host::guard::exit`).
pub fn retire_at_exit() {
    sweep_retired();
    if RETIRED.try_with(|r| !r.borrow().0.is_empty()).unwrap_or(true) { os_host::guard::avoid_process_detach_on_exit(); }
}

/// The retired instances are as old as they need to be (tests).
#[cfg(any(test, feature = "test-util"))]
pub fn retire_as_if_later() {
    RETIRED.with(|r| r.borrow_mut().0.iter_mut().for_each(|(_, made)| *made = made.and_then(|made| made.checked_sub(SETTLES))));
}

/// Retired instances still held elsewhere (tests).
#[cfg(any(test, feature = "test-util"))]
pub fn retired_count() -> usize {
    RETIRED.with(|r| r.borrow().0.len())
}

/// AQUILA's own instruments, each a crate of its own over `plugins/aquila-synths`.
pub const LINKED_INSTRUMENTS: [&str; 40] = ["ML Analog", "ML Keys", "ML Organ", "ML Pluck", "ML Mallet", "ML Drum Synth", "AQ Grand Piano", "AQ Studio Drums", "AQ Electric Bass", "AQ Strings", "AQ Workstation", "AQ Mello", "AQ Wavetable", "AQ Poly Analog", "AQ Club Synth", "AQ Sub Bass", "AQ Lo-Fi Keys", "AQ Chord Synth", "AQ Upright", "AQ Electric Piano", "AQ Toy Keys", "AQ Acoustic Bass", "AQ Acoustic Guitar", "AQ Electric Guitar", "AQ Orchestral Perc", "AQ Percussion", "AQ Brass", "AQ Reed", "AQ World Winds", "AQ World Plucks", "AQ Choir", "AQ Bowed", "AQ Modular", "AQ Supersaw", "AQ Atmos", "AQ Pad Machine", "AQ FM Lab", "AQ Granular", "AQ Additive", "AQ Acid Bass"];

/// Name of Lemon Studio's sampler plugin: it plays and edits every sampler channel (spec: plugins/lemon-sampler.md §7).
pub const LEMON_SAMPLER: &str = "ML Sampler";
/// Name of Lemon Studio's parametric EQ plugin.
pub const LEMON_EQ: &str = "ML EQ";
/// `prepare_preset`'s error for an instance whose library is not among the listed plugins.
pub const NO_LIBRARY: &str = "The playing plugin's library is unavailable; reopen it before loading a preset";
/// Lemon Studio's effects compiled in besides the EQ (`builtin_effects`, in this order). They have no file plugin of
/// their own to be stored as, so a project stores them wrapped, as it stored their plugin files
/// (`project_plugins::is_wrapped`).
pub const LINKED_EFFECTS: [&str; 120] = [
    "ML Limiter",
    "ML Reverb",
    "ML Delay",
    "ML Soft Clipper",
    "ML Fast Distortion",
    "ML Balance",
    "ML Stereo Enhancer",
    "ML Transient Processor",
    "ML Chorus",
    "ML Stereo Shaper",
    "Lemon Filter",
    TESLA,
    "ML Tape",
    "ML Hall",
    "Lemon Flanger",
    "Lemon Phaser",
    LEMON_PEAK_CONTROLLER,
    LEMON_FORMULA_CONTROLLER,
    LEMON_VOCODER,
    LEMON_DROP,
    "ML Phase",
    "ML De-Esser",
    "ML Meter",
    "ML Pitch Shift",
    "ML Space",
    "ML Vocoder",
    "ML Reference",
    "ML Split",
    "ML Waveshaper",
    "ML Tuner",
    "ML Frequency Shift",
    "ML Multiband Delay",
    "ML Time Shaper",
    "ML Vocal Tune",
    "ML Amp",
    "ML Riser",
    ml_video_player::NAME,
    ml_utility_core::compressorlab::ml11766::NAME,
    ml_utility_core::compressorlab::ml_la2aa::NAME,
    ml_utility_core::gain::NAME,
    ml_channel_mix::VOCALS,
    ml_channel_mix::GUITARS,
    ml_channel_mix::DRUM_MIX,
    ml_spacer::NAME,
    lemon_chop::sampler12::fx::NAME,
    ml_utility_core::ott::NAME,
    ml_spectral_duck::NAME,
    "ML Orbit",
    "ML Gate",
    "ML Bus Comp",
    "ML Saturator",
    "ML Low End",
    "ML Width",
    "ML Rotor",
    "ML Denoise",
    "ML Pedals",
    "ML Vocal Rider",
    "ML Air",
    "ML Breath",
    "ML Doubler",
    "AQ Resonator",
    "AQ Dynamic EQ",
    "AQ Resonance",
    "AQ Multiband Comp",
    "AQ Maximizer",
    "AQ Analog Drive",
    "AQ Multi Echo",
    "AQ Lo-Fi Box",
    "AQ Linear EQ",
    "AQ Tilt EQ",
    "AQ Tube Program EQ",
    "AQ Console EQ",
    "AQ Graphic 31",
    "AQ Formant Filter",
    "AQ Tube Comp",
    "AQ Diode Comp",
    "AQ Expander",
    "AQ Glue VCA",
    "AQ Clip Pro",
    "AQ Envelope Shaper",
    "AQ Loudness Rider",
    "AQ Multiband Sat",
    "AQ Preamp",
    "AQ Console Bus",
    "AQ Reel Tape",
    "AQ Cassette",
    "AQ Vinyl",
    "AQ Tube Warmth",
    "AQ Bitcrush Pro",
    "AQ Cabinet",
    "AQ Sub Harm",
    "AQ Vintage Verb",
    "AQ Massive Space",
    "AQ Shimmer",
    "AQ Plate",
    "AQ Room Verb",
    "AQ Spring",
    "AQ Reverse Reverb",
    "AQ Crystal Echo",
    "AQ Grain Delay",
    "AQ Tape Echo",
    "AQ BBD Delay",
    "AQ Formant Shifter",
    "AQ Micro Width",
    "AQ Sweep Filter",
    "AQ Auto Pan",
    "AQ Ring Mod",
    "AQ Vibrato",
    "AQ Tremolo",
    "AQ Harmonizer",
    "AQ Stutter",
    "AQ Filter Bank",
    "AQ MidSide",
    "AQ Phase Align",
    "AQ Sidechain Duck",
    "AQ Loudness Meter",
    "AQ Spectrum Lab",
    "AQ HalfTime",
    "AQ Beat Shaper",
    "AQ Better 1 or 2",
];
/// Lemon Studio's effects compiled in that a project stores under the FL plugin they recreate, with that plugin's
/// state (`new_slot`, `store_builtin_states`), so they are never saved wrapped.
pub const FILE_MAPPED: [&str; 3] = [LEMON_EQ, PULP_FILTER, PRESS];
/// Name of Lemon Peak Controller, Lemon Studio's peak follower and LFO controller: its outputs drive the project's links
/// (spec: plugins/lemon-peak-controller.md).
pub const LEMON_PEAK_CONTROLLER: &str = "Lemon Peak Controller";
/// Name of Lemon Formula Controller, Lemon Studio's formula controller: its output drives the project's links (spec:
/// plugins/lemon-formula-controller.md).
pub const LEMON_FORMULA_CONTROLLER: &str = "Lemon Formula Controller";
/// Name of Lemon Vocoder, Lemon Studio's vocoder (spec: plugins/lemon-vocoder.md).
pub const LEMON_VOCODER: &str = "Lemon Vocoder";
/// The plugin name a project file stores for Vocodex (file-format identifier, kept for interop): slots with it are
/// played and edited by Lemon Vocoder (spec: plugins/lemon-vocoder.md §6).
pub const VOCODEX_FILE_NAME: &str = "Vocodex";
/// Name of Lemon Drop, Lemon Studio's audio visualizer (spec: plugins/lemon-drop.md).
pub const LEMON_DROP: &str = "Lemon Drop";
/// The plugin name a project file stores for Wave Candy (file-format identifier, kept for interop): slots with it are
/// shown by Lemon Drop (spec: plugins/lemon-drop.md "Projects").
pub const WAVE_CANDY_FILE_NAME: &str = "Wave Candy";
/// Name of Tesla, Lemon Studio's audio editor and recorder (spec: plugins/tesla/README.md).
pub const TESLA: &str = "ML Tesla";
/// Name of Pulp Filter, Lemon Studio's pattern-controlled multi-filter (spec: plugins/lemon-pulp-filter.md).
pub const PULP_FILTER: &str = "ML Filter";
/// The plugin name a project file stores for Love Philter (file-format identifier, kept for interop): slots with it
/// are played and edited by Pulp Filter (spec: plugins/lemon-pulp-filter.md §6).
pub const LOVE_PHILTER_FILE_NAME: &str = "Fruity Love Philter";
/// Name of Press, Lemon Studio's multiband maximiser (spec: plugins/lemon-press.md).
pub const PRESS: &str = "ML Press";
/// The setting that shows the resize grip of ML Press's and ML Limiter's windows.
pub const DYNAMICS_RESIZE_VISIBLE: &str = "visible_dynamics-editor-resize";
/// The plugin name a project file stores for Maximus (file-format identifier, kept for interop): slots with it are
/// played and edited by Press (spec: plugins/lemon-press.md §6).
pub const MAXIMUS_FILE_NAME: &str = "Maximus";
/// The plugin name a project file stores for Edison (file-format identifier, kept for interop): slots with it are
/// played by Tesla (spec: plugins/tesla/README.md "Opening Edison slots").
pub const EDISON_FILE_NAME: &str = "Edison";
/// The plugin name a project file stores for the parametric EQ (file-format identifier, kept for interop): slots
/// with it are played by Lemon Parametric EQ (spec: plugins/lemon-parametric-eq-2.md §8).
pub const EQ_FILE_NAME: &str = "Fruity Parametric EQ 2";
/// The built-in plugins' earlier names, newest first, with their names now: "Lemon Parametric EQ 2" and "Lemon 3x Osc"
/// (2026-10-13 to 2026-10-14), and the "Open" names before the line was renamed "Lemon". Plugin files and preset
/// folders made earlier still carry them (spec: plugins/plugin-formats.md, identity).
pub const OLD_NAMES: [(&str, &str); 29] = [
    ("ML Convolver", "ML Space"),
    ("Lemon Master Assistant", "ML Master Assistant"),
    ("Lemon Sampler", "ML Sampler"),
    ("Lemon Trio", "ML Trio"),
    ("Lemon Reverb", "ML Reverb"),
    ("Lemon Delay", "ML Delay"),
    ("Lemon Limiter", "ML Limiter"),
    ("Lemon Soft Clipper", "ML Soft Clipper"),
    ("Lemon Fast Distortion", "ML Fast Distortion"),
    ("Lemon Balance", "ML Balance"),
    ("Lemon Stereo Enhancer", "ML Stereo Enhancer"),
    ("Lemon Transient Processor", "ML Transient Processor"),
    ("Lemon Chorus", "ML Chorus"),
    ("Lemon Stereo Shaper", "ML Stereo Shaper"),
    ("Lemon Tape", "ML Tape"),
    ("Lemon Hall", "ML Hall"),
    ("Lemon Chop", "ML Chop"),
    ("Lemon Wave", "ML Wave"),
    ("Lemon Parametric EQ", "ML EQ"),
    ("Citrus", "ML Citrus"),
    ("Tesla", "ML Tesla"),
    ("Pulp Filter", PULP_FILTER),
    ("ML Pulp Filter", PULP_FILTER),
    ("Press", "ML Press"),

    ("Lemon Parametric EQ 2", LEMON_EQ),
    ("Lemon 3x Osc", crate::osc3::LEMON_TRIO),
    ("Open Sampler", LEMON_SAMPLER),
    ("Open Parametric EQ 2", LEMON_EQ),
    ("Open 3x Osc", crate::osc3::LEMON_TRIO),
];

/// How the CLAP ids of this program's own plugins begin.
pub const OWN: &str = "com.aquila.studio.";
/// How they began in Lemon Studio, ML Studio and AQUILA before 28.1.
const OWN_BEFORE: [&str; 5] = ["org.lemonstudio.", "org.openstudio.", "org.aquila.", "com.mlstudio.", "de.michaellane."];

/// Maps the CLAP ids that this program's plugins had before (`OWN_BEFORE`) and `OpenStudio*` VST3 class ids (bare or
/// prefixed with `clap:` / `vst3:`) to the ones they have now, so songs, presets, plugin preferences and containers made
/// with them, also in Lemon Studio and ML Studio, keep loading.
pub fn canonical_uid(uid: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    let (prefix, rest) = match uid.split_once(':') {
        Some((p, r)) if p.eq_ignore_ascii_case("clap") || p.eq_ignore_ascii_case("vst3") => (Some(p), r),
        _ => (None, uid),
    };
    let own = |before: &&str| rest.get(..before.len()).filter(|start| start.eq_ignore_ascii_case(before)).map(|start| &rest[start.len()..]);
    let mapped: Option<Cow<'static, str>> = if let Some(name) = OWN_BEFORE.iter().find_map(own) {
        Some(Cow::Owned(format!("{OWN}{}", name_now(name))))
    } else if rest.eq_ignore_ascii_case("4F70656E53747564696F53616D706C72") {
        // Legacy VST3 FUID for "OpenStudioSamplr" -> "LemonStudioSmplr"
        Some(Cow::Borrowed("4C656D6F6E53747564696F536D706C72"))
    } else if rest.eq_ignore_ascii_case("4F70656E53747564696F506172455132") {
        // Legacy VST3 FUID for "OpenStudioParEQ2" -> "LemonStudioParEQ"
        Some(Cow::Borrowed("4C656D6F6E53747564696F5061724551"))
    } else if rest.eq_ignore_ascii_case("4F70656E53747564696F33784F736321") {
        // Legacy VST3 FUID for "OpenStudio3xOsc!" -> "LemonStudioTrio!"
        Some(Cow::Borrowed("4C656D6F6E53747564696F5472696F21"))
    } else {
        None
    };
    match (prefix, mapped) {
        (Some(p), Some(m)) => Cow::Owned(format!("{}:{m}", p.to_ascii_lowercase())),
        (None, Some(m)) => m,
        (_, None) => Cow::Borrowed(uid),
    }
}

/// The `clap:` uids that an own plugin had before the one it has now: where something is kept under a uid's own name.
pub fn uids_before(uid: &str) -> Vec<String> {
    let Some(now) = uid.strip_prefix("clap:").and_then(|id| id.strip_prefix(OWN)) else { return Vec::new() };
    let names = RENAMED.iter().filter(|(_, name)| *name == now).map(|&(old, _)| old).chain([now]);
    names.flat_map(|name| OWN_BEFORE.iter().map(move |before| format!("clap:{before}{name}"))).collect()
}

/// Whether two plugin identities refer to the same plugin, one of them maybe by an id it had before (`canonical_uid`).
pub fn same_uid(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || canonical_uid(a).eq_ignore_ascii_case(&canonical_uid(b))
}

/// The Lemon effects compiled in (`LINKED_EFFECTS`) that recreate an FL mixer effect, by the plugin name a project file
/// stores for it (file-format identifiers, kept for interop): an opened project's slot holding one is played and edited
/// by the Lemon effect, started from the slot's saved state, and saved back as the FL effect with that effect's state
/// (`App::sync_effects`, `App::store_builtin_states`; spec: plugins/lemon-small-effects.md "Opened projects' slots").
/// Not Lemon Stereo Shaper: the difference output is the mixer slot's alone (spec: plugins/lemon-stereo-shaper.md §5),
/// so the engine's own Stereo Shaper keeps playing those slots.
pub const FL_RECREATIONS: [(&str, &str); 16] = [
    ("Fruity Limiter", "ML Limiter"),
    ("Fruity Reeverb 2", "ML Reverb"),
    ("Fruity Delay 3", "ML Delay"),
    ("Fruity Soft Clipper", "ML Soft Clipper"),
    ("Fruity Fast Dist", "ML Fast Distortion"),
    ("Fruity Balance", "ML Balance"),
    ("Fruity Stereo Enhancer", "ML Stereo Enhancer"),
    ("Transient Processor", "ML Transient Processor"),
    ("Fruity Chorus", "ML Chorus"),
    ("Fruity Filter", "Lemon Filter"),
    ("Fruity Flanger", "Lemon Flanger"),
    ("Fruity Phaser", "Lemon Phaser"),
    ("Fruity Peak Controller", LEMON_PEAK_CONTROLLER),
    ("Fruity Formula Controller", LEMON_FORMULA_CONTROLLER),
    (VOCODEX_FILE_NAME, LEMON_VOCODER),
    (WAVE_CANDY_FILE_NAME, LEMON_DROP),
];

/// Lemon Parametric EQ's plugin state for an EQ slot state; `None` when the EQ is not in this build.
pub fn eq_state_from_fl(fl: &[u8]) -> Option<Vec<u8>> {
    #[cfg(feature = "stock-parametric-eq-2")]
    return Some(lemon_parametric_eq_2::params::plugin_state_from_fl(fl));
    #[cfg(not(feature = "stock-parametric-eq-2"))]
    {
        let _ = fl;
        None
    }
}

/// Pulp Filter's plugin state for a Love Philter slot state (bytes that are not one: its starting state); `None` when
/// Pulp Filter is not in this build.
pub fn pulp_filter_state_from_fl(fl: &[u8]) -> Option<Vec<u8>> {
    #[cfg(feature = "stock-pulp-filter")]
    return Some(pulp_filter::plugin_state_from_fl(fl));
    #[cfg(not(feature = "stock-pulp-filter"))]
    {
        let _ = fl;
        None
    }
}

/// Press's plugin state for a Maximus slot state (bytes that are not one: its starting state); `None` when Press is
/// not in this build.
pub fn press_state_from_fl(fl: &[u8]) -> Option<Vec<u8>> {
    #[cfg(feature = "stock-press")]
    return Some(press::plugin_state_from_fl(fl));
    #[cfg(not(feature = "stock-press"))]
    {
        let _ = fl;
        None
    }
}

/// The names in own plugins' ids that changed, each with the one it is now.
const RENAMED: [(&str, &str); 5] = [
    ("open-sampler", "lemon-sampler"), ("open-parametric-eq-2", "lemon-parametric-eq"), ("open-3x-osc", "lemon-trio"),
    ("lemon-chop", "ml-chop"), ("lemon-wave", "ml-wave"),
];

/// The name in an own plugin's id now, for one that changed (`canonical_uid`).
fn name_now(name: &str) -> &str {
    RENAMED.iter().find(|(old, _)| old.eq_ignore_ascii_case(name)).map_or(name, |&(_, now)| now)
}

/// A built-in plugin's name now, for one it had earlier (`OLD_NAMES`).
pub fn canonical_name(name: &str) -> &str {
    OLD_NAMES.iter().find(|(old, _)| *old == name).map_or(name, |(_, now)| *now)
}

/// The Lemon effect of `FL_RECREATIONS` that plays slots stored as `file` (any case: files may spell the id
/// differently).
pub fn recreation_of(file: &str) -> Option<&'static str> {
    FL_RECREATIONS.iter().find(|(f, _)| f.eq_ignore_ascii_case(file)).map(|&(_, lemon)| lemon)
}

/// Lemon effect `lemon`'s plugin state for an FL slot state of the effect it recreates (`FL_RECREATIONS`).
pub fn recreation_state_from_fl(lemon: &str, fl: &[u8]) -> Option<Vec<u8>> {
    use lemon_small_fx::params::plugin_state_from_fl as small;
    Some(match lemon {
        #[cfg(feature = "stock-limiter")]
        "ML Limiter" => lemon_limiter::params::plugin_state_from_fl(fl),
        #[cfg(feature = "stock-reverb")]
        "ML Reverb" => lemon_reverb::params::plugin_state_from_fl(fl),
        #[cfg(feature = "stock-delay")]
        "ML Delay" => lemon_delay::params::plugin_state_from_fl(fl),
        "ML Soft Clipper" => small(lemon_small_fx::soft_clipper::SPEC, fl),
        "ML Fast Distortion" => small(lemon_small_fx::fast_distortion::SPEC, fl),
        "ML Balance" => small(lemon_small_fx::balance::SPEC, fl),
        "ML Stereo Enhancer" => small(lemon_small_fx::stereo_enhancer::SPEC, fl),
        "ML Transient Processor" => small(lemon_small_fx::transient_processor::SPEC, fl),
        "ML Chorus" => small(lemon_small_fx::chorus::SPEC, fl),
        "Lemon Filter" => small(lemon_small_fx::filter::SPEC, fl),
        "Lemon Flanger" => small(lemon_small_fx::flanger::SPEC, fl),
        "Lemon Phaser" => small(lemon_small_fx::phaser::SPEC, fl),
        LEMON_PEAK_CONTROLLER => small(lemon_small_fx::peak_controller::SPEC, fl),
        LEMON_FORMULA_CONTROLLER => small(lemon_small_fx::formula_controller::SPEC, fl),
        LEMON_VOCODER => small(lemon_small_fx::vocoder::SPEC, fl),
        #[cfg(feature = "stock-drop")]
        LEMON_DROP => lemon_drop::plugin_state_from_fl(fl),
        _ => return None,
    })
}

/// The FL slot state (the project file's form) of Lemon effect `lemon`'s plugin state `blob`; `None` for another
/// plugin or a blob that is not its state.
pub fn fl_from_recreation_state(lemon: &str, blob: &[u8]) -> Option<Vec<u8>> {
    use lemon_small_fx::params::fl_from_plugin_state as small;
    match lemon {
        #[cfg(feature = "stock-limiter")]
        "ML Limiter" => lemon_limiter::params::fl_from_plugin_state(blob),
        #[cfg(feature = "stock-reverb")]
        "ML Reverb" => lemon_reverb::params::fl_from_plugin_state(blob),
        #[cfg(feature = "stock-delay")]
        "ML Delay" => lemon_delay::params::fl_from_plugin_state(blob),
        "ML Soft Clipper" => small(lemon_small_fx::soft_clipper::SPEC, blob),
        "ML Fast Distortion" => small(lemon_small_fx::fast_distortion::SPEC, blob),
        "ML Balance" => small(lemon_small_fx::balance::SPEC, blob),
        "ML Stereo Enhancer" => small(lemon_small_fx::stereo_enhancer::SPEC, blob),
        "ML Transient Processor" => small(lemon_small_fx::transient_processor::SPEC, blob),
        "ML Chorus" => small(lemon_small_fx::chorus::SPEC, blob),
        "Lemon Filter" => small(lemon_small_fx::filter::SPEC, blob),
        "Lemon Flanger" => small(lemon_small_fx::flanger::SPEC, blob),
        "Lemon Phaser" => small(lemon_small_fx::phaser::SPEC, blob),
        LEMON_PEAK_CONTROLLER => small(lemon_small_fx::peak_controller::SPEC, blob),
        LEMON_FORMULA_CONTROLLER => small(lemon_small_fx::formula_controller::SPEC, blob),
        LEMON_VOCODER => small(lemon_small_fx::vocoder::SPEC, blob),
        #[cfg(feature = "stock-drop")]
        LEMON_DROP => lemon_drop::fl_from_plugin_state(blob),
        _ => None,
    }
}

/// What the mixer shows for a slot's stored plugin name.
pub fn slot_label(name: &str) -> &str {
    let now = match name {
        EQ_FILE_NAME => LEMON_EQ,
        EDISON_FILE_NAME => TESLA,
        LOVE_PHILTER_FILE_NAME => PULP_FILTER,
        MAXIMUS_FILE_NAME => PRESS,
        _ => recreation_of(name).unwrap_or(name),
    };
    // A project or preset saved under a plugin's earlier name shows the name it has now ("Lemon Sampler" >
    // "ML Sampler").
    canonical_name(now)
}

/// A new slot for effect `name`: what the project stores (Lemon Parametric EQ as the file's EQ with its default
/// state, Pulp Filter as the file's Love Philter and Press as the file's Maximus with their starting states, so the file
/// opens elsewhere; other effects by name).
pub fn new_slot(name: &str) -> os_model::SlotPlugin {
    #[cfg(feature = "stock-parametric-eq-2")]
    if name == LEMON_EQ {
        return os_model::SlotPlugin { id: os_model::Id::NONE, name: EQ_FILE_NAME.into(), state: lemon_parametric_eq_2::params::default_state(), midi: Default::default() };
    }
    if name == PULP_FILTER {
        os_model::SlotPlugin { id: os_model::Id::NONE, name: LOVE_PHILTER_FILE_NAME.into(), state: os_engine::effects::love_philter::state::State::new_default().to_bytes(), midi: Default::default() }
    } else if name == PRESS {
        os_model::SlotPlugin { id: os_model::Id::NONE, name: MAXIMUS_FILE_NAME.into(), state: os_engine::effects::maximus::state::State::new_default().to_bytes(), midi: Default::default() }
    } else {
        os_model::SlotPlugin { id: os_model::Id::NONE, name: name.into(), state: Vec::new(), midi: Default::default() }
    }
}

/// File (in the user folder) remembering which native plugins passed the child-process check.
#[cfg(feature = "fl-native")]
const NATIVE_CHECKS: &str = "native-checks.txt";
/// The sampler parameter a note's sample start modulates per note (Lemon Sampler's START OFFSET).
const SAMPLE_START: &str = "Sample start offset";
/// Lemon Sampler's hidden parameter an audio clip voice's end modulates per note.
const CLIP_END: &str = "Clip end";

/// Lemon Sampler's starting state for a sampler channel of the project: its sample, its five envelope records, its
/// stretch settings, the sample's start, length, loop points, loop options and precomputed effects, the channel
/// filter, declick mode and sampler flags, and the root note page (nih-plug JSON state with the u64 length prefix of
/// its CLAP state; spec: plugins/lemon-sampler.md §6, §7).
pub fn sampler_state(st: &crate::settings_file::SettingsStore, ch: &os_model::Channel) -> Vec<u8> {
    let mut params = Vec::new();
    // Model records: panning, volume, cutoff (Mod X), resonance (Mod Y), pitch.
    for (k, (e, pre)) in ch.envelopes.iter().zip(ENV_PREFIXES).enumerate() {
        let f = |v: f32| format!("{{\"f32\":{v}}}");
        let time = |field: i32| f(field.max(0) as f32 / 65536.0);
        let scale = amount_scale(k);
        params.push(format!("\"{pre}_on\":{{\"bool\":{}}}", e.enabled));
        for (id, v) in [
            ("delay", time(e.delay)),
            ("att", time(e.attack)),
            ("hold", time(e.hold)),
            ("dec", time(e.decay)),
            ("sus", f(e.sustain.clamp(0, 128) as f32 / 128.0)),
            ("rel", time(e.release)),
            ("att_t", f(e.attack_tension.clamp(-128, 128) as f32 / 128.0)),
            ("dec_t", f(e.decay_tension.clamp(-128, 128) as f32 / 128.0)),
            ("rel_t", f(e.release_tension.clamp(-128, 128) as f32 / 128.0)),
            ("amt", f(e.amount.clamp(-scale, scale) as f32 / scale as f32)),
            ("lfo_delay", time(e.lfo_delay)),
            ("lfo_att", time(e.lfo_attack)),
            ("lfo_speed", time(e.lfo_speed)),
            ("lfo_amt", f(e.lfo_amount.clamp(-scale, scale) as f32 / scale as f32)),
        ] {
            params.push(format!("\"{pre}_{id}\":{v}"));
        }
        params.push(format!("\"{pre}_lfo_shape\":{{\"i32\":{}}}", e.lfo_shape.clamp(0, 2)));
        for (bit, id) in ENV_FLAGS {
            params.push(format!("\"{pre}_{id}\":{{\"bool\":{}}}", e.flags & bit != 0));
        }
    }
    params.push(format!("\"ts_formant\":{{\"f32\":{}}}", f32::from(ch.sound.stretch_formant) / 100.));
    // Stretch settings (spec: audio/time-stretch.md "Fields"; Lemon Sampler stretches for the channel).
    if ch.sound.stretch != [0; 4] {
        for (id, v) in stretch_params(&ch.sound) {
            params.push(format!("\"{id}\":{v}"));
        }
    }
    for (id, v) in sample_params(&ch.sound, ch.kind == os_model::ChannelKind::AudioClip) {
        params.push(format!("\"{id}\":{v}"));
    }
    // Factory placeholders (`%FLStudioFactoryData%`...) become real paths: the plugin opens files directly.
    let path = resolve_sample(st, ch.sample_path.as_deref().unwrap_or(""));
    let path = path.as_str();
    for (id, v) in channel_params(ch, || sample_frames(st, path)) {
        params.push(format!("\"{id}\":{v}"));
    }
    // The persisted fields are JSON strings holding JSON. The file's own precomputed values travel whole: Lemon Sampler
    // plays them while its knobs stand where they put them (values beyond a knob's range, start and length doubles).
    let inner = json_string(path);
    let settings = json_string(&lemon_sampler::params::fx_text(&ch.sound.fx));
    let state = format!(
        "{{\"version\":\"0.0.1\",\"params\":{{{}}},\"fields\":{{\"sample-path\":{},\"file-settings\":{}}}}}",
        params.join(","),
        json_string(&inner),
        json_string(&settings)
    );
    let mut blob = (state.len() as u64).to_le_bytes().to_vec();
    blob.extend_from_slice(state.as_bytes());
    blob
}

/// Writes Lemon Sampler's settings from its saved `state` into its channel, the inverse of [`sampler_state`]: the five
/// envelope records with their LFOs, the channel filter, the declick mode, the sampler flags, the sample's start,
/// length, loop points, start offset, loop options and precomputed effects, and the root note page (spec:
/// plugins/lemon-sampler.md §7). A value whose knob still stands where the channel's value puts it keeps the channel's
/// value, so an untouched setting is saved as the file had it. The stretch settings follow the editor's edits as they
/// happen (`params_tick`).
pub fn store_sampler(st: &crate::settings_file::SettingsStore, ch: &mut os_model::Channel, state: &[u8]) {
    use lemon_sampler::params as sp;
    let (_, json) = state_json(state);
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(json) else { return };
    let Some(params) = v.get("params").and_then(|p| p.as_object()) else { return };
    let f = |id: &str| params.get(id)?.get("f32")?.as_f64().map(|x| x as f32);
    let i = |id: &str| params.get(id)?.get("i32")?.as_i64().map(|x| x as i32);
    let b = |id: &str| params.get(id)?.get("bool")?.as_bool();
    // The channel's value while the knob stands where it puts it, else the knob's.
    let keep = |cur: i32, knob: Option<f32>, to_knob: &dyn Fn(i32) -> f32, from_knob: &dyn Fn(f32) -> i32| match knob {
        Some(k) if to_knob(cur) != k => from_knob(k),
        _ => cur,
    };
    let time_knob = |c: i32| c.max(0) as f32 / 65536.0;
    let field = |k: f32| sp::time_field(k);
    let unit_knob = |c: i32| c.clamp(-128, 128) as f32 / 128.0;
    let units = |k: f32| (k * 128.0).round() as i32;
    let sus_knob = |c: i32| c.clamp(0, 128) as f32 / 128.0;
    for (k, (e, pre)) in ch.envelopes.iter_mut().zip(ENV_PREFIXES).enumerate() {
        let id = |s: &str| format!("{pre}_{s}");
        // Amounts: -128..128, the pitch record's in cents.
        let scale = amount_scale(k);
        let amt_knob = |c: i32| c.clamp(-scale, scale) as f32 / scale as f32;
        let amt_units = |k: f32| (k * scale as f32).round() as i32;
        e.enabled = b(&id("on")).unwrap_or(e.enabled);
        for (val, s) in [(&mut e.delay, "delay"), (&mut e.attack, "att"), (&mut e.hold, "hold"), (&mut e.decay, "dec"), (&mut e.release, "rel")] {
            *val = keep(*val, f(&id(s)), &time_knob, &field);
        }
        for (val, s) in [(&mut e.lfo_delay, "lfo_delay"), (&mut e.lfo_attack, "lfo_att"), (&mut e.lfo_speed, "lfo_speed")] {
            *val = keep(*val, f(&id(s)), &time_knob, &field);
        }
        e.sustain = keep(e.sustain, f(&id("sus")), &sus_knob, &units);
        for (val, s) in [(&mut e.attack_tension, "att_t"), (&mut e.decay_tension, "dec_t"), (&mut e.release_tension, "rel_t")] {
            *val = keep(*val, f(&id(s)), &unit_knob, &units);
        }
        for (val, s) in [(&mut e.amount, "amt"), (&mut e.lfo_amount, "lfo_amt")] {
            *val = keep(*val, f(&id(s)), &amt_knob, &amt_units);
        }
        if let Some(shape) = i(&id("lfo_shape")).filter(|&s| s != e.lfo_shape.clamp(0, 2)) {
            e.lfo_shape = shape;
        }
        for (bit, s) in ENV_FLAGS {
            if let Some(on) = b(&id(s)) {
                e.flags = if on { e.flags | bit } else { e.flags & !bit };
            }
        }
    }
    let s = &mut ch.sound;
    if let Some(formant) = f("ts_formant").filter(|v| v.is_finite()) {
        s.stretch_formant = (formant.clamp(-12., 12.) * 100.).round() as i16;
    }
    let filter_knob = |c: i32| c.clamp(0, 256) as f32 / 256.0;
    let filter_units = |k: f32| (k * 256.0).round() as i32;
    s.cutoff = keep(s.cutoff, f("f_cut"), &filter_knob, &filter_units);
    s.resonance = keep(s.resonance, f("f_res"), &filter_knob, &filter_units);
    if let Some(t) = i("f_type").filter(|&t| t != s.filter_type.clamp(0, 7)) {
        s.filter_type = t;
    }
    // Mode 6 plays (and is shown) as mode 0: it stays 6 until another mode is picked.
    if let Some(d) = i("declick").filter(|&d| d != if s.declick <= 5 { i32::from(s.declick) } else { 0 }) {
        s.declick = d.clamp(0, 5) as u8;
    }
    // A channel without sampler flags has those of FL's new channel (Load regions, Use loop points); it gets the
    // event when one of them changes.
    let flags = s.sampler_flags.unwrap_or(os_model::ChannelSound::DEFAULT_FLAGS);
    let mut new = flags;
    for (bit, id) in SAMPLER_FLAGS {
        if let Some(on) = b(id) {
            new = if on { new | bit } else { new & !bit };
        }
    }
    if new != flags || s.sampler_flags.is_some() {
        s.sampler_flags = Some(new);
    }
    if let Some(k) = f("start_offset").filter(|&k| k != s.start_offset().clamp(0.0, 1.0) as f32) {
        s.start_offset_bits = f64::from(k).to_bits();
    }
    // Loop points: frames of the file, the knobs fractions of it (the file is read only when they matter).
    let (ls, le) = (f("loop_start").unwrap_or(0.0), f("loop_end").unwrap_or(1.0));
    if s.loop_points.is_some() || ls > 0.0 || le < 1.0 {
        let path = v.get("fields").and_then(|x| x.get("sample-path")).and_then(|x| x.as_str());
        let path = path.and_then(|p| serde_json::from_str::<String>(p).ok()).unwrap_or_default();
        if let Some(n) = sample_frames(st, &path).filter(|&n| (ls, le) != loop_knobs(s.loop_points, n)) {
            s.loop_points = Some([loop_frame(ls, n), loop_frame(le, n)]);
        }
    }
    let mut k = sp::SamplerParams::default().fx_knobs();
    let knob = |id: &str, v: &mut f32| *v = f(id).unwrap_or(*v);
    let switch = |id: &str, v: &mut bool| *v = b(id).unwrap_or(*v);
    knob("fx_start", &mut k.start);
    knob("fx_length", &mut k.length);
    knob("fx_in", &mut k.fade_in);
    knob("fx_out", &mut k.fade_out);
    knob("fx_crossfade", &mut k.crossfade);
    knob("fx_trim", &mut k.trim);
    knob("fx_boost", &mut k.boost);
    knob("fx_eq", &mut k.eq);
    knob("fx_rm_mix", &mut k.ring_mix);
    knob("fx_rm_freq", &mut k.ring_freq);
    knob("fx_cut", &mut k.cutoff);
    knob("fx_res", &mut k.resonance);
    knob("fx_reverb", &mut k.reverb);
    knob("fx_sdelay", &mut k.stereo_delay);
    knob("fx_pogo", &mut k.pogo);
    switch("fx_dc", &mut k.remove_dc);
    switch("fx_normalize", &mut k.normalize);
    switch("fx_polarity", &mut k.polarity);
    switch("fx_reverse", &mut k.reverse);
    switch("fx_fade_stereo", &mut k.fade_stereo);
    switch("fx_swap", &mut k.swap);
    switch("fx_clip", &mut k.clip);
    switch("loop_pingpong", &mut k.ping_pong);
    switch("fx_loop_follows", &mut k.loop_follows);
    k.reverb_type = i("fx_reverb_type").unwrap_or(k.reverb_type);
    s.fx = sp::fx_from_knobs(&k, Some(&s.fx));
    // The root note page.
    let m = &mut ch.misc;
    if let Some(r) = i("root").filter(|&r| r != i32::from(m.root).clamp(0, sp::KEY_MAX)) {
        m.root = r.clamp(0, 127) as u8;
    }
    if let Some(x) = i("fine").filter(|&x| x != m.fine.clamp(-100, 100)) {
        m.fine = x;
    }
    m.main_pitch = b("main_pitch").unwrap_or(m.main_pitch);
    m.add_key = b("add_key").unwrap_or(m.add_key);
    for (k, id) in ["zone_lo", "zone_hi"].into_iter().enumerate() {
        if let Some(z) = i(id).filter(|&z| z != m.key_range[k].clamp(0, sp::KEY_MAX)) {
            m.key_range[k] = zone_units(z);
        }
    }
}

/// The five envelope records' parameter prefixes in Lemon Sampler, in the model's order.
const ENV_PREFIXES: [&str; 5] = ["envpan", "envvol", "envmodx", "envmody", "envpitch"];
/// Envelope record flags and their switches: 1 = envelope times follow the tempo, 2 = LFO times follow the tempo,
/// 0x20 = global LFO (spec: audio/envelopes-and-lfos.md).
const ENV_FLAGS: [(i32, &str); 3] = [(1, "tempo"), (2, "lfo_tempo"), (0x20, "lfo_global")];
/// Sampler flags (event 143) and their switches (spec: flp/events/channels.md "Sampler flags").
const SAMPLER_FLAGS: [(u32, &str); 5] = [
    (os_model::ChannelSound::RESAMPLE, "resample"),
    (os_model::ChannelSound::LOAD_REGIONS, "load_regions"),
    (os_model::ChannelSound::LOAD_SLICES, "load_slices"),
    (os_model::ChannelSound::USE_LOOP, "loop_use"),
    (os_model::ChannelSound::KEEP_ON_DISK, "keep_disk"),
];

/// Units of envelope record `k`'s amounts at full scale: 128, the pitch record's 2400 cents (spec:
/// audio/envelopes-and-lfos.md).
fn amount_scale(k: usize) -> i32 {
    if k == os_model::Envelope::PITCH { 2400 } else { 128 }
}

/// The stored key zone end for Lemon Sampler's key: its highest key is FL's "no zone" 256.
fn zone_units(key: i32) -> i32 {
    if key >= lemon_sampler::params::KEY_MAX { 256 } else { key.max(0) }
}

/// Frames of the sample file at `path` (placeholders resolved), when it can be read.
fn sample_frames(st: &crate::settings_file::SettingsStore, path: &str) -> Option<u64> {
    let path = resolve_sample(st, path);
    if path.is_empty() {
        return None;
    }
    let s = os_engine::sample::load_shared(std::path::Path::new(&path)).ok()?;
    Some(s.frames() as u64).filter(|&n| n > 0)
}

/// Lemon Sampler's loop start / end knobs for stored loop points (frames) of a sample of `n` frames: fractions of its
/// last frame's index, where FL's END knob stops; -1, `i64::MAX` and points past it are the sample's ends.
fn loop_knobs(points: Option<[i64; 2]>, n: u64) -> (f32, f32) {
    let last = n.saturating_sub(1);
    let Some([s, e]) = points.filter(|_| last > 0) else { return (0.0, 1.0) };
    let share = |v: i64| (v as f64 / last as f64).clamp(0.0, 1.0) as f32;
    (if s < 0 { 0.0 } else { share(s) }, if e < 0 || e as u64 >= last { 1.0 } else { share(e) })
}

/// The stored frame of loop knob position `k` for a sample of `n` frames (the inverse of [`loop_knobs`]).
fn loop_frame(k: f32, n: u64) -> i64 {
    (f64::from(k.clamp(0.0, 1.0)) * n.saturating_sub(1) as f64).round() as i64
}

/// Lemon Sampler's parameters for what a channel stores outside its sound settings: the root note page (root note,
/// fine tune, main pitch, add to key, key zone), the start offset, the sampler flags' switches and the loop points
/// (`frames` gives the sample's length; it is read only for loop points).
fn channel_params(ch: &os_model::Channel, frames: impl FnOnce() -> Option<u64>) -> Vec<(&'static str, serde_json::Value)> {
    use lemon_sampler::params::KEY_MAX;
    use serde_json::json;
    let (m, s) = (&ch.misc, &ch.sound);
    let mut out = vec![
        ("root", json!({ "i32": i32::from(m.root).clamp(0, KEY_MAX) })),
        ("fine", json!({ "i32": m.fine.clamp(-100, 100) })),
        ("main_pitch", json!({ "bool": m.main_pitch })),
        ("add_key", json!({ "bool": m.add_key })),
        ("zone_lo", json!({ "i32": m.key_range[0].clamp(0, KEY_MAX) })),
        ("zone_hi", json!({ "i32": m.key_range[1].clamp(0, KEY_MAX) })),
        ("start_offset", json!({ "f32": s.start_offset().clamp(0.0, 1.0) as f32 })),
    ];
    let flags = s.sampler_flags.unwrap_or(os_model::ChannelSound::DEFAULT_FLAGS);
    // "Use loop points" only when the file has the flags (`sample_params`).
    out.extend(SAMPLER_FLAGS.iter().filter(|(_, id)| *id != "loop_use").map(|&(bit, id)| (id, json!({ "bool": flags & bit != 0 }))));
    if s.loop_points.is_some() {
        if let Some(n) = frames() {
            let (ls, le) = loop_knobs(s.loop_points, n);
            out.push(("loop_start", json!({ "f32": ls })));
            out.push(("loop_end", json!({ "f32": le })));
        }
    }
    out
}

/// Lemon Sampler's parameters for what loading a sample may read into its channel (`rack::read_tags`): the root note,
/// the stretch settings and Keep on disk (`keep_on_disk::keep_long`).
pub fn tag_params(ch: &os_model::Channel) -> Vec<(&'static str, serde_json::Value)> {
    let root = i32::from(ch.misc.root).clamp(0, lemon_sampler::params::KEY_MAX);
    let mut set = vec![("root", serde_json::json!({ "i32": root }))];
    set.extend(stretch_params(&ch.sound));
    let flags = ch.sound.sampler_flags.unwrap_or(os_model::ChannelSound::DEFAULT_FLAGS);
    set.push(("keep_disk", serde_json::json!({ "bool": flags & os_model::ChannelSound::KEEP_ON_DISK != 0 })));
    set
}

/// Whether the linked samplers hold the audio they play `project` with. Their file processing depends on the song
/// tempo even while the transport is stopped: ask before a fresh pass starts (what is missing is being made then).
pub fn prepare_sampler_playback(st: &crate::settings_file::SettingsStore, project: &os_model::Project) -> bool {
    let paths: Vec<_> = project.channels.iter()
        .filter_map(|channel| channel.sample_path.as_deref().map(|path| resolve_sample(st, path)))
        .collect();
    lemon_sampler::playback::prepare(project.tick_tempo(project.tempo.unwrap_or(130.0)), &paths)
}

/// Writes an edit of one of Lemon Sampler's root note page parameters (`name`, at normalized value `norm`) into the
/// channel's settings, so playback follows it (the engine applies the main pitch). False for other parameters.
pub fn misc_param(name: &str, norm: f64, misc: &mut os_model::ChannelMisc) -> bool {
    use lemon_sampler::params::KEY_MAX;
    let key = || (norm.clamp(0.0, 1.0) * f64::from(KEY_MAX)).round() as i32;
    match name {
        "Root note" => misc.root = key().min(127) as u8,
        "Fine tuning" => misc.fine = (norm.clamp(0.0, 1.0) * 200.0 - 100.0).round() as i32,
        "Affected by the main pitch" => misc.main_pitch = norm >= 0.5,
        "Add root note to key" => misc.add_key = norm >= 0.5,
        "Zone low key" => misc.key_range[0] = zone_units(key()),
        "Zone high key" => misc.key_range[1] = zone_units(key()),
        _ => return false,
    }
    true
}

/// A project sample path as a file path (placeholders resolved against the factory content folder, `crate::factory_folder`;
/// parts matched ignoring case where the path as written is not found; else unchanged).
pub fn resolve_sample(st: &crate::settings_file::SettingsStore, path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    os_engine::SampleLibrary::new(crate::factory_folder::dir(st))
        .resolve(path)
        .map_or_else(|| path.to_string(), |p| p.to_string_lossy().into_owned())
}

fn json_string(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Lemon Sampler's MUL knob position of a stretch multiplier (25 %..400 %, doubling every quarter).
fn stretch_mul_norm(m: f64) -> f32 {
    ((m.log2() + 2.0) / 4.0).clamp(0.0, 1.0) as f32
}

/// Lemon Sampler's time-stretch parameters for a channel's stretch settings: method, MUL, PITCH and TIME (spec:
/// audio/time-stretch.md "Fields", plugins/lemon-sampler.md §5.6).
fn stretch_params(sound: &os_model::ChannelSound) -> [(&'static str, serde_json::Value); 4] {
    use lemon_sampler::params as sp;
    let steps = sound.stretch_time().map_or(0.0, |beats| beats * 4.0);
    [
        ("ts_mode", serde_json::json!({ "i32": sp::stretch_index(sound.stretch_mode()) })),
        ("ts_mul", serde_json::json!({ "f32": stretch_mul_norm(sound.stretch_multiplier()) })),
        ("ts_pitch", serde_json::json!({ "f32": ((sound.stretch_cents() + 1200.0) / 2400.0).clamp(0.0, 1.0) as f32 })),
        ("ts_time", serde_json::json!({ "f32": sp::time_norm(steps) })),
    ]
}

/// Lemon Sampler's parameters for a channel's sample settings: start and length, the precomputed effects and the loop
/// options (spec: audio/precomputed-effects.md "Settings"), the channel filter (audio/channel-filter.md: knob
/// positions = stored / 256) and the declick mode (audio/declick.md). "Use loop points" only when the file has the
/// sampler flags (value 8), or off on an audio clip channel (`clip`) without them: FL's clips never loop.
fn sample_params(sound: &os_model::ChannelSound, clip: bool) -> Vec<(&'static str, serde_json::Value)> {
    use lemon_sampler::params::{unit, Unit};
    use os_model::SampleFx;
    use serde_json::json;
    let fx = &sound.fx;
    let f = |v: f32| json!({ "f32": v });
    let b = |v: bool| json!({ "bool": v });
    let knob = |u: &Unit, v: u32| f(u.knob(v));
    let flag = |bit: u16| b(fx.flags & bit != 0);
    let mut out = vec![
        ("fx_start", f(fx.start().clamp(0.0, 1.0) as f32)),
        ("fx_length", f(fx.length().clamp(0.0, 1.0) as f32)),
        ("fx_in", knob(&unit::FADE, fx.fade_in.into())),
        ("fx_out", knob(&unit::FADE, fx.fade_out.into())),
        ("fx_crossfade", knob(&unit::CROSSFADE, fx.crossfade)),
        ("fx_trim", knob(&unit::TRIM, fx.trim)),
        ("fx_boost", knob(&unit::BOOST, fx.boost.into())),
        ("fx_eq", knob(&unit::FEEDBACK, fx.feedback.into())),
        ("fx_rm_mix", knob(&unit::RING_MIX, fx.ring_mix.into())),
        ("fx_rm_freq", knob(&unit::RING_FREQ, fx.ring_freq.into())),
        ("fx_cut", knob(&unit::CUTOFF, fx.cutoff.into())),
        ("fx_res", knob(&unit::RESONANCE, fx.resonance.into())),
        ("fx_reverb", knob(&unit::REVERB, fx.reverb.into())),
        ("fx_reverb_type", json!({ "i32": i32::from(fx.reverb_type.min(1)) })),
        ("fx_sdelay", knob(&unit::STEREO_DELAY, fx.stereo_delay.into())),
        ("fx_pogo", knob(&unit::POGO, fx.pogo.into())),
        ("fx_dc", b(fx.remove_dc)),
        ("fx_normalize", b(fx.normalize)),
        ("fx_polarity", b(fx.polarity)),
        ("fx_reverse", flag(SampleFx::REVERSE)),
        ("fx_fade_stereo", flag(SampleFx::FADE_STEREO)),
        ("fx_swap", flag(SampleFx::SWAP)),
        ("fx_clip", flag(SampleFx::CLIP)),
        ("loop_pingpong", b(fx.ping_pong)),
        ("fx_loop_follows", b(fx.loop_follows_reverse)),
        ("f_cut", f(sound.cutoff.clamp(0, 256) as f32 / 256.0)),
        ("f_res", f(sound.resonance.clamp(0, 256) as f32 / 256.0)),
        ("f_type", json!({ "i32": sound.filter_type.clamp(0, 7) })),
        // Lemon Sampler's list holds modes 0 to 5: mode 6 (valid only as stored data) plays as mode 0 (Lemon Studio).
        ("declick", json!({ "i32": if sound.declick <= 5 { i32::from(sound.declick) } else { 0 } })),
    ];
    match sound.sampler_flags {
        Some(flags) => out.push(("loop_use", b(flags & os_model::ChannelSound::USE_LOOP != 0))),
        None if clip => out.push(("loop_use", b(false))),
        None => {}
    }
    out
}

/// Writes an edit of one of Lemon Sampler's time-stretch parameters (`name`, at normalized value `norm`) into a
/// channel's stretch settings (event 215 ints 24..27, the inverse of `stretch_params`). False for other parameters.
pub fn stretch_param(name: &str, norm: f64, stretch: &mut [u32; 4]) -> bool {
    use lemon_sampler::params as sp;
    let v = norm.clamp(0.0, 1.0) as f32;
    match name {
        "Time stretch (time)" => {
            let units = sp::time_file(sp::time_steps(v));
            stretch[0] = if units >= 1.0 { units.to_bits() } else { 0 };
        }
        "Pitch shift" => stretch[1] = sp::ts_cents(v) as i32 as u32,
        "Time stretch (multiplicator)" => stretch[2] = (sp::mul_of(v).log2() * 10000.0).round() as i32 as u32,
        "Stretching method" => {
            let last = sp::STRETCH_FILE.len() - 1;
            let i = ((f64::from(v) * last as f64).round() as usize).min(last);
            stretch[3] = sp::STRETCH_FILE[i] as u32;
        }
        _ => return false,
    }
    true
}

/// `blob` (a Lemon Sampler state) with parameters set to the given JSON values.
pub fn with_params(blob: &[u8], set: &[(&str, serde_json::Value)]) -> Option<Vec<u8>> {
    let (prefixed, json) = state_json(blob);
    let mut v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let params = v.get_mut("params")?.as_object_mut()?;
    for (k, val) in set {
        params.insert((*k).to_string(), val.clone());
    }
    let out = serde_json::to_vec(&v).ok()?;
    let mut b = if prefixed { (out.len() as u64).to_le_bytes().to_vec() } else { Vec::new() };
    b.extend_from_slice(&out);
    Some(b)
}

/// `blob` (a Lemon Sampler state) with its `sample-path` field replaced by `path`.
pub fn with_sample_path(blob: &[u8], path: &str) -> Option<Vec<u8>> {
    let (prefixed, json) = state_json(blob);
    let mut v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let inner = serde_json::to_string(path).ok()?;
    v.get_mut("fields")?.as_object_mut()?.insert("sample-path".into(), serde_json::Value::String(inner));
    let out = serde_json::to_vec(&v).ok()?;
    let mut b = if prefixed { (out.len() as u64).to_le_bytes().to_vec() } else { Vec::new() };
    b.extend_from_slice(&out);
    Some(b)
}

pub use os_hostlink::state::json as state_json;

/// `blob` (an ML Chop state) starting over with sample `path`: its slices and their settings belong to the old one.
pub fn with_chop_sample(st: &crate::settings_file::SettingsStore, blob: &[u8], path: &str) -> Option<Vec<u8>> {
    use lemon_chop::params::{Document, GLOBAL, defs};
    let bytes = with_sample_path(blob, &resolve_sample(st, path))?;
    let mut state: serde_json::Value = serde_json::from_slice(bytes.get(8..)?).ok()?;
    let previous = state["fields"]["chop-document"].as_str().and_then(|s| serde_json::from_str::<Document>(s).ok()).unwrap_or_default();
    let doc = Document { path: resolve_sample(st, path), slab: previous.slab, glide_trigger: previous.glide_trigger, ..Default::default() };
    state["fields"]["chop-document"] = serde_json::json!(serde_json::to_string(&doc).ok()?);
    for def in defs().into_iter().skip(GLOBAL) {
        state["params"][&def.id] = serde_json::json!({"f32": def.default});
    }
    let bytes = serde_json::to_vec(&state).ok()?;
    let mut out = (bytes.len() as u64).to_le_bytes().to_vec();
    out.extend(bytes);
    Some(out)
}

/// The `sample-path` field of a Lemon Sampler (or Lemon Trio) state blob.
pub fn sample_path_of(blob: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(state_json(blob).1).ok()?;
    let field = v.get("fields")?.get("sample-path")?.as_str()?;
    serde_json::from_str::<String>(field).ok()
}

/// Opens the bundled Lemon Sampler in a real plugin window, clicks through the strip and captures the window
/// (`OS_SHOT_DIR=<dir> OS_CLAP=<Lemon Sampler.clap> cargo test -p os-session plugin_window_shots -- --ignored`).

#[cfg(test)]
mod slot_tests {
    use super::*;

    /// A state's length prefix is told by its value: one whose low byte is `{` (a 0x7B-byte JSON) still counts, and a
    /// bare JSON state is read whole.
    #[test]
    fn a_state_prefix_is_told_by_its_length() {
        let with = |path: &str| format!(r#"{{"fields":{{"sample-path":"\"{path}\""}}}}"#);
        let path = "a".repeat(0x7B - with("").len());
        let json = with(&path);
        assert_eq!(json.len(), 0x7B);
        let mut blob = (json.len() as u64).to_le_bytes().to_vec();
        blob.extend_from_slice(json.as_bytes());
        assert_eq!(blob[0], b'{');
        assert_eq!(state_json(&blob), (true, json.as_bytes()));
        assert_eq!(sample_path_of(&blob), Some(path.clone()));
        assert_eq!(state_json(json.as_bytes()), (false, json.as_bytes()));
        assert_eq!(sample_path_of(json.as_bytes()), Some(path));
    }

    /// An instance whose holds are short is taken at once, or skipped; those with long holds wait, all of them together
    /// no longer than the budget: a project with many instances keeps its frame rate during playback.
    #[test]
    fn the_ui_waits_little_for_many_instances() {
        let meter = os_host::Meter::default();
        // Mid-block: just processed a while ago, not yet idle.
        meter.add(Duration::ZERO);
        std::thread::sleep(Duration::from_millis(2));
        let fast = std::sync::Mutex::new(());
        let t0 = Instant::now();
        assert!(lock_for_tick(&fast, Some(&meter)).is_some(), "short holds: taken at once");
        assert!(t0.elapsed() < Duration::from_millis(2));
        meter.note_hold(Duration::from_millis(3));
        assert!(meter.holds_long());
        let t0 = Instant::now();
        for _ in 0..30 {
            assert!(lock_for_tick(&fast, Some(&meter)).is_none(), "not between blocks");
        }
        assert!(t0.elapsed() < Duration::from_millis(16), "{:?}: the budget, not 30 waits", t0.elapsed());
    }

    /// A long hold is remembered for a while, then fades.
    #[test]
    fn a_long_hold_fades() {
        let m = os_host::Meter::default();
        assert!(!m.holds_long());
        m.note_hold(Duration::from_millis(2));
        for _ in 0..100 {
            m.note_hold(Duration::from_micros(50));
        }
        assert!(m.holds_long(), "still slow");
        for _ in 0..400 {
            m.note_hold(Duration::from_micros(50));
        }
        assert!(!m.holds_long(), "faded");
    }

    /// A UI call holding a plugin 3 ms every 40 ms beside an audio thread that processes it every 5.33 ms (256 frames at
    /// 48 kHz) and gives up after waiting 2 ms, as the engine does: taken at any moment it makes the plugin late now and
    /// then; taken between two blocks (`lock_between_blocks`), never. Timing on the real clock for 3 s per way:
    /// `cargo test -p os-session --lib long_ui_calls_between_blocks -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn long_ui_calls_between_blocks_make_no_plugin_late() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        use std::sync::{Arc, Mutex};
        fn run(between: bool) -> u32 {
            let plugin = Arc::new(Mutex::new(()));
            let meter = Arc::new(os_host::Meter::default());
            let (late, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
            let audio = {
                let (plugin, meter, late, stop) = (plugin.clone(), meter.clone(), late.clone(), stop.clone());
                std::thread::spawn(move || {
                    let (period, start) = (Duration::from_micros(5333), Instant::now());
                    for n in 1u32.. {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        let waited = Instant::now();
                        let got = loop {
                            match plugin.try_lock() {
                                Ok(g) => break Some(g),
                                Err(_) if waited.elapsed() >= Duration::from_millis(2) => break None,
                                Err(_) => std::thread::yield_now(),
                            }
                        };
                        match got {
                            Some(_g) => {
                                let t0 = Instant::now();
                                while t0.elapsed() < Duration::from_micros(800) {
                                    std::hint::spin_loop();
                                }
                                meter.add(t0.elapsed());
                            }
                            None => {
                                late.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        let next = start + period * n;
                        if let Some(d) = next.checked_duration_since(Instant::now()) {
                            std::thread::sleep(d);
                        }
                    }
                })
            };
            // Playing already: before its first block nothing processes the instance (`since_processed` is `None`).
            while meter.since_processed().is_none() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_secs(3) {
                let g = if between { lock_between_blocks(&plugin, Some(&meter), STATE_WAIT) } else { plugin.lock().ok() };
                if let Some(_g) = g {
                    std::thread::sleep(Duration::from_millis(3));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            stop.store(true, Ordering::Relaxed);
            audio.join().unwrap();
            late.load(Ordering::Relaxed)
        }
        let (any, between) = (run(false), run(true));
        println!("late blocks in 3 s: {any} with the lock taken at any moment, {between} between blocks");
        assert!(any > 0, "the plain lock makes it late (else the test shows nothing)");
        assert_eq!(between, 0);
    }
}

#[cfg(test)]
mod state_order_tests {
    use super::*;
    use crate::order_probe::{self, Log};
    use os_host::{Format, Kind};

    fn probes(format: Format, log: &Log) -> Plugins {
        let mut pl = Plugins::default();
        pl.available = vec![order_probe::available("Probe Synth", format, Kind::Instrument, log)];
        pl.effects = vec![order_probe::available("Probe Fx", format, Kind::Effect, log)];
        pl.rate = 48000;
        pl
    }

    fn take(log: &Log) -> Vec<String> {
        std::mem::take(&mut *log.lock().unwrap())
    }

    /// Every way an instance is started from a saved state (a channel's plugin, a mixer slot's, a container's members;
    /// project open, FLP import, undo and presets all come through these) gives the plugin its sample rate, block size
    /// and activation before the state, in every format: a plugin that works its state out at the rate it was given
    /// must not get the state first (issue #458).
    #[test]
    fn saved_states_reach_plugins_after_activation() {
        for format in [Format::Clap, Format::Vst3, Format::Vst2] {
            let log = Log::default();
            let mut pl = probes(format, &log);
            let st = [9u8, 9, 9];
            pl.create_with(0, 0, Some(&st)).unwrap();
            assert_eq!(take(&log), ["activate 48000", "state"], "{format:?} channel");
            assert_eq!(pl.state(0), Some(st.to_vec()), "{format:?}: the channel's instance holds its state");
            pl.create_effect(2, 1, 0, Some(&st)).unwrap();
            assert_eq!(take(&log), ["activate 48000", "state"], "{format:?} mixer slot");
            assert_eq!(pl.state(fx_key(2, 1)), Some(st.to_vec()));
            pl.instantiate(0, Some(&st)).unwrap();
            assert_eq!(take(&log), ["activate 48000", "state"], "{format:?} container instrument");
            pl.instantiate_effect(0, Some(&st)).unwrap();
            assert_eq!(take(&log), ["activate 48000", "state"], "{format:?} container effect");
            // Without a state: activation only.
            pl.create_with(1, 0, None).unwrap();
            assert_eq!(take(&log), ["activate 48000"]);
        }
    }
}
