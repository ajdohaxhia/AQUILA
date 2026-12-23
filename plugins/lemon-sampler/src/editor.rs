// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The plugin editor: a child of the host's window (Win32, X11 on Linux, an NSView on macOS) that paints `view` with
//! the os-ui canvas, and the editor logic (platform independent): knob drags with the cursor held in place, wheel and
//! reset gestures, menus, the keyboard and waveform. Values the editor sets show at once (an overlay over the host's
//! parameter values until the host confirms them), so nothing waits for the host's next flush.
//!
// spec: plugins/lemon-sampler.md (§2 menus, §2.3 waveform, §3.1 keyboard, §4 interaction), plugins/host-link.md,
// spec: plugins/plugin-formats.md (editors)

use std::any::Any;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nih_plug::prelude::*;
use os_ui::kit::menu::{Mark, MenuItem, MenuStyle};
use os_ui::Rect;

use crate::params::{self, SamplerParams};
use crate::stream::{Played, Summary};
use crate::view::{self, Frames, Hit, Model, SampleView, Target, ViewState, Wave};
use crate::Shared;

// Select at paint/menu-open time so an already open sampler follows later host theme changes.
fn menu_palette(host: &os_theme::Palette) -> os_theme::Palette {
    if matches!(host.stock_editor_theme(), os_theme::StockEditorTheme::Original)
        && host.menu_pop.hsl().2 > 0.5
    {
        host.clone()
    } else {
        // Dedicated stock-editor looks already recolor the authored menu at presentation.
        os_plugkit::palette()
    }
}

pub struct SamplerEditor {
    pub params: Arc<SamplerParams>,
    pub shared: Arc<Shared>,
    /// DPI scale as f32 bits.
    pub scale: AtomicU32,
    /// The open editor window (0 = closed): parameter changes post a repaint to it.
    #[cfg_attr(not(windows), allow(dead_code))]
    hwnd: Arc<AtomicIsize>,
    /// Linux and macOS: the open editor's thread waker, for the same.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    slot: os_plugkit::gui::Slot,
}

impl SamplerEditor {
    pub fn new(params: Arc<SamplerParams>, shared: Arc<Shared>) -> Self {
        SamplerEditor {
            params,
            shared,
            scale: AtomicU32::new(1f32.to_bits()),
            hwnd: Arc::new(AtomicIsize::new(0)),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            slot: Default::default(),
        }
    }

    fn notify(&self) {
        #[cfg(windows)]
        win32::post_changed(self.hwnd.load(Ordering::Acquire));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        os_plugkit::gui::notify(&self.slot);
    }
}

impl Editor for SamplerEditor {
    fn spawn(&self, parent: ParentWindowHandle, context: Arc<dyn GuiContext>) -> Box<dyn Any + Send> {
        let scale = f32::from_bits(self.scale.load(Ordering::Relaxed));
        let handle = match &parent {
            ParentWindowHandle::Win32Hwnd(hwnd) => *hwnd as usize,
            ParentWindowHandle::X11Window(window) => *window as usize,
            ParentWindowHandle::AppKitNsView(view) => *view as usize,
            #[allow(unreachable_patterns)]
            _ => 0,
        };
        self.shared.editor_parent.store(handle, Ordering::Relaxed);
        match parent {
            #[cfg(windows)]
            ParentWindowHandle::Win32Hwnd(hwnd) => {
                Box::new(win32::open(hwnd, scale, self.params.clone(), self.shared.clone(), context, self.hwnd.clone()))
            }
            #[cfg(target_os = "linux")]
            ParentWindowHandle::X11Window(window) => Box::new(gui::open(window, scale, self.params.clone(), self.shared.clone(), context, &self.slot)),
            // macOS hosts set no scale (sizes are points): the editor paints at its window's backing scale.
            #[cfg(target_os = "macos")]
            ParentWindowHandle::AppKitNsView(view) => {
                let scale = os_plugkit::gui::backing_scale(view as usize);
                Box::new(gui::open(view as usize, scale, self.params.clone(), self.shared.clone(), context, &self.slot))
            }
            // Elsewhere no editor opens yet.
            _ => {
                let _ = (context, scale);
                Box::new(())
            }
        }
    }

    fn size(&self) -> (u32, u32) {
        (view::EDITOR_W, view::EDITOR_H)
    }

    fn set_scale_factor(&self, factor: f32) -> bool {
        self.scale.store(factor.to_bits(), Ordering::Relaxed);
        true
    }

    fn param_value_changed(&self, _id: &str, _normalized_value: f32) {
        self.notify();
    }
    fn param_modulation_changed(&self, _id: &str, _modulation_offset: f32) {
        self.notify();
    }
    fn param_values_changed(&self) {
        self.notify();
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Parameter access

/// Parameter values by id for the view, with the editor's own not-yet-confirmed edits on top.
pub struct Vals {
    pub ptrs: HashMap<String, ParamPtr>,
    overlay: HashMap<String, (f32, Instant)>,
}

impl Vals {
    pub fn new(params: &SamplerParams) -> Self {
        Vals { ptrs: params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect(), overlay: HashMap::new() }
    }

    /// The host's value.
    pub fn actual(&self, id: &str) -> f32 {
        // SAFETY: the pointers come from the params object, which outlives the editor.
        self.ptrs.get(id).map_or(0.0, |p| params::live_of(*p))
    }

    fn put(&mut self, id: &str, v: f32) {
        self.overlay.insert(id.to_string(), (v, Instant::now()));
    }

    /// Drops overlay entries the host has confirmed (or ignored for a second). True when one went.
    pub fn expire(&mut self) -> bool {
        let before = self.overlay.len();
        let now = Instant::now();
        let ptrs = &self.ptrs;
        self.overlay.retain(|id, (v, t)| {
            let a = ptrs.get(id).map_or(*v, |p| params::live_of(*p));
            (a - *v).abs() > 1e-6 && now.duration_since(*t) < Duration::from_secs(1)
        });
        before != self.overlay.len()
    }

    pub fn default_norm(&self, id: &str) -> f32 {
        self.ptrs.get(id).map_or(0.0, |p| unsafe { p.default_normalized_value() })
    }

    pub fn plain_to_norm(&self, id: &str, plain: f32) -> f32 {
        self.ptrs.get(id).map_or(0.0, |p| unsafe { p.preview_normalized(plain) })
    }

    pub fn text_of(&self, id: &str, norm: f32) -> String {
        self.ptrs.get(id).map_or_else(String::new, |p| unsafe { p.normalized_value_to_string(norm, true) })
    }

    /// A fingerprint of every value (repaint when it changes).
    pub fn signature(&self) -> u64 {
        let mut h: u64 = 1469598103934665603;
        for p in self.ptrs.values() {
            let v = unsafe { p.unmodulated_normalized_value() }.to_bits();
            h = (h ^ u64::from(v)).wrapping_mul(1099511628211);
        }
        for (v, _) in self.overlay.values() {
            h = (h ^ u64::from(v.to_bits())).wrapping_mul(1099511628211);
        }
        h
    }
}

impl Model for Vals {
    fn norm(&self, id: &str) -> f32 {
        match self.overlay.get(id) {
            Some((v, _)) => *v,
            None => self.actual(id),
        }
    }
    fn plain(&self, id: &str) -> f32 {
        let n = self.norm(id);
        self.ptrs.get(id).map_or(0.0, |p| unsafe { p.preview_plain(n) })
    }
    fn text(&self, id: &str) -> String {
        self.text_of(id, self.norm(id))
    }
}

/// Default values of a fresh Lemon Sampler (offscreen renders, tests).
pub struct Defaults(pub Vals);

impl Defaults {
    pub fn new(params: &SamplerParams) -> Self {
        Defaults(Vals::new(params))
    }
}

impl Model for Defaults {
    fn norm(&self, id: &str) -> f32 {
        self.0.norm(id)
    }
    fn plain(&self, id: &str) -> f32 {
        self.0.plain(id)
    }
    fn text(&self, id: &str) -> String {
        self.0.text(id)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Knob laws (spec §4)

/// Pixels of drag for a knob's whole range.
pub fn knob_px(id: &str) -> f32 {
    match id {
        "start_offset" => 2000.0,
        "loop_start" | "loop_end" => 1600.0,
        "fx_start" | "fx_length" => 1000.0,
        "fx_eq" | "fx_rm_freq" => 128.0,
        "ts_mul" => 400.0,
        "ts_pitch" | "ts_formant" => 640.0,
        "ts_time" => params::TIME_PX,
        "f_cut" | "f_res" => 500.0,
        _ => 256.0,
    }
}

const PITCH_STEPS: [u32; 5] = [1, 5, 10, 50, 100];

fn pitch_norm(cents: f64) -> f32 {
    ((cents + 1200.0) / 2400.0).clamp(0.0, 1.0) as f32
}

/// Fine (Ctrl) slow-down of a knob.
pub fn fine_factor(id: &str) -> f32 {
    if id == "ts_mul" {
        0.01
    } else {
        0.25
    }
}

/// Envelope time knobs (the ones with the Set ▸ steps submenu).
const LFO_BEAT_DENOMINATORS: [u8; 7] = [1, 2, 4, 8, 16, 32, 64];

fn lfo_speed_for_division(denominator: u8) -> f32 {
    // The synced LFO period covers 1/16 to 16 quarter-note beats across the knob.
    1.0 - (64.0 / f32::from(denominator)).log2() / 8.0
}

fn envelope_stage(id: &str) -> Option<(&str, bool)> {
    let (prefix, stage) = id.split_once('_')?;
    if !view::ENV_PREFIX[1..].contains(&prefix) { return None; }
    match stage {
        "att" | "hold" | "delay" => Some((prefix, false)),
        "dec" | "rel" => Some((prefix, true)),
        _ => None,
    }
}

fn is_time_knob(id: &str) -> bool {
    id.starts_with("env") && ["_delay", "_att", "_hold", "_dec", "_rel", "_lfo_delay", "_lfo_att"].iter().any(|s| id.ends_with(s))
}

/// Knob position of an envelope time knob for `secs` seconds (inverse of the envelope time law).
pub fn time_knob_norm(secs: f64, falling: bool) -> f32 {
    let s = if falling { (secs - 0.009).max(0.0) } else { secs.max(0.0) };
    let g100 = 2f64.powf(100.0 / 6553.6);
    let g = s / 0.063922 + g100;
    let field = 6553.6 * g.log2();
    (field / 65536.0).clamp(0.0, 1.0) as f32
}

/// Parses a typed value into a knob position (spec §2.2 "Type in value").
pub fn parse_value(vals: &Vals, id: &str, text: &str) -> Option<f32> {
    let t = text.trim();
    let num: String = t.chars().skip_while(|c| !(c.is_ascii_digit() || *c == '-' || *c == '+' || *c == '.')).take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')).collect();
    let n: f32 = num.parse().ok()?;
    let lower = t.to_ascii_lowercase();
    let suffix = id.split_once('_').map_or(id, |(a, b)| if a.starts_with("env") { b } else { id });
    let v = match suffix {
        "ts_pitch" => (n + 1200.0) / 2400.0,
        "ts_formant" => (n + 12.0) / 24.0,
        "ts_mul" => (((n / 100.0).max(1e-3)).log2() / 4.0) + 0.5,
        "ts_time" => {
            // "bars:steps:ticks" or a number of beats.
            let parts: Vec<&str> = t.split(':').collect();
            let steps = if parts.len() >= 2 {
                let part = |i: usize| parts.get(i).and_then(|p| p.trim().parse::<f64>().ok()).unwrap_or(0.0);
                parts[0].trim().parse::<f64>().ok()? * 16.0 + part(1) + part(2) / 24.0
            } else {
                f64::from(n) * 4.0
            };
            params::time_norm(steps)
        }
        // Loop points are typed in samples (handled by `Logic::typed`, which knows the length).
        "loop_start" | "loop_end" => return None,
        "root" | "zone_lo" | "zone_hi" => return note_from_text(t).map(|k| vals.plain_to_norm(id, k as f32)),
        "fine" => return Some(vals.plain_to_norm(id, n)),
        "fx_sdelay" => {
            let s = if lower.contains("left") { -n } else { n };
            (s / 100.0 + 1.0) / 2.0
        }
        "amt" | "lfo_amt" | "att_t" | "dec_t" | "rel_t" | "fx_eq" | "fx_pogo" => (n / 100.0 + 1.0) / 2.0,
        _ => n / 100.0,
    };
    Some(v.clamp(0.0, 1.0))
}

/// Type-in ties: when the text typed reads as what several values show (`n` = the parser's nearest), the current
/// value stays if it is one of them, else the default if it is; otherwise `n`. A text finer than the shown one
/// ("31.4%" where the box shows whole percents) names `n` itself.
pub fn type_in_tie(vals: &Vals, id: &str, typed: &str, n: f32) -> f32 {
    let shown = vals.text_of(id, n);
    if !reads_as(typed, &shown) {
        return n;
    }
    [vals.norm(id), vals.default_norm(id)].into_iter().find(|&v| vals.text_of(id, v) == shown).unwrap_or(n)
}

/// Whether a typed text reads as `shown`: the same words, or their number without the unit ("31" for "31%").
fn reads_as(typed: &str, shown: &str) -> bool {
    let (t, s) = (typed.trim().to_lowercase(), shown.trim().to_lowercase());
    !t.is_empty() && s.strip_prefix(t.as_str()).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit() || c == '.'))
}

/// "C5" / "c#4" -> key (C5 = 60).
pub fn note_from_text(t: &str) -> Option<i32> {
    let t = t.trim().to_ascii_uppercase();
    let (name, oct) = t.split_at(t.find(|c: char| c.is_ascii_digit() || c == '-')?);
    let idx = params::NOTE_NAMES.iter().position(|n| *n == name)?;
    Some(oct.parse::<i32>().ok()? * 12 + idx as i32)
}

// ---------------------------------------------------------------------------------------------------------------
// Menus

/// What a menu entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Fit(isize),
    None,
    Reset,
    /// Envelope time knob: the stage lasts `n` steps (16ths of a bar) at the host tempo.
    Steps(i32),
    LfoDivision(u8),
    EnvDivision(u8),
    PitchSnap(u32),
    CopyValue,
    PasteValue,
    TypeIn,
    /// TIME knob value in 16ths of a beat (0 = none); -1 = autodetect / project tempo.
    Time(i32),
    /// Choice list entry.
    Choice(i32),
    Reload,
    SaveAs,
    Locate,
    CopyAudio,
    PasteAudio,
    DetectTempo,
    Properties,
    Spectrum,
    Multichannel,
    Zoom(i8),
    Recent(String),
    Browse,
    /// "Create automation clip" (host link).
    Automate,
}

fn source_tempo_code(text:&str)->Option<isize>{
    text.trim().parse::<f64>().ok().filter(|v|v.is_finite() && (20.0..=400.0).contains(v))
        .map(|v|1000000+(v*1000.).round() as isize)
}

/// A menu to show: rows, what each does, submenus by row.
pub struct MenuDef {
    pub items: Vec<MenuItem>,
    pub cmds: Vec<Cmd>,
    pub subs: Vec<(usize, MenuDef)>,
    pub style: MenuStyle,
    pub current: Option<usize>,
}

impl MenuDef {
    fn new(style: MenuStyle) -> Self {
        MenuDef { items: Vec::new(), cmds: Vec::new(), subs: Vec::new(), style, current: None }
    }
    fn add(&mut self, it: MenuItem, c: Cmd) -> usize {
        self.items.push(it);
        self.cmds.push(c);
        self.items.len() - 1
    }
    fn head(&mut self, s: &str) {
        self.add(MenuItem::head(s), Cmd::None);
    }
    fn sep(&mut self) {
        self.add(MenuItem::Sep, Cmd::None);
    }
    pub fn sub(&self, i: usize) -> Option<&MenuDef> {
        self.subs.iter().find(|(j, _)| *j == i).map(|(_, m)| m)
    }

    /// The same menu as the shared editor kit's (its popups take that one).
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn kit(&self) -> os_plugkit::MenuDef<Cmd> {
        os_plugkit::MenuDef {
            items: self.items.clone(),
            cmds: self.cmds.clone(),
            subs: self.subs.iter().map(|(i, m)| (*i, m.kit())).collect(),
            style: self.style,
            current: self.current,
        }
    }
}

/// Which menu is open.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuReq {
    Knob(String),
    List(String),
    Wave,
    EnvPresets,
    History,
}

// ---------------------------------------------------------------------------------------------------------------
// Editor logic

/// Something the window has to do after an event.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Fit(isize),
    SourceTempo(f32,f32),
    Repaint,
    /// Hide the cursor and hold it in place (knob drag).
    Lock,
    Menu(MenuReq, f32, f32),
    TypeIn(String, f32, f32),
    /// Preview note (key, velocity 1..127, on).
    Note(u8, u8, bool),
    OpenDialog,
    Load(String),
    Clear,
    Reload,
    SaveAs,
    Locate,
    CopyAudio,
    PasteAudio,
    /// Ask the host for an automation clip on this parameter (host link).
    Automate(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Btn {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Debug)]
enum Drag {
    Knob { id: String },
    Slider { id: String, track: Rect, origin: f32 },
    KeyScroll { x0: f32, s0: f32, ratio: f32 },
    Keys,
    /// The sample sounding at its root note while the waveform is held (`held`).
    Wave { origin: (f32,f32), moved: bool },
    Ruler { from: i32 },
    Overview { track: Rect, grab: f64 },
    Loop { which: u8, both: bool, x0: f32, s0: f32, e0: f32 },
    EnvPoint { i: u8, x0: f32, y0: f32, v: [f32; 3] },
}

pub struct Logic {
    pub vals: Vals,
    ctx: Option<Arc<dyn GuiContext>>,
    pub params: Arc<SamplerParams>,
    pub shared: Arc<Shared>,
    pub view: ViewState,
    pub hits: Vec<Hit>,
    drag: Option<Drag>,
    /// Hint text (`Label: value`, a tab before a right-aligned part).
    pub hint: String,
    copied: Option<f32>,
    /// Key held in the editor (preview) and its velocity.
    held: Option<(u8, u8)>,
    pub hosted: bool,
<<<<<<< HEAD
    /// Writes to the state from the editor, and how many of them the host was told of (`take_edit`).
    made: std::cell::Cell<u64>,
    told: u64,
    /// TIME knob drags: the position before snapping to whole steps.
    time_drag: f32,
||||||| 1e1823b5
    /// TIME knob drags: the position before snapping to whole steps.
    time_drag: f32,
=======
    /// Unquantized position for snapped knob drags.
    raw_knob_drag: f32,
    wheel_steps: os_plugkit::control_input::WheelSteps<String>,
>>>>>>> ml-new
}

impl Logic {
    /// The parameters, for a write to the state from the editor: counted for the host (`take_edit`).
    pub fn raw(&self) -> &Arc<SamplerParams> {
        self.made.set(self.made.get() + 1);
        &self.params
    }

    /// Whether the host is to be told of edits made since the last call (host link `Edited`): once a drag is let go,
    /// so a drag is one edit.
    pub fn take_edit(&mut self) -> bool {
        if self.made.get() == self.told || self.drag.is_some() {
            return false;
        }
        self.told = self.made.get();
        true
    }

    pub fn new(params: Arc<SamplerParams>, shared: Arc<Shared>, ctx: Option<Arc<dyn GuiContext>>) -> Self {
        Logic {
            vals: Vals::new(&params),
            ctx,
            params,
            shared,
            view: ViewState::default(),
            hits: Vec::new(),
            drag: None,
            hint: String::new(),
            copied: None,
            held: None,
            hosted: false,
<<<<<<< HEAD
            made: std::cell::Cell::new(0),
            told: 0,
            time_drag: 0.0,
||||||| 1e1823b5
            time_drag: 0.0,
=======
            raw_knob_drag: 0.0,
            wheel_steps: Default::default(),
>>>>>>> ml-new
        }
    }

    fn pitch_step(&self) -> u32 {
        let cents = self.params.pitch_snap.load(Ordering::Relaxed);
        if PITCH_STEPS.contains(&cents) { cents } else { 1 }
    }

    fn at(&self, x: f32, y: f32) -> Option<Target> {
        self.hits.iter().rev().find(|h| h.r.contains(x, y)).map(|h| h.t.clone())
    }

    // Parameter edits: the overlay shows them at once; the host gets them through the GUI context.

    fn begin(&self, id: &str) {
        if let (Some(p), Some(c)) = (self.vals.ptrs.get(id), &self.ctx) {
            unsafe { c.raw_begin_set_parameter(*p) };
        }
    }
    fn set(&mut self, id: &str, norm: f32) {
        let norm = norm.clamp(0.0, 1.0);
        self.vals.put(id, norm);
        if let Some(p) = self.vals.ptrs.get(id) {
            // The sound uses the edit at once, whether or not the host hands it back (params::Live).
            params::live_set(params::param_addr(*p), norm, unsafe { p.unmodulated_normalized_value() });
        }
        if let (Some(p), Some(c)) = (self.vals.ptrs.get(id), &self.ctx) {
            unsafe { c.raw_set_parameter_normalized(*p, norm) };
        }
    }
    fn end(&self, id: &str) {
        if let (Some(p), Some(c)) = (self.vals.ptrs.get(id), &self.ctx) {
            unsafe { c.raw_end_set_parameter(*p) };
        }
    }
    /// One complete edit (begin, set, end).
    pub fn edit(&mut self, id: &str, norm: f32) {
        self.begin(id);
        self.set(id, norm);
        self.end(id);
    }
    fn edit_plain(&mut self, id: &str, plain: f32) {
        let n = self.vals.plain_to_norm(id, plain);
        self.edit(id, n);
    }
    fn reset(&mut self, id: &str) {
        let d = self.vals.default_norm(id);
        self.edit(id, d);
        self.hint_for(id);
    }

    /// Turning PITCH in Resample mode switches the mode to Auto; MUL and TIME leave it alone (spec §5.6).
    fn stretch_touch(&mut self, id: &str) {
        if id == "ts_pitch" && self.vals.plain("ts_mode") as i32 == 0 {
            self.edit_plain("ts_mode", params::STRETCH_AUTO as f32);
        }
    }

    /// Picking Stretch or Stretch Pro while TIME is off sets TIME to the sample's own length at the host tempo, in
    /// whole 1/192 beats (spec §5.6).
    fn realtime_picked(&mut self) {
        if params::time_file(params::time_steps(self.vals.norm("ts_time"))) >= 1.0 {
            return;
        }
        let secs = self.shared.secs().unwrap_or(0.0);
        let units = (secs * self.shared.tempo() / 60.0 * 192.0).round();
        if units >= 1.0 {
            self.edit("ts_time", params::time_norm(units / 48.0));
        }
    }

    fn hint_for(&mut self, id: &str) {
        self.hint = self.param_hint(id);
    }

    /// `Label: value` with the TIME knob's clip tempo.
    fn param_hint(&self, id: &str) -> String {
        let mut h = view::param_hint(&self.vals, id);
        if id == "ts_time" {
            let steps = params::time_steps(self.vals.norm(id));
            if let (true, Some(secs)) = (params::time_file(steps) >= 1.0, self.shared.secs()) {
                if secs > 0.0 {
                    let bpm = steps / 4.0 * 60.0 / secs;
                    h.push_str(&format!("  Clip tempo is {bpm:.0} BPM"));
                }
            }
        }
        h
    }

    fn with_sample<R>(&self, f: impl FnOnce(&SampleView) -> R) -> R {
        let path = self.params.sample_path.read().map(|p| p.clone()).unwrap_or_default();
        let shown = Shown::of(&self.shared, &self.view, None);
        let bits = (self.shared.bits.load(Ordering::Relaxed) & 0x1ff) as u16;
        f(&SampleView { sample: shown.wave(), path: &path, bits, spectrum: None, tones: None })
    }

    fn hover_hint(&self, x: f32, y: f32) -> String {
        match self.at(x, y) {
            Some(Target::Knob(id)) | Some(Target::Slider(id, _)) => self.param_hint(&id),
            Some(Target::Key(k)) if self.held.is_none() => format!("Select range & offset   {}", params::note_name(k)),
            Some(t) => self.with_sample(|sv| view::hint(&t, &self.vals, &self.view, sv, x, y)),
            None => String::new(),
        }
    }

    // Mouse

    pub fn down(&mut self, x: f32, y: f32, btn: Btn, m: Mods, double: bool) -> Vec<Act> {
        if debug() {
            eprintln!("[lemon-sampler] down {x},{y} {btn:?} -> {:?} ({} hits)", self.at(x, y), self.hits.len());
        }
        let Some(t) = self.at(x, y) else { return vec![] };
        if !view::works(&t) {
            // Greyed-out controls only say so.
            self.hint = self.hover_hint(x, y);
            return vec![Act::Repaint];
        }
        if btn == Btn::Middle || (btn == Btn::Left && m.alt && t.param().is_some() && !matches!(t, Target::Key(_))) {
            // Middle click / Alt+click resets (spec §4).
            return match t.param().map(str::to_string) {
                Some(id) => {
                    self.reset(&id);
                    vec![Act::Repaint]
                }
                None => vec![],
            };
        }
        if btn == Btn::Right {
            return self.right(t, x, y);
        }
        match t {
            Target::Knob(id) => {
                self.stretch_touch(&id);
                self.begin(&id);
                self.hint_for(&id);
                self.raw_knob_drag = self.vals.norm(&id);
                self.view.pressed = Some(Target::Knob(id.clone()));
                self.drag = Some(Drag::Knob { id });
                return vec![Act::Lock, Act::Repaint];
            }
            // A double click is two presses: it does not reset (spec §4; the middle button does).
            Target::Slider(id, track) => {
                self.begin(&id);
                self.set(&id, (x - track.x) / track.w);
                self.hint_for(&id);
                self.view.pressed = Some(Target::Slider(id.clone(), track));
                self.drag = Some(Drag::Slider { id, track, origin: x });
            }
            Target::Toggle(id) => {
                let v = self.vals.norm(&id);
                self.edit(&id, if v > 0.5 { 0.0 } else { 1.0 });
                self.hint = self.hover_hint(x, y);
            }
            Target::Set(id, plain) => {
                self.edit_plain(&id, plain);
                if id == "ts_mode" && params::stretch_realtime(plain as i32) {
                    self.realtime_picked();
                }
            }
            Target::List(id) => {
                let r = self.hits.iter().rev().find(|h| h.t == Target::List(id.clone())).map(|h| h.r).unwrap_or_default();
                return vec![Act::Menu(MenuReq::List(id), r.x, r.bottom())];
            }
            Target::ReverbAb => {
                let v = self.vals.plain("fx_reverb_type");
                self.edit_plain("fx_reverb_type", if v > 0.5 { 0.0 } else { 1.0 });
            }
            Target::Tab(i) => self.view.tab = i,
            Target::SubTab(i) => self.view.sub = i,
            Target::FxPage(i) => self.view.fx_page = i,
            Target::FileOpen | Target::FileName => return vec![Act::OpenDialog],
            Target::FileBrowse => return vec![Act::Locate],
            Target::FileClear => return vec![Act::Clear, Act::Repaint],
            Target::Key(k) => {
                let vel = self.key_velocity(y);
                self.held = Some((k as u8, vel));
                self.drag = Some(Drag::Keys);
                self.hint = format!("{} / velocity: {vel}", params::note_name(k));
                return vec![Act::Note(k as u8, vel, true), Act::Repaint];
            }
            Target::Ruler => {
                let k = view::ruler_key(&self.view, x);
                self.view.zone_drag = Some((k, k));
                self.drag = Some(Drag::Ruler { from: k });
            }
            Target::KeyScroll(track) => {
                let total = view::keyboard_width(false);
                let thumb = (view::KEYS_W / total * track.w).max(24.0);
                let ratio = view::keyboard_max_scroll(false) / (track.w - thumb).max(1.0);
                self.view.pressed = Some(Target::KeyScroll(track));
                self.drag = Some(Drag::KeyScroll { x0: x, s0: self.view.key_scroll, ratio });
            }
            Target::KeyArrow(d) => self.scroll_keys(f32::from(d) * view::OCTAVE_W),
            Target::RootReset => {
                for id in ["root", "fine", "zone_lo", "zone_hi"] {
                    let d = self.vals.default_norm(id);
                    self.edit(id, d);
                }
            }
            Target::Hand => self.view.hand = !self.view.hand,
            Target::Wave(_) => {
                if double {
                    self.view.wave_start = 0.0;
                    self.view.wave_len = 1.0;
                } else {
                    // A press plays the sample at its own pitch (the root note) until the button is let go.
                    let root = (self.vals.plain("root") as i32).clamp(0, 127) as u8;
                    self.held = Some((root, 100));
                    self.drag = Some(Drag::Wave { origin: (x,y), moved: false });
                    return vec![Act::Note(root, 100, true), Act::Repaint];
                }
            }
            Target::Overview(track) => {
                let inner = (track.x, track.w);
                let f = f64::from((x - inner.0) / inner.1);
                let in_view = f >= self.view.wave_start && f <= self.view.wave_start + self.view.wave_len;
                let grab = if in_view { f - self.view.wave_start } else { self.view.wave_len / 2.0 };
                self.drag = Some(Drag::Overview { track, grab });
                self.move_overview(track, grab, x);
            }
            Target::WaveArrow(d) => self.scroll_wave(f64::from(d) * self.view.wave_len / 4.0),
            Target::WaveZoom(command)=>self.zoom_wave(command),
            Target::WaveInfo => {
                self.view.multichannel = !self.view.multichannel;
            }
            Target::LoopHandle(i) => {
                let (s0, e0) = (self.vals.norm("loop_start"), self.vals.norm("loop_end"));
                let both = m.shift;
                self.begin("loop_start");
                self.begin("loop_end");
                self.view.pressed = Some(Target::LoopHandle(i));
                self.drag = Some(Drag::Loop { which: i, both, x0: x, s0, e0 });
            }
            Target::EnvMenu => return vec![Act::Menu(MenuReq::EnvPresets, x, y)],
            Target::EnvPoint(i) => {
                let p = view::ENV_PREFIX[self.view.sub.min(4) as usize];
                let ids = env_point_ids(p, i);
                let v = [self.vals.norm(&ids[0]), ids.get(1).map_or(0.0, |s| self.vals.norm(s)), 0.0];
                for id in &ids {
                    self.begin(id);
                }
                self.view.pressed = Some(Target::EnvPoint(i));
                self.drag = Some(Drag::EnvPoint { i, x0: x, y0: y, v });
            }
        }
        vec![Act::Repaint]
    }

    fn right(&mut self, t: Target, x: f32, y: f32) -> Vec<Act> {
        match t {
            Target::Knob(id) => vec![Act::Menu(MenuReq::Knob(id), x, y)],
            Target::Slider(id, _) => vec![Act::Menu(MenuReq::Knob(id), x, y)],
            Target::List(id) => {
                // Steps back through the list (Lemon Studio choice).
                let n = self.vals.plain(&id) as i32;
                let max = list_labels(&id).len() as i32;
                self.edit_plain(&id, ((n - 1).rem_euclid(max)) as f32);
                self.hint_for(&id);
                vec![Act::Repaint]
            }
            Target::Key(k) => {
                self.edit_plain("root", k as f32);
                self.hint = format!("Root note: {}", params::note_name(k));
                vec![Act::Repaint]
            }
            Target::Wave(_) | Target::Overview(_) | Target::WaveInfo | Target::WaveZoom(_) => vec![Act::Menu(MenuReq::Wave, x, y)],
            Target::FileOpen | Target::FileName => vec![Act::Menu(MenuReq::History, x, y)],
            Target::EnvMenu => vec![Act::Menu(MenuReq::EnvPresets, x, y)],
            _ => vec![],
        }
    }

    /// Velocity from the click height on a key: 64 at the middle (Lemon Studio choice), louder towards the bottom.
    fn key_velocity(&self, y: f32) -> u8 {
        let (_, kt, _, kb, _, _) = view::key_rows();
        let (kt, kb) = if self.view.hand { (view::y(365.0), view::y(454.0)) } else { (kt, kb) };
        let u = ((y - kt) / (kb - kt)).clamp(0.0, 1.0);
        (1.0 + u * 126.0).round() as u8
    }

    fn scroll_keys(&mut self, d: f32) {
        self.view.key_scroll = (self.view.key_scroll + d).clamp(0.0, view::keyboard_max_scroll(false));
    }

    fn scroll_wave(&mut self, d: f64) {
        self.view.wave_start = (self.view.wave_start + d).clamp(0.0, (1.0 - self.view.wave_len).max(0.0));
    }

    /// An idle preference change requests a repaint without resetting the viewed range or sound.
    fn sync_view_preferences(&mut self,wave_controls:bool)->bool {
        if self.view.wave_controls==wave_controls{return false;}
        self.view.wave_controls=wave_controls;
        true
    }

    fn zoom_floor(&self)->f64 {
        let frames=self.params.frames.load(Ordering::Relaxed).max(1) as f64;
        (16./frames).min(1e-4).max(1e-12)
    }
    fn zoom_wave(&mut self,command:i8) {
        if command==0 {self.view.wave_start=0.;self.view.wave_len=1.;return;}
        let centre=self.view.wave_start+self.view.wave_len/2.;
        let len=match command {
            -1=>self.view.wave_len*2.,1=>self.view.wave_len/2.,
            2=>f64::from(view::wave_area().w)/self.params.frames.load(Ordering::Relaxed).max(1) as f64,
            _=>return,
        }.clamp(self.zoom_floor(),1.);
        self.view.wave_len=len;
        self.view.wave_start=(centre-len/2.).clamp(0.,1.-len);
    }

    fn move_overview(&mut self, track: Rect, grab: f64, x: f32) {
        let f = f64::from((x - track.x) / track.w);
        self.view.wave_start = (f - grab).clamp(0.0, (1.0 - self.view.wave_len).max(0.0));
    }

    /// Mouse move (not locked). Returns the acts (repaint when something changed).
    pub fn moved(&mut self, x: f32, y: f32, _m: Mods) -> Vec<Act> {
        self.view.mouse = Some((x, y));
        if let Some(Drag::Wave { origin, moved }) = self.drag.as_mut() {
            *moved = (x-origin.0).abs().max((y-origin.1).abs()) > 5.0 && (x < 0.0 || y < 0.0 || x >= view::W as f32 || y >= view::H as f32);
        }
        match self.drag.clone() {
            Some(Drag::Slider { id, track, origin }) => {
                let x = origin + os_plugkit::control_input::drag(x - origin);
                self.set(&id, (x - track.x) / track.w);
                self.hint_for(&id);
                vec![Act::Repaint]
            }
            Some(Drag::KeyScroll { x0, s0, ratio }) => {
                self.view.key_scroll = (s0 + (x - x0) * ratio).clamp(0.0, view::keyboard_max_scroll(false));
                vec![Act::Repaint]
            }
            Some(Drag::Keys) => {
                let k = view::key_at(&self.view, x, y);
                match (k, self.held) {
                    (Some(k), Some((h, _))) if k as u8 != h => {
                        let vel = self.key_velocity(y);
                        self.held = Some((k as u8, vel));
                        self.hint = format!("{} / velocity: {vel}", params::note_name(k));
                        vec![Act::Note(h, 0, false), Act::Note(k as u8, vel, true), Act::Repaint]
                    }
                    (Some(k), None) => {
                        let vel = self.key_velocity(y);
                        self.held = Some((k as u8, vel));
                        vec![Act::Note(k as u8, vel, true), Act::Repaint]
                    }
                    _ => vec![],
                }
            }
            Some(Drag::Ruler { from }) => {
                let k = view::ruler_key(&self.view, x);
                self.view.zone_drag = Some((from, k));
                let (a, b) = (from.min(k), from.max(k));
                self.hint = format!("Zone: {} to {}", params::note_name(a), params::note_name(b));
                vec![Act::Repaint]
            }
            Some(Drag::Overview { track, grab }) => {
                self.move_overview(track, grab, x);
                vec![Act::Repaint]
            }
            Some(Drag::Loop { which, both, x0, s0, e0 }) => {
                let area = view::wave_area();
                let d = (x - x0) / area.w * self.view.wave_len as f32;
                if both {
                    let d = d.clamp(-s0, 1.0 - e0);
                    self.set("loop_start", s0 + d);
                    self.set("loop_end", e0 + d);
                } else if which == 0 {
                    self.set("loop_start", (s0 + d).min(e0));
                } else {
                    self.set("loop_end", (e0 + d).max(s0));
                }
                self.hint_for(if which == 0 { "loop_start" } else { "loop_end" });
                vec![Act::Repaint]
            }
            Some(Drag::EnvPoint { i, x0, y0, v }) => {
                let p = view::ENV_PREFIX[self.view.sub.min(4) as usize];
                let ids = env_point_ids(p, i);
                let eg = view::env_geom(&self.vals, p, view::env_rect());
                // The decay node moves (1 - sustain) of the decay knob's run.
                let run = if i == 3 { eg.px * (1.0 - eg.sus).max(0.05) } else { eg.px };
                let dx = (x - x0) / run;
                self.set(&ids[0], v[0] + dx);
                if i == 3 {
                    // Sustain node: vertical = sustain level over the drawn level range.
                    let (top, bot) = view::env_levels(view::env_rect());
                    let h = (bot - top) * if eg.amp > 0.05 { eg.amp } else { 1.0 };
                    self.set(&ids[1], v[1] + (y0 - y) / h);
                }
                self.hint_for(&ids[0]);
                vec![Act::Repaint]
            }
            Some(Drag::Knob { .. } | Drag::Wave { .. }) => vec![],
            None => {
                let h = self.hover_hint(x, y);
                let changed = h != self.hint;
                self.hint = h;
                // Hover looks: repaint when the control under the mouse changes.
                let _ = changed;
                vec![Act::Repaint]
            }
        }
    }

    /// Locked knob drag: `dy` logical px (down positive).
    pub fn delta(&mut self, _dx: f32, dy: f32, m: Mods) -> Vec<Act> {
        let Some(Drag::Knob { id }) = self.drag.clone() else { return vec![] };
        let mut rate = os_plugkit::control_input::drag(1.0 / knob_px(&id));
        if m.ctrl {
            rate *= fine_factor(&id);
        }
        let v = if id == "ts_time" {
            // TIME lands on whole steps; the drag itself keeps its fractions.
            self.raw_knob_drag = (self.raw_knob_drag - dy * rate).clamp(0.0, 1.0);
            params::time_snap(self.raw_knob_drag)
        } else if id == "ts_pitch" {
            self.raw_knob_drag = (self.raw_knob_drag - dy * rate).clamp(0.0, 1.0);
            let step = f64::from(self.pitch_step());
            if m.ctrl || step == 1.0 {
                self.raw_knob_drag
            } else {
                let cents = f64::from(self.raw_knob_drag) * 2400.0 - 1200.0;
                pitch_norm((cents / step).round() * step)
            }
        } else {
            self.vals.norm(&id) - dy * rate
        };
        self.set(&id, v);
        self.hint_for(&id);
        vec![Act::Repaint]
    }

    pub fn up(&mut self, _btn: Btn) -> Vec<Act> {
        self.view.pressed = None;
        let mut acts = vec![Act::Repaint];
        if matches!(self.drag, Some(Drag::Wave { moved: true, .. })) {
            crate::sample_drop::released(&self.shared, &self.params);
        }
        match self.drag.take() {
            Some(Drag::Knob { id } | Drag::Slider { id, .. }) => self.end(&id),
            Some(Drag::Keys | Drag::Wave { .. }) => {
                if let Some((k, _)) = self.held.take() {
                    acts.push(Act::Note(k, 0, false));
                }
            }
            Some(Drag::Ruler { from }) => {
                let to = self.view.zone_drag.map_or(from, |z| z.1);
                self.view.zone_drag = None;
                let (a, b) = (from.min(to), from.max(to));
                if a == b {
                    // A click without a drag clears the zone.
                    self.edit_plain("zone_lo", 0.0);
                    self.edit_plain("zone_hi", params::KEY_MAX as f32);
                } else {
                    self.edit_plain("zone_lo", a as f32);
                    self.edit_plain("zone_hi", b as f32);
                }
            }
            Some(Drag::Loop { .. }) => {
                self.end("loop_start");
                self.end("loop_end");
            }
            Some(Drag::EnvPoint { i, .. }) => {
                let p = view::ENV_PREFIX[self.view.sub.min(4) as usize];
                for id in env_point_ids(p, i) {
                    self.end(&id);
                }
            }
            _ => {}
        }
        acts
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn leave(&mut self) -> Vec<Act> {
        self.view.mouse = None;
        if self.drag.is_none() {
            self.hint.clear();
        }
        vec![Act::Repaint]
    }

    /// Wheel (spec §4): one notch = 8 px of drag; Ctrl 4, Shift 16; Alt jumps.
    pub fn wheel(&mut self, x: f32, y: f32, notches: f32, m: Mods) -> Vec<Act> {
        match self.at(x, y) {
            Some(Target::Knob(id)) | Some(Target::Slider(id, _)) => {
                let cur = self.vals.norm(&id);
                let v = if m.alt {
                    if id == "ts_mul" {
                        cur + notches.signum() * 0.25
                    } else if notches > 0.0 {
                        1.0
                    } else {
                        0.0
                    }
                } else if id == "ts_pitch" && !m.ctrl && self.pitch_step() > 1 && notches != 0.0 {
                    let step = f64::from(self.pitch_step());
                    let units = params::ts_cents(cur) / step;
                    let edge = if notches > 0.0 { units.floor() } else { units.ceil() };
                    let ticks = notches.signum() * notches.abs().round().max(1.0);
                    let count = f64::from(self.wheel_steps.take(id.clone(), ticks));
                    if count == 0.0 { return vec![]; }
                    pitch_norm((edge + count) * step)
                } else {
                    let px = if m.ctrl {
                        4.0
                    } else if m.shift {
                        16.0
                    } else {
                        8.0
                    };
                    let px_range = if id == "fine" { 200.0 } else { knob_px(&id) };
                    cur + os_plugkit::control_input::wheel(notches) * px / px_range
                };
                let v = if id == "ts_time" { params::time_snap(v.clamp(0.0, 1.0)) } else { v };
                self.stretch_touch(&id);
                self.edit(&id, v);
                self.hint_for(&id);
                vec![Act::Repaint]
            }
            Some(Target::List(id)) => {
                let n = self.vals.plain(&id) as i32;
                let max = list_labels(&id).len() as i32 - 1;
                self.edit_plain(&id, (n - notches.signum() as i32).clamp(0, max) as f32);
                self.hint_for(&id);
                vec![Act::Repaint]
            }
            Some(Target::Key(_) | Target::Ruler | Target::KeyScroll(_) | Target::KeyArrow(_)) => {
                if self.view.hand {
                    let step = view::OCTAVE_W / (7.0 * view::HAND_WHITE) * 34.0;
                    self.scroll_keys(-notches * step);
                } else {
                    self.scroll_keys(-notches * 34.0);
                }
                vec![Act::Repaint]
            }
            Some(Target::Wave(area)) | Some(Target::Overview(area)) => {
                if m.ctrl || m.shift {
                    self.scroll_wave(-f64::from(notches) * self.view.wave_len / 8.0);
                } else {
                    self.zoom_at(x, area, 1.167f64.powf(f64::from(notches)));
                }
                vec![Act::Repaint]
            }
            _ => vec![],
        }
    }

    fn zoom_at(&mut self, x: f32, area: Rect, factor: f64) {
        let u = f64::from((x - area.x) / area.w).clamp(0.0, 1.0);
        let frame = self.view.wave_start + u * self.view.wave_len;
        let len = (self.view.wave_len / factor).clamp(self.zoom_floor(), 1.0);
        self.view.wave_len = len;
        self.view.wave_start = (frame - u * len).clamp(0.0, 1.0 - len);
    }

    #[cfg(any(windows, target_os = "macos", test))]
    fn magnify(&mut self, x: f32, y: f32, factor: f64) -> Vec<Act> {
        if self.dragging() || !factor.is_finite() || factor <= 0.0 || factor == 1.0 {
            return vec![];
        }
        match self.at(x, y) {
            Some(Target::Wave(area) | Target::Overview(area)) => {
                self.zoom_at(x, area, factor);
                vec![Act::Repaint]
            }
            _ => vec![],
        }
    }

    #[cfg(any(windows, test))]
    fn windows_wheel(&mut self, x: f32, y: f32, word: usize, keys: Mods) -> Vec<Act> {
        let notches = ((word >> 16) as u16 as i16) as f32 / 120.0;
        // Windows encodes the fallback pinch as WM_MOUSEWHEEL with MK_CONTROL set in the message.
        const MK_CONTROL: usize = 0x0008;
        if word & MK_CONTROL != 0 && !keys.ctrl {
            self.magnify(x, y, 1.167f64.powf(f64::from(notches)))
        } else {
            self.wheel(x, y, notches, keys)
        }
    }

    /// Keys while the editor has the focus.
    pub fn key(&mut self, vk: u32, m: Mods) -> Vec<Act> {
        match (vk, m.ctrl) {
            (0x43, true) if self.view.tab == 0 => vec![Act::CopyAudio],
            (0x56, true) if self.view.tab == 0 => vec![Act::PasteAudio],
            _ => vec![],
        }
    }

    // Menus

    pub fn menu(&self, req: &MenuReq) -> MenuDef {
        match req {
            MenuReq::Knob(id) => self.knob_menu(id),
            MenuReq::List(id) => {
                let mut m = MenuDef::new(MenuStyle::List);
                let cur = self.vals.plain(id) as i32;
                if id == "ts_mode" {
                    // Two columns with headers (spec §2.2).
                    let layout: [(&str, &[i32]); 3] = [("Realtime", &[0, 1, 2]), ("Elastique", &[3, 4]), ("Special", &[5, 6])];
                    for (h, idx) in layout {
                        m.head(h);
                        for &i in idx {
                            let r = m.add(MenuItem::item(params::STRETCH[i as usize]), Cmd::Choice(i));
                            if i == cur {
                                m.current = Some(r);
                            }
                        }
                    }
                    m.add(MenuItem::Column, Cmd::None);
                    let r = m.add(MenuItem::item(params::STRETCH[7]), Cmd::Choice(7));
                    if cur == 7 {
                        m.current = Some(r);
                    }
                    m.head("Legacy elastique");
                    for i in 8..12 {
                        let r = m.add(MenuItem::item(params::STRETCH[i as usize]), Cmd::Choice(i));
                        if i == cur {
                            m.current = Some(r);
                        }
                    }
                } else {
                    for (i, l) in list_labels(id).iter().enumerate() {
                        let r = m.add(MenuItem::item(l), Cmd::Choice(i as i32));
                        if i as i32 == cur {
                            m.current = Some(r);
                        }
                    }
                }
                m
            }
            MenuReq::Wave => {
                let mut m = MenuDef::new(MenuStyle::Context);
                let has = self.shared.has_sample();
                let has_path = !self.params.sample_path.read().map(|p| p.is_empty()).unwrap_or(true);
                m.add(MenuItem::item("Reload").enabled(has_path), Cmd::Reload);
                m.add(MenuItem::item("Save as...").enabled(has), Cmd::SaveAs);
                m.add(MenuItem::item("Locate file").enabled(has_path), Cmd::Locate);
                // Audio on the clipboard: Windows and macOS so far.
                let clip = cfg!(any(windows, target_os = "macos"));
                m.add(MenuItem::item("Copy audio to clipboard").shortcut("Ctrl+C").enabled(has && clip), Cmd::CopyAudio);
                m.add(MenuItem::item("Paste audio from clipboard").shortcut("Ctrl+V").enabled(clip), Cmd::PasteAudio);
                m.sep();
                m.add(MenuItem::item("Edit in audio editor").shortcut("Ctrl+E").enabled(false), Cmd::None);
                m.add(MenuItem::item("Edit in pitch corrector").enabled(false), Cmd::None);
                m.add(MenuItem::item("Edit in time warper").enabled(false), Cmd::None);
                m.sep();
                m.add(MenuItem::item("Estimate tempo from length").enabled(has), Cmd::DetectTempo);
                m.add(MenuItem::item("Get properties").enabled(has), Cmd::Properties);
                m.sep();
                m.add(MenuItem::item("Spectrum view").mark(Mark::Check(self.view.spectrum)), Cmd::Spectrum);
                m.add(MenuItem::item("Multichannel waveform view").mark(Mark::Check(self.view.multichannel)), Cmd::Multichannel);
                if self.view.wave_controls {
                    m.sep();
                    for (label,command)in [("Zoom in",1),("Zoom out",-1),("Fit whole sample",0),("Sample detail (1:1)",2)] {
                        m.add(MenuItem::item(label).enabled(has),Cmd::Zoom(command));
                    }
                }
                m
            }
            MenuReq::EnvPresets => {
                let mut m = MenuDef::new(MenuStyle::Context);
                m.head("Presets");
                m.add(MenuItem::item("Save as...").enabled(false), Cmd::None);
                m
            }
            MenuReq::History => {
                let mut m = MenuDef::new(MenuStyle::Context);
                m.add(MenuItem::item("Load sample file..."), Cmd::Browse);
                let hist = history();
                if !hist.is_empty() {
                    m.head("Sample history");
                    for p in hist {
                        let name = p.rsplit(['/', '\\']).next().unwrap_or(&p).to_string();
                        m.add(MenuItem::item(&name), Cmd::Recent(p));
                    }
                }
                m
            }
        }
    }

    fn knob_menu(&self, id: &str) -> MenuDef {
        let mut m = MenuDef::new(MenuStyle::Context);
        if id == "ts_time" {
            let cur = params::time_steps(self.vals.norm(id));
            let on = |s: i32| (cur - f64::from(s)).abs() < 1e-3;
            m.add(MenuItem::item("(none)").mark(Mark::Radio(on(0))), Cmd::Time(0));
            let has = self.shared.has_sample();
            m.add(MenuItem::item(if self.hosted{"Make it fit"}else{"Autodetect..."}).enabled(has), if self.hosted{Cmd::Fit(1)}else{Cmd::Time(-1)});
            if self.hosted{
                m.add(MenuItem::item("Detect tempo").enabled(has),Cmd::Fit(0));
                m.add(MenuItem::item("Enter source BPM...").enabled(has),Cmd::Fit(2));
                m.add(MenuItem::item("Reset stretching").enabled(has),Cmd::Fit(3));
            }
            m.add(MenuItem::item("Project tempo").enabled(has), Cmd::Time(-1));
            m.sep();
            // In steps (a quarter beat; spec §2.2).
            for (l, s) in [("1 beat", 4), ("2 beats", 8), ("1 bar", 16), ("2 bars", 32), ("3 bars", 48), ("4 bars", 64)] {
                m.add(MenuItem::item(l).mark(Mark::Radio(on(s))), Cmd::Time(s));
            }
            if self.hosted{for bars in [8,16]{m.add(MenuItem::item(&format!("{bars} bars")).enabled(has),Cmd::Fit(1000+bars));}}
            m.add(MenuItem::Column, Cmd::None);
        }
        m.add(MenuItem::item("Reset"), Cmd::Reset);
        if id == "ts_pitch" && os_plugkit::visibility::sampler_stretch_pitch_snap() {
            let row = m.add(MenuItem::item("Pitch snap").sub(), Cmd::None);
            let mut steps = MenuDef::new(MenuStyle::Context);
            for cents in PITCH_STEPS {
                let label = if cents == 1 { "1 cent".into() } else { format!("{cents} cents") };
                steps.add(MenuItem::item(&label).mark(Mark::Radio(cents == self.pitch_step())), Cmd::PitchSnap(cents));
            }
            m.subs.push((row, steps));
        }
        if let Some(prefix) = id.strip_suffix("_lfo_speed")
            && os_plugkit::visibility::sampler_lfo_beat_divisions()
        {
            let row = m.add(MenuItem::item("Beat division").sub(), Cmd::None);
            let mut divisions = MenuDef::new(MenuStyle::Context);
            let sync_on = self.vals.plain(&format!("{prefix}_lfo_tempo")) > 0.5;
            for denominator in LFO_BEAT_DENOMINATORS {
                let current = sync_on && (self.vals.norm(id) - lfo_speed_for_division(denominator)).abs() < 0.0001;
                divisions.add(MenuItem::item(&format!("1/{denominator}")).mark(Mark::Radio(current)),
                    Cmd::LfoDivision(denominator));
            }
            m.subs.push((row, divisions));
        }
        if let Some((prefix, falling)) = envelope_stage(id)
            && os_plugkit::visibility::sampler_env_beat_divisions()
        {
            let row = m.add(MenuItem::item("Beat division").sub(), Cmd::None);
            let mut divisions = MenuDef::new(MenuStyle::Context);
            let synced = self.vals.plain(&format!("{prefix}_tempo")) > 0.5;
            for denominator in LFO_BEAT_DENOMINATORS {
                let current = synced && (self.vals.norm(id) - time_knob_norm(2.0 / f64::from(denominator), falling)).abs() < 0.0001;
                divisions.add(MenuItem::item(&format!("1/{denominator}")).mark(Mark::Radio(current)),
                    Cmd::EnvDivision(denominator));
            }
            m.subs.push((row, divisions));
        }
        if is_time_knob(id) {
            let i = m.add(MenuItem::item("Set").sub(), Cmd::None);
            let mut s = MenuDef::new(MenuStyle::Context);
            for n in [1, 2, 3, 4, 8, 16, 32, 64, 128] {
                s.add(MenuItem::item(&format!("{n} {}", if n == 1 { "step" } else { "steps" })), Cmd::Steps(n));
            }
            m.subs.push((i, s));
        }
        // Automation and remote control belong to the host: shown; "Create automation clip" goes to Lemon Studio (host link).
        m.head("Automation");
        for l in ["Edit automation", "Edit automation in a window", "Edit automation in piano roll", "Set as song start value", "Remove start value"] {
            m.add(MenuItem::item(l).enabled(false), Cmd::None);
        }
        m.sep();
        m.add(MenuItem::item("Create automation clip").enabled(self.hosted), Cmd::Automate);
        m.add(MenuItem::item("Edit automation clip...").enabled(false), Cmd::None);
        m.head("Remote control");
        m.add(MenuItem::item("MIDI learn...").enabled(false), Cmd::None);
        m.add(MenuItem::item("Override global mapping...").enabled(false), Cmd::None);
        m.head("Value");
        m.add(MenuItem::item("Copy value"), Cmd::CopyValue);
        m.add(MenuItem::item("Paste value").enabled(self.copied.is_some()), Cmd::PasteValue);
        m.add(MenuItem::item("Enter value..."), Cmd::TypeIn);
        m.add(MenuItem::item("Set..."), Cmd::TypeIn);
        m
    }

    /// Runs a picked menu entry.
    pub fn pick(&mut self, req: &MenuReq, cmd: Cmd, x: f32, y: f32) -> Vec<Act> {
        let id = match req {
            MenuReq::Knob(id) | MenuReq::List(id) => id.clone(),
            _ => String::new(),
        };
        match cmd {
            Cmd::Fit(2) => return vec![Act::SourceTempo(x,y)],
            Cmd::Fit(code) => return vec![Act::Fit(code)],
            Cmd::None => return vec![],
            Cmd::Automate => return vec![Act::Automate(id)],
            Cmd::Reset => self.reset(&id),
            Cmd::PitchSnap(cents) => {
                self.params.pitch_snap.store(cents, Ordering::Relaxed);
                self.hint = format!("Stretch pitch snap: {cents} cents");
            }
            Cmd::LfoDivision(denominator) => {
                let Some(prefix) = id.strip_suffix("_lfo_speed") else { return vec![] };
                if !LFO_BEAT_DENOMINATORS.contains(&denominator) {
                    return vec![];
                }
                let sync = format!("{prefix}_lfo_tempo");
                if self.vals.plain(&sync) < 0.5 {
                    self.edit_plain(&sync, 1.0);
                }
                self.edit(&id, lfo_speed_for_division(denominator));
                self.hint = format!("LFO rate: 1/{denominator} note");
            }
            Cmd::EnvDivision(denominator) => {
                let Some((prefix, falling)) = envelope_stage(&id) else { return vec![] };
                if !LFO_BEAT_DENOMINATORS.contains(&denominator) { return vec![]; }
                let sync = format!("{prefix}_tempo");
                // Enabling the envelope's existing tempo mode must preserve the other stages
                // at the current tempo. Their times then follow subsequent tempo changes.
                if self.vals.plain(&sync) < 0.5 {
                    let tempo_scale = self.shared.tempo().max(1.0) / 120.0;
                    for stage in ["delay", "att", "hold", "dec", "rel"] {
                        let other = format!("{prefix}_{stage}");
                        if other == id { continue; }
                        let norm = self.vals.norm(&other);
                        if norm <= 0.0 { continue; }
                        let falling = matches!(stage, "dec" | "rel");
                        let field = params::time_field(norm);
                        let secs = if falling { crate::envelope::fall_seconds(field) } else { crate::envelope::knob_seconds(field) };
                        self.edit(&other, time_knob_norm(secs * tempo_scale, falling));
                    }
                    self.edit_plain(&sync, 1.0);
                }
                // The synced envelope stores its time at 120 BPM (two seconds per whole note).
                self.edit(&id, time_knob_norm(2.0 / f64::from(denominator), falling));
                self.hint = format!("Envelope time: 1/{denominator} note");
            }
            Cmd::Steps(n) => {
                // A step is a 16th of a bar (4 per beat).
                let tempo = envelope_stage(&id).filter(|(prefix, _)| self.vals.plain(&format!("{prefix}_tempo")) > 0.5)
                    .map_or_else(|| self.shared.tempo(), |_| 120.0);
                let secs = f64::from(n) * 60.0 / tempo / 4.0;
                let falling = id.ends_with("_dec") || id.ends_with("_rel");
                self.edit(&id, time_knob_norm(secs, falling));
                self.hint_for(&id);
            }
            Cmd::CopyValue => self.copied = Some(self.vals.norm(&id)),
            Cmd::PasteValue => {
                if let Some(v) = self.copied {
                    self.edit(&id, v);
                    self.hint_for(&id);
                }
            }
            Cmd::TypeIn => return vec![Act::TypeIn(id, x, y)],
            Cmd::Time(s) => {
                if self.hosted && s>0{return vec![Act::Fit(if s>=16{1000+isize::try_from(s/16).unwrap_or(0)}else{100+isize::try_from(s/4).unwrap_or(0)})];}
                // The menu sets the time and leaves the method alone (a Resample channel stays Resample).
                let steps = if s < 0 { self.detect_beats() * 4 } else { s };
                self.edit("ts_time", params::time_norm(f64::from(steps)));
                self.hint_for("ts_time");
            }
            Cmd::Choice(i) => {
                self.edit_plain(&id, i as f32);
                if id == "ts_mode" && params::stretch_realtime(i) {
                    self.realtime_picked();
                }
                self.hint_for(&id);
            }
            Cmd::Reload => return vec![Act::Reload],
            Cmd::SaveAs => return vec![Act::SaveAs],
            Cmd::Locate => return vec![Act::Locate],
            Cmd::CopyAudio => return vec![Act::CopyAudio],
            Cmd::PasteAudio => return vec![Act::PasteAudio],
            Cmd::DetectTempo => {
                if self.hosted{return vec![Act::Fit(0)];}
                let beats = self.detect_beats();
                let secs = self.shared.secs().unwrap_or(0.0);
                if secs > 0.0 {
                    self.hint = format!("Length estimate: {:.2} BPM ({beats} beats; uses project tempo)", f64::from(beats) * 60.0 / secs);
                }
            }
            Cmd::Properties => {
                self.hint = self.with_sample(|sv| view::hint(&Target::WaveInfo, &self.vals, &self.view, sv, 0.0, 0.0));
            }
            Cmd::Spectrum => self.view.spectrum = !self.view.spectrum,
            Cmd::Multichannel => self.view.multichannel = !self.view.multichannel,
            Cmd::Zoom(command)=>self.zoom_wave(command),
            Cmd::Recent(p) => return vec![Act::Load(p)],
            Cmd::Browse => return vec![Act::OpenDialog],
        }
        vec![Act::Repaint]
    }

    /// Whole beats the loaded sample lasts at the host tempo (at least 1).
    fn detect_beats(&self) -> i32 {
        let secs = self.shared.secs().unwrap_or(0.0);
        ((secs * self.shared.tempo() / 60.0).round() as i32).clamp(1, (params::TIME_BARS * 4.0) as i32)
    }

    /// A typed value for `id`. A box left as it opened changes nothing; a text several values show keeps the current
    /// value or the default when it shows it (`type_in_tie`).
    pub fn typed(&mut self, id: &str, text: &str) {
        if text.trim() == self.value_text(id).trim() {
            return;
        }
        let frames = self.params.frames.load(Ordering::Relaxed) as f32;
        let typed = if matches!(id, "loop_start" | "loop_end") {
            text.trim().split_whitespace().next().and_then(|n| n.parse::<f32>().ok()).map(|n| (n / frames.max(1.0)).clamp(0.0, 1.0))
        } else {
            parse_value(&self.vals, id, text)
        };
        let Some(v) = typed.map(|n| type_in_tie(&self.vals, id, text, n)) else { return };
        if v == self.vals.norm(id) {
            return;
        }
        self.stretch_touch(id);
        self.edit(id, v);
        self.hint_for(id);
    }

    /// The current value as text for the type-in box.
    pub fn value_text(&self, id: &str) -> String {
        self.vals.text(id)
    }

    /// Updates the lit keys from the engine and the held key. True when they changed.
    pub fn refresh_lit(&mut self) -> bool {
        let mut lit = self.shared.sounding_keys();
        if let Some((k, _)) = self.held {
            if !lit.contains(&i32::from(k)) {
                lit.push(i32::from(k));
            }
        }
        lit.sort_unstable();
        if lit != self.view.lit {
            self.view.lit = lit;
            true
        } else {
            false
        }
    }
}

/// `OS_DEBUG` set: log editor events to stderr.
pub fn debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("OS_DEBUG").is_some())
}

/// Labels of a choice list.
pub fn list_labels(id: &str) -> &'static [&'static str] {
    match id {
        "declick" => params::DECLICK,
        "ts_mode" => params::STRETCH,
        "f_type" => params::FILTERS,
        _ => &[],
    }
}

/// The knobs an envelope node edits: horizontal first.
fn env_point_ids(p: &str, i: u8) -> Vec<String> {
    let id = |s: &str| format!("{p}_{s}");
    match i {
        0 => vec![id("delay")],
        1 => vec![id("att")],
        2 => vec![id("hold")],
        3 => vec![id("dec"), id("sus")],
        _ => vec![id("rel")],
    }
}

/// Recently loaded samples (newest first), `sampler-history.txt` in the user folder.
pub fn history() -> Vec<String> {
    history_file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| t.lines().filter(|l| !l.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}

fn history_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    os_paths::user_file("sampler-history.txt")
}

pub fn remember(path: &str) {
    let Some(f) = history_file() else { return };
    let mut h = history();
    h.retain(|p| p != path);
    h.insert(0, path.to_string());
    h.truncate(12);
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(f, h.join("\n"));
}

/// A 16-bit PCM (clipboard) or 32-bit float WAV file of a sample.
pub fn wav_bytes(s: &os_engine::Sample, float: bool) -> Vec<u8> {
    let n = s.frames();
    let (bits, fmt) = if float { (32u16, 3u16) } else { (16, 1) };
    let bpf = 2 * u32::from(bits / 8);
    let data = n as u32 * bpf;
    let mut v = Vec::with_capacity(44 + data as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&fmt.to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&s.rate.to_le_bytes());
    v.extend_from_slice(&(s.rate * bpf).to_le_bytes());
    v.extend_from_slice(&(bpf as u16).to_le_bytes());
    v.extend_from_slice(&bits.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data.to_le_bytes());
    for i in 0..n {
        for x in [s.left[i], s.right[i]] {
            if float {
                v.extend_from_slice(&x.to_le_bytes());
            } else {
                v.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
            }
        }
    }
    v
}

/// Where pasted audio is kept so the plugin state can name it.
pub fn paste_path() -> Option<PathBuf> {
    let d = os_paths::user_file("samples")?;
    std::fs::create_dir_all(&d).ok()?;
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    Some(d.join(format!("Pasted audio {t}.wav")))
}

/// The shown sample, held for one paint or hint: the played sample in memory (else the loaded file decoded), or the
/// played sample on disk (Keep on disk) with the editor's summary of it and the frames of a zoomed-in view.
pub enum Shown {
    None,
    Ram(Arc<os_engine::Sample>, Option<Arc<view::Peaks>>),
    Disk { played: Arc<Played>, summary: Option<Arc<Summary>>, near: Option<Arc<Near>> },
}

impl Shown {
    /// What `shared` shows in view `st`; `near` keeps a zoomed-in view's frames of a sample on disk between paints
    /// (`None`: the summary only).
    pub fn of(shared: &Arc<Shared>, st: &ViewState, near: Option<&mut NearCache>) -> Shown {
        if let Some(played) = shared.on_disk() {
            let summary = shared.summary();
            let near = near.and_then(|c| c.get(shared.raw_version.load(Ordering::Acquire), st, &played));
            return Shown::Disk { played, summary, near };
        }
        let s = shared.processed.lock().ok().and_then(|p| p.as_ref().and_then(|p| p.sample.clone()));
        match s.or_else(|| shared.raw.lock().ok().and_then(|r| r.clone())) {
            Some(s) => {
                let peaks = near.map(|cache| cache.ram_peaks(&s));
                Shown::Ram(s, peaks)
            },
            None => {
                if let Some(cache) = near { *cache = NearCache::default(); }
                Shown::None
            },
        }
    }

    pub fn wave(&self) -> Option<Wave<'_>> {
        match self {
            Shown::None => None,
            Shown::Ram(s, peaks) => {
                let mut wave = Wave::of(s);
                wave.stereo = peaks.as_ref().map(|p| p.stereo);
                wave.near.peaks = peaks.as_deref();
                wave.whole.peaks = peaks.as_deref();
                Some(wave)
            },
            Shown::Disk { played, summary, near } => {
                let whole = summary.as_ref().map_or(Frames::NONE, |s| Frames { left: &s.left, right: &s.right, first: 0, step: s.step, peaks: Some(&s.peaks) });
                let near = near.as_ref().map_or(whole, |n| Frames { left: &n.left, right: &n.right, first: n.first, step: 1, peaks: None });
                let stereo = summary.as_ref().map_or(played.disk().layout().channels > 1, |s| s.stereo);
                Some(Wave { frames: played.frames(), rate: played.rate(), stereo: Some(stereo), on_disk: true, near, whole })
            }
        }
    }

    /// The spectrum picture of the visible range (a sample on disk: read from its file).
    pub fn spectrum<'c>(&self, cache: &'c mut SpectrumCache, version: u64, st: &ViewState) -> Option<(usize, usize, &'c [u32])> {
        match self {
            Shown::None => None,
            Shown::Ram(s, _) => Some(cache.get(version, st, s)),
            Shown::Disk { played, .. } => {
                let (n, rate) = (played.frames(), played.rate());
                Some(cache.get_with(version, st, n, |v0, vl, w, h| view::spectrogram_by(n, rate, v0, vl, w, h, |start, mid| disk_mid(played, start, mid))))
            }
        }
    }

    /// The tones of colourful waveforms (a sample on disk: from its summary, once made).
    pub fn tones<'c>(&'c self, cache: &'c mut ToneCache, version: u64) -> Option<&'c os_dsp::tone::Tones> {
        match self {
            Shown::None => None,
            Shown::Ram(s, _) => Some(cache.get(version, s)),
            Shown::Disk { summary, .. } => summary.as_ref().map(|s| &s.tones),
        }
    }
}

/// The mid of frames `start ..` of a sample on disk (silence outside it).
fn disk_mid(p: &Played, start: i64, mid: &mut [f32]) {
    let k = mid.len();
    let skip = usize::try_from(-start).unwrap_or(0).min(k);
    let (mut l, mut r) = (vec![0.0f32; k], vec![0.0f32; k]);
    p.disk().read_frames(start.max(0) as usize, &mut l[skip..], &mut r[skip..]);
    for (i, m) in mid.iter_mut().enumerate() {
        *m = if i < skip { 0.0 } else { 0.5 * (l[i] + r[i]) };
    }
}

/// Frames of a zoomed-in view of a sample on disk: `left[i]` is frame `first + i`.
pub struct Near {
    first: usize,
    left: Vec<f32>,
    right: Vec<f32>,
}

/// The zoomed-in view's frames of a sample on disk, read from its file when the view moves.
#[derive(Default)]
pub struct NearCache {
    key: Option<(u64, usize, usize)>,
    near: Option<Arc<Near>>,
    // Keep identity without retaining the audio when Keep on disk releases it.
    ram: Option<(std::sync::Weak<os_engine::Sample>, Arc<view::Peaks>)>,
}

impl NearCache {
    fn ram_peaks(&mut self, sample: &Arc<os_engine::Sample>) -> Arc<view::Peaks> {
        self.near = None;
        self.key = None;
        if let Some((cached, peaks)) = &self.ram {
            if std::ptr::eq(cached.as_ptr(), Arc::as_ptr(sample)) { return peaks.clone(); }
        }
        let peaks = Arc::new(view::Peaks::of(sample));
        self.ram = Some((Arc::downgrade(sample), peaks.clone()));
        peaks
    }
    /// The widest view whose frames are read: wider views draw the summary.
    pub const MAX: usize = 1 << 16;

    fn get(&mut self, version: u64, st: &ViewState, played: &Played) -> Option<Arc<Near>> {
        self.ram = None;
        let n = played.frames();
        let (v0, vl) = view::wave_range(st, n);
        if vl > Self::MAX as f64 {
            return None;
        }
        let first = (v0.floor().max(0.0) as usize).min(n);
        let end = ((v0 + vl).ceil().max(0.0) as usize + 2).min(n);
        let key = (version, first, end);
        if self.key != Some(key) {
            let k = end.saturating_sub(first);
            let (mut left, mut right) = (vec![0.0; k], vec![0.0; k]);
            played.disk().read_frames(first, &mut left, &mut right);
            self.near = Some(Arc::new(Near { first, left, right }));
            self.key = Some(key);
        }
        self.near.clone()
    }
}

/// Cached spectrum picture of the waveform panel.
#[derive(Default)]
pub struct SpectrumCache {
    key: Option<(u64, u64, u64)>,
    pub px: Vec<u32>,
    pub w: usize,
    pub h: usize,
}

impl SpectrumCache {
    pub fn get(&mut self, version: u64, st: &ViewState, s: &os_engine::Sample) -> (usize, usize, &[u32]) {
        self.get_with(version, st, s.frames(), |v0, vl, w, h| view::spectrogram(s, v0, vl, w, h))
    }

    /// The picture of a sample of `n` frames, `make` drawing frames `v0 .. v0 + vl` at `w` x `h` when the view moved.
    pub fn get_with(&mut self, version: u64, st: &ViewState, n: usize, make: impl FnOnce(f64, f64, usize, usize) -> Vec<u32>) -> (usize, usize, &[u32]) {
        let key = (version, st.wave_start.to_bits(), st.wave_len.to_bits());
        if self.key != Some(key) {
            let area = view::wave_area();
            let (w, h) = ((area.w as usize / 2).max(1), (area.h as usize / 2).max(1));
            let (v0, vl) = view::wave_range(st, n);
            self.px = make(v0, vl, w, h);
            self.w = w;
            self.h = h;
            self.key = Some(key);
        }
        (self.w, self.h, &self.px)
    }
}

/// The shown sample's tones for colourful waveforms, analysed once per sample version (spec: ui/settings-choices.md
/// "Display: Colorful waveforms (2026-10-16)").
#[derive(Default)]
pub struct ToneCache {
    key: Option<u64>,
    tones: os_dsp::tone::Tones,
}

impl ToneCache {
    pub fn get(&mut self, version: u64, s: &os_engine::Sample) -> &os_dsp::tone::Tones {
        if self.key != Some(version) {
            self.tones = os_dsp::tone::Tones::analyse_stereo(&s.left, &s.right, s.rate);
            self.key = Some(version);
        }
        &self.tones
    }
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    use nih_plug::prelude::GuiContext;
    use os_plugkit::Opener;
    use os_theme::Palette;
    use os_ui::kit::menu::{self as kmenu, MenuStyle};
    use os_ui::Canvas;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, ClientToScreen, CreateFontW, DeleteObject, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, SetDIBitsToDevice, UpdateWindow, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
    };
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
    use windows_sys::Win32::System::Ole::CF_WAVE;
    use windows_sys::Win32::UI::Controls::{EM_SETSEL, WM_MOUSELEAVE};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_MENU, VK_RETURN, VK_SHIFT, VK_UP};
    use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, ShellExecuteW, HDROP};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    use super::{source_tempo_code, Act, Btn, Cmd, Logic, MenuDef, Mods, NearCache, Shown, SpectrumCache, ToneCache};
    use crate::params::SamplerParams;
    use crate::view::{self, SampleView, ViewState};
    use crate::Shared;

    const TIMER: usize = 1;
    const WM_CHANGED: u32 = WM_APP + 1;

    struct Win {
        hwnd: HWND,
        canvas: Canvas,
        buf: Vec<u32>,
        crop: Vec<u32>,
        scale: f32,
        size: (u32, u32),
        params: Arc<SamplerParams>,
        shared: Arc<Shared>,
        logic: Logic,
        palette: Palette,
        spectrum: SpectrumCache,
        tones: ToneCache,
        near: NearCache,
        /// `os_theme::waves::generation()` at the last paint: the host's colourful waveforms setting changed since.
        last_waves: u64,
        last_sig: u64,
        last_view: ViewState,
        last_ver: u64,
        last_hint: String,
        /// Cursor held here (screen px) during a knob drag.
        lock: Option<POINT>,
        tracking: bool,
        slot: Arc<AtomicIsize>,
    }

    /// Owns the window; dropping it closes the editor.
    pub struct Handle(isize, Arc<AtomicIsize>);

    // SAFETY: the handle is only an HWND value; the wrapper drops it on the GUI thread.
    unsafe impl Send for Handle {}

    impl Drop for Handle {
        fn drop(&mut self) {
            self.1.store(0, Ordering::Release);
            unsafe { DestroyWindow(self.0 as HWND) };
        }
    }

    pub fn post_changed(hwnd: isize) {
        if hwnd != 0 {
            unsafe { PostMessageW(hwnd as HWND, WM_CHANGED, 0, 0) };
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// One class per DLL instance: the name carries this module's address so two Lemon Studio plugins never share it.
    fn class_name(kind: &str) -> Vec<u16> {
        wide(&format!("LemonSampler{kind}{:x}", wndproc as *const () as usize))
    }

    fn register(kind: &str, proc_: WNDPROC) -> Vec<u16> {
        let class = class_name(kind);
        unsafe {
            let wc = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: proc_,
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc);
        }
        class
    }

    pub fn open(parent: *mut c_void, scale: f32, params: Arc<SamplerParams>, shared: Arc<Shared>, ctx: Arc<dyn GuiContext>, slot: Arc<AtomicIsize>) -> Handle {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let size = ((view::EDITOR_W as f32 * scale).round() as u32, (view::EDITOR_H as f32 * scale).round() as u32);
        let full = ((view::W as f32 * scale).round() as u32, (view::H as f32 * scale).round() as u32);
        unsafe {
            let class = register("View", Some(wndproc));
            let canvas = Canvas::new(full.0, full.1, scale).expect("canvas");
            let win = Box::new(Win {
                hwnd: std::ptr::null_mut(),
                canvas,
                buf: vec![0; (full.0 * full.1) as usize],
                crop: Vec::new(),
                scale,
                size: full,
                logic: Logic::new(params.clone(), shared.clone(), Some(ctx)),
                params,
                shared,
                palette: os_plugkit::palette(),
                spectrum: SpectrumCache::default(),
                tones: ToneCache::default(),
                near: NearCache::default(),
                last_waves: 0,
                last_sig: 0,
                last_view: ViewState::default(),
                last_ver: 0,
                last_hint: String::new(),
                lock: None,
                tracking: false,
                slot: slot.clone(),
            });
            let title = wide("ML Sampler");
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                0,
                0,
                size.0 as i32,
                size.1 as i32,
                parent as HWND,
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                Box::into_raw(win) as *const c_void,
            );
            slot.store(hwnd as isize, Ordering::Release);
            DragAcceptFiles(hwnd, 1);
            SetTimer(hwnd, TIMER, 30, None);
            Handle(hwnd as isize, slot)
        }
    }

    unsafe fn state(hwnd: HWND) -> Option<&'static mut Win> {
        let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Win;
        if p.is_null() { None } else { Some(unsafe { &mut *p }) }
    }

    fn mods() -> Mods {
        let down = |vk: u16| unsafe { GetKeyState(i32::from(vk)) } < 0;
        Mods { ctrl: down(VK_CONTROL), shift: down(VK_SHIFT), alt: down(VK_MENU) }
    }

    fn xy(l: LPARAM) -> (i32, i32) {
        ((l & 0xffff) as u16 as i16 as i32, ((l >> 16) & 0xffff) as u16 as i16 as i32)
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if msg == WM_NCCREATE {
                let cs = lp as *const CREATESTRUCTW;
                let w = (*cs).lpCreateParams as *mut Win;
                (*w).hwnd = hwnd;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, w as isize);
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            if msg == WM_NCDESTROY {
                let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Win;
                if !p.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    (*p).slot.store(0, Ordering::Release);
                    drop(Box::from_raw(p));
                }
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            let Some(w) = state(hwnd) else { return DefWindowProcW(hwnd, msg, wp, lp) };
            if msg == os_hostlink::message() {
                return w.host_link(wp, lp);
            }
            match msg {
                WM_PAINT => {
                    w.paint();
                    0
                }
                WM_ERASEBKGND => 1,
                WM_TIMER | WM_CHANGED => {
                    w.poll();
                    0
                }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN => {
                    SetFocus(hwnd);
                    let (x, y) = w.mouse(lp);
                    let btn = match msg {
                        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => Btn::Right,
                        WM_MBUTTONDOWN => Btn::Middle,
                        _ => Btn::Left,
                    };
                    let acts = w.logic.down(x, y, btn, mods(), msg == WM_LBUTTONDBLCLK);
                    if w.logic.dragging() && w.lock.is_none() {
                        SetCapture(hwnd);
                    }
                    w.run(acts);
                    0
                }
                WM_MOUSEMOVE => {
                    if !w.tracking {
                        let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                        TrackMouseEvent(&mut tme);
                        w.tracking = true;
                    }
                    if let Some(anchor) = w.lock {
                        // Held cursor: the movement since the last event, then back to the anchor.
                        let mut p = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut p);
                        let (dx, dy) = (p.x - anchor.x, p.y - anchor.y);
                        if dx != 0 || dy != 0 {
                            SetCursorPos(anchor.x, anchor.y);
                            let acts = w.logic.delta(dx as f32 / w.scale, dy as f32 / w.scale, mods());
                            w.run(acts);
                        }
                        return 0;
                    }
                    let (x, y) = w.mouse(lp);
                    let acts = w.logic.moved(x, y, mods());
                    w.run_hover(acts);
                    0
                }
                WM_MOUSELEAVE => {
                    w.tracking = false;
                    if w.lock.is_none() && !w.logic.dragging() {
                        let acts = w.logic.leave();
                        w.run(acts);
                    }
                    0
                }
                WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                    let acts = w.logic.up(Btn::Left);
                    w.unlock();
                    ReleaseCapture();
                    w.run(acts);
                    0
                }
                WM_CAPTURECHANGED => {
                    // Another window took the mouse (not this one capturing again): end the drag.
                    if w.logic.dragging() && lp as HWND != hwnd {
                        if let Some(super::Drag::Wave { moved, .. }) = &mut w.logic.drag { *moved = false; }
                        w.unlock();
                        let acts = w.logic.up(Btn::Left);
                        w.run(acts);
                    }
                    0
                }
                WM_KILLFOCUS => 0,
                WM_MOUSEWHEEL => {
                    // Wheel positions are screen coordinates.
                    let mut r: RECT = std::mem::zeroed();
                    GetWindowRect(hwnd, &mut r);
                    let (sx, sy) = xy(lp);
                    let (x, y) = w.to_view((sx - r.left) as f32, (sy - r.top) as f32);
                    let acts = w.logic.windows_wheel(x, y, wp, mods());
                    w.run(acts);
                    0
                }
                WM_KEYDOWN => {
                    let acts = w.logic.key(wp as u32, mods());
                    if acts.is_empty() {
                        return DefWindowProcW(hwnd, msg, wp, lp);
                    }
                    w.run(acts);
                    0
                }
                WM_DROPFILES => {
                    let drop = wp as HDROP;
                    let mut buf = vec![0u16; 1024];
                    let n = DragQueryFileW(drop, 0, buf.as_mut_ptr(), buf.len() as u32) as usize;
                    DragFinish(drop);
                    if n > 0 {
                        let path = String::from_utf16_lossy(&buf[..n]);
                        w.run(vec![Act::Load(path)]);
                    }
                    0
                }
                WM_DESTROY => {
                    KillTimer(hwnd, TIMER);
                    w.unlock();
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }

    impl Win {
        /// Top of the shown crop in the painted frame: the strip row is left out when the host draws it.
        fn crop_y(&self) -> u32 {
            if self.logic.hosted { view::HOSTED_CROP_Y } else { view::CROP_Y }
        }

        /// Editor content size in logical px.
        fn content(&self) -> (u32, u32) {
            (view::EDITOR_W, if self.logic.hosted { view::HOSTED_EDITOR_H } else { view::EDITOR_H })
        }

        fn to_view(&self, x: f32, y: f32) -> (f32, f32) {
            (x / self.scale + view::CROP_X as f32, y / self.scale + self.crop_y() as f32)
        }

        /// Window-client pixels to painted-frame coordinates (the editor is a crop of the painted frame).
        fn mouse(&self, l: LPARAM) -> (f32, f32) {
            let (x, y) = xy(l);
            self.to_view(x as f32, y as f32)
        }

        /// Screen position of a painted-frame point.
        fn screen(&self, x: f32, y: f32) -> (i32, i32) {
            let mut p = POINT { x: ((x - view::CROP_X as f32) * self.scale) as i32, y: ((y - self.crop_y() as f32) * self.scale) as i32 };
            unsafe { ClientToScreen(self.hwnd, &mut p) };
            (p.x, p.y)
        }

        fn invalidate(&self) {
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }

        fn unlock(&mut self) {
            if let Some(p) = self.lock.take() {
                unsafe {
                    SetCursorPos(p.x, p.y);
                    while ShowCursor(1) < 0 {}
                }
            }
        }

        /// Timer / parameter change: expire confirmed overlay values, refresh the lit keys, keep the processed sample
        /// current, repaint when anything shown changed.
        fn poll(&mut self) {
            if self.canvas.sync_stock_editor_theme() { self.invalidate(); }
            let palette=super::menu_palette(&os_theme::current());
            if self.palette!=palette {self.palette=palette;self.invalidate();}
            let mut dirty=self.logic.sync_view_preferences(crate::show_wave_controls());
            dirty |= self.logic.vals.expire();
            dirty |= self.logic.refresh_lit();
            if self.shared.stale(&self.params) {
                self.shared.precompute_async(&self.params);
            }
            let sig = self.logic.vals.signature();
            let ver = self.shared.version();
            let waves = os_theme::waves::generation() != self.last_waves;
            if dirty || waves || sig != self.last_sig || ver != self.last_ver || self.logic.view != self.last_view || self.logic.hint != self.last_hint {
                self.invalidate();
            }
            if self.logic.hint != self.last_hint {
                self.last_hint = self.logic.hint.clone();
                // Tell the host its hint line changed (hosted mode).
                if self.logic.hosted {
                    os_hostlink::to_host(self.hwnd as isize, os_hostlink::Cmd::Changed, 0);
                }
            }
            if self.logic.take_edit() && self.logic.hosted {
                os_hostlink::to_host(self.hwnd as isize, os_hostlink::Cmd::Edited, 0);
            }
        }

        /// Hover moves repaint only when the look under the mouse could change.
        fn run_hover(&mut self, acts: Vec<super::Act>) {
            let only_repaint = acts.iter().all(|a| *a == Act::Repaint);
            if only_repaint && !self.logic.dragging() {
                let hover_changed = self.hover_target() != self.last_hover();
                if !hover_changed && self.logic.hint == self.last_hint {
                    return;
                }
            }
            self.run(acts);
        }

        fn hover_target(&self) -> Option<view::Target> {
            let (x, y) = self.logic.view.mouse?;
            self.logic.hits.iter().rev().find(|h| h.r.contains(x, y)).map(|h| h.t.clone())
        }

        fn last_hover(&self) -> Option<view::Target> {
            let (x, y) = self.last_view.mouse?;
            self.logic.hits.iter().rev().find(|h| h.r.contains(x, y)).map(|h| h.t.clone())
        }

        fn run(&mut self, acts: Vec<Act>) {
            let mut repaint = false;
            for a in acts {
                match a {
                    Act::Repaint => repaint = true,
                    Act::Lock => unsafe {
                        let mut p = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut p);
                        self.lock = Some(p);
                        let n = ShowCursor(0);
                        if super::debug() {
                            eprintln!("[lemon-sampler] lock at {},{} (cursor count {n})", p.x, p.y);
                        }
                        if n >= 0 {
                            while ShowCursor(0) >= 0 {}
                        }
                        if GetCapture() != self.hwnd {
                            SetCapture(self.hwnd);
                        }
                    },
                    Act::Menu(req, x, y) => {
                        let def = self.logic.menu(&req);
                        let (sx, sy) = self.screen(x, y);
                        if let Some(cmd) = popup(self.hwnd, sx, sy, &def, &super::menu_palette(&os_theme::current()), self.scale) {
                            let acts = self.logic.pick(&req, cmd, x, y);
                            self.run(acts);
                        }
                        repaint = true;
                    }
                    Act::SourceTempo(x,y) => {
                        let (sx,sy)=self.screen(x,y);
                        if let Some(t)=type_in(self.hwnd,sx,sy,&format!("{:.2}",self.shared.tempo()),self.scale){
                            if let Some(code)=source_tempo_code(&t){os_hostlink::to_host(self.hwnd as isize,os_hostlink::Cmd::SampleFit,code);}else{self.logic.hint="Enter a source tempo between 20 and 400 BPM".into();}
                        }
                        repaint=true;
                    }
                    Act::Fit(code) => {os_hostlink::to_host(self.hwnd as isize,os_hostlink::Cmd::SampleFit,code);}
                    Act::TypeIn(id, x, y) => {
                        let (sx, sy) = self.screen(x, y);
                        let cur = self.logic.value_text(&id);
                        if let Some(t) = type_in(self.hwnd, sx, sy, &cur, self.scale) {
                            self.logic.typed(&id, &t);
                        }
                        repaint = true;
                    }
                    Act::Automate(id) => {
                        // The host makes the clip (spec: plugins/host-link.md); the index is the parameter's list position.
                        let i = nih_plug::params::Params::param_map(&*self.params).iter().position(|(p, _, _)| *p == id);
                        if let Some(i) = i {
                            os_hostlink::to_host(self.hwnd as isize, os_hostlink::Cmd::Automate, i as isize);
                        }
                    }
                    Act::Note(k, v, on) => {
                        let ans = os_hostlink::to_host(self.hwnd as isize, os_hostlink::Cmd::Note, os_hostlink::pack_note(k, v, on));
                        if ans != 1 {
                            if let Ok(mut q) = self.shared.previews.lock() {
                                q.push((k, f32::from(v) / 127.0, on));
                            }
                        }
                    }
                    Act::OpenDialog => {
                        if os_hostlink::to_host(self.hwnd as isize,os_hostlink::Cmd::BrowseSample,0)!=1 && let Some(path) = file_dialog(self.hwnd, false) {
                            self.load(&path);
                        }
                        repaint = true;
                    }
                    Act::Load(p) => {
                        self.load(&p);
                        repaint = true;
                    }
                    Act::Clear => {
                        self.shared.clear(self.logic.raw());
                        repaint = true;
                    }
                    Act::Reload => {
                        let p = self.params.sample_path.read().map(|p| p.clone()).unwrap_or_default();
                        if !p.is_empty() {
                            self.load(&p);
                        }
                        repaint = true;
                    }
                    Act::SaveAs => {
                        let s = self.shared.whole();
                        if let (Some(s), Some(path)) = (s, file_dialog(self.hwnd, true)) {
                            let path = if path.to_ascii_lowercase().ends_with(".wav") { path } else { format!("{path}.wav") };
                            self.logic.hint = match std::fs::write(&path, super::wav_bytes(&s, true)) {
                                Ok(()) => format!("Saved {path}"),
                                Err(e) => format!("Could not save: {e}"),
                            };
                        }
                        repaint = true;
                    }
                    Act::Locate => {
                        if os_hostlink::to_host(self.hwnd as isize,os_hostlink::Cmd::BrowseSample,1)==1 {continue;}
                        let p = self.params.sample_path.read().map(|p| p.clone()).unwrap_or_default();
                        if !p.is_empty() {
                            let args = wide(&format!("/select,\"{p}\""));
                            let exe = wide("explorer.exe");
                            let op = wide("open");
                            unsafe { ShellExecuteW(self.hwnd, op.as_ptr(), exe.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
                        }
                    }
                    Act::CopyAudio => {
                        if let Some(s) = self.shared.whole() {
                            set_clipboard_wave(self.hwnd, &super::wav_bytes(&s, false));
                            self.logic.hint = "Audio copied to the clipboard".into();
                            repaint = true;
                        }
                    }
                    Act::PasteAudio => {
                        if let (Some(bytes), Some(path)) = (clipboard_wave(self.hwnd), super::paste_path()) {
                            if std::fs::write(&path, bytes).is_ok() {
                                self.load(&path.to_string_lossy());
                            }
                        }
                        repaint = true;
                    }
                }
            }
            if repaint {
                self.invalidate();
            }
        }

        fn load(&mut self, path: &str) {
            match self.shared.load(path, self.logic.raw()) {
                Ok(()) => {
                    super::remember(path);
                    self.logic.view.wave_start = 0.0;
                    self.logic.view.wave_len = 1.0;
                    self.logic.hint = format!("Loaded {}", path.rsplit(['/', '\\']).next().unwrap_or(path));
                }
                Err(e) => self.logic.hint = e,
            }
        }

        /// Answers the host (spec `plugins/host-link.md`). Unknown commands return 0.
        unsafe fn host_link(&mut self, wp: WPARAM, lp: LPARAM) -> LRESULT {
            use os_hostlink::{Cmd, PageIcon};
            let Some(cmd) = Cmd::from_usize(wp) else { return 0 };
            match cmd {
                Cmd::Hello => {
                    if !self.logic.hosted {
                        self.logic.hosted = true;
                        // Shrink to the content below the strip row; the host asks for the size next.
                        let (cw, ch) = self.content();
                        let px = |v: u32| (v as f32 * self.scale).round() as i32;
                        unsafe {
                            SetWindowPos(self.hwnd, std::ptr::null_mut(), 0, 0, px(cw), px(ch), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                        }
                        self.invalidate();
                    }
                    os_hostlink::VERSION as LRESULT
                }
                Cmd::PageCount => 2,
                Cmd::PageIcon => match lp {
                    0 => PageIcon::Sample as LRESULT,
                    _ => PageIcon::Envelope as LRESULT,
                },
                Cmd::GetPage => LRESULT::from(self.logic.view.tab),
                Cmd::SetPage => {
                    self.logic.view.tab = if lp <= 0 { 0 } else { 1 };
                    self.invalidate();
                    LRESULT::from(self.logic.view.tab)
                }
                Cmd::Metrics => {
                    let (cw, ch) = self.content();
                    os_hostlink::pack_size(cw, ch)
                }
                Cmd::Hint => {
                    if lp != 0 {
                        // SAFETY: the host passes a `HintBuf` of its own process (spec: host-link.md).
                        unsafe { &mut *(lp as *mut os_hostlink::HintBuf) }.set(&self.logic.hint);
                    }
                    1
                }
<<<<<<< HEAD
                Cmd::Edited | Cmd::StateEdit | Cmd::SampleFit | Cmd::BrowseSample | Cmd::Changed | Cmd::Note | Cmd::Automate | Cmd::Audio | Cmd::Resizable | Cmd::SetSize | Cmd::Notes => 0,
||||||| 1e1823b5
                Cmd::StateEdit | Cmd::SampleFit | Cmd::BrowseSample | Cmd::Changed | Cmd::Note | Cmd::Automate | Cmd::Audio | Cmd::Resizable | Cmd::SetSize => 0,
=======
                Cmd::SidechainMenu | Cmd::SidechainStep | Cmd::StateEdit | Cmd::SampleFit | Cmd::BrowseSample | Cmd::Changed | Cmd::Note | Cmd::Automate | Cmd::Audio | Cmd::Resizable | Cmd::SetSize => 0,
>>>>>>> ml-new
            }
        }

        fn paint(&mut self) {
            self.canvas.sync_stock_editor_theme();
            self.palette=super::menu_palette(&os_theme::current());
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(self.hwnd, &mut ps);
                let path = self.params.sample_path.read().map(|p| p.clone()).unwrap_or_default();
                let shown = Shown::of(&self.shared, &self.logic.view, Some(&mut self.near));
                let bits = (self.shared.bits.load(Ordering::Relaxed) & 0x1ff) as u16;
                let ver = self.shared.version();
                let spectrum = if self.logic.view.spectrum { shown.spectrum(&mut self.spectrum, ver, &self.logic.view) } else { None };
                // Colourful waveforms, as the host has them.
                self.last_waves = os_theme::waves::generation();
                let waves = os_theme::waves::current();
                let tones = if waves.on() { shown.tones(&mut self.tones, ver) } else { None };
                let sv = SampleView { sample: shown.wave(), path: &path, bits, spectrum, tones: tones.map(|t| (t, &*waves)) };
                let hint = if self.logic.hosted { String::new() } else { self.logic.hint.clone() };
                let hits = view::paint(&mut self.canvas, &self.palette, &self.logic.vals, &self.logic.view, &sv, &hint, self.logic.hosted);
                self.logic.hits = hits;
                self.last_sig = self.logic.vals.signature();
                self.last_view = self.logic.view.clone();
                self.last_ver = ver;
                // Show the editor area: the painted frame minus FL's border.
                let (ox, oy) = ((view::CROP_X as f32 * self.scale).round() as usize, (self.crop_y() as f32 * self.scale).round() as usize);
                let (cw, ch) = self.content();
                let (w, h) = ((cw as f32 * self.scale).round() as u32, (ch as f32 * self.scale).round() as u32);
                let (w, h) = (w.min(self.size.0 - ox as u32), h.min(self.size.1 - oy as u32));
                let full = self.size.0 as usize;
                self.buf.resize(full * self.size.1 as usize, 0);
                self.canvas.copy_to_xrgb(&mut self.buf);
                self.crop.clear();
                for row in oy..oy + h as usize {
                    self.crop.extend_from_slice(&self.buf[row * full + ox..row * full + ox + w as usize]);
                }
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                SetDIBitsToDevice(hdc, 0, 0, w, h, 0, 0, 0, h, self.crop.as_ptr() as *const c_void, &bmi, DIB_RGB_COLORS);
                EndPaint(self.hwnd, &ps);
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Popup menus: an owned popup window painted with `kit::menu`, run modally until a pick or a cancel.

    struct Pop {
        canvas: Canvas,
        items: Vec<os_ui::kit::menu::MenuItem>,
        layout: kmenu::MenuLayout,
        style: MenuStyle,
        hover: Option<usize>,
        current: Option<usize>,
        palette: Palette,
        scale: f32,
        buf: Vec<u32>,
    }

    enum PopRes {
        Pick(Cmd),
        Cancel,
        /// The mouse went back to the parent menu.
        Back,
    }

    unsafe extern "system" fn pop_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if msg == WM_PAINT {
                let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Pop;
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !p.is_null() {
                    let pop = &mut *p;
                    pop.canvas.begin_frame(None);
                    kmenu::paint(&mut pop.canvas, &pop.palette, &pop.items, &pop.layout, pop.style, 0.0, 0.0, pop.hover, pop.current);
                    let (w, h) = ((pop.layout.w * pop.scale).ceil() as u32, (pop.layout.h * pop.scale).ceil() as u32);
                    pop.buf.resize((w * h) as usize, 0);
                    pop.canvas.sync_stock_editor_theme();
                    pop.canvas.copy_to_xrgb(&mut pop.buf);
                    let mut bmi: BITMAPINFO = std::mem::zeroed();
                    bmi.bmiHeader = BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w as i32,
                        biHeight: -(h as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..std::mem::zeroed()
                    };
                    SetDIBitsToDevice(hdc, 0, 0, w, h, 0, 0, 0, h, pop.buf.as_ptr() as *const c_void, &bmi, DIB_RGB_COLORS);
                }
                EndPaint(hwnd, &ps);
                return 0;
            }
            if msg == WM_ERASEBKGND {
                return 1;
            }
            if msg == WM_MOUSEACTIVATE {
                return MA_NOACTIVATE as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }

    /// Work area of the monitor at a screen point.
    fn work_area(x: i32, y: i32) -> RECT {
        unsafe {
            let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            mi.rcWork
        }
    }

    /// Shows a menu at screen (`x`, `y`); the picked entry's command.
    fn popup(owner: HWND, x: i32, y: i32, def: &MenuDef, pal: &Palette, scale: f32) -> Option<Cmd> {
        match popup_at(owner, x, y, def, pal, scale, None) {
            PopRes::Pick(c) => Some(c),
            _ => None,
        }
    }

    /// Tests that click at random set `LEMONSAMPLER_NO_MODAL`: menus, type-in boxes and file dialogs then return nothing
    /// instead of running a modal loop.
    fn no_modal() -> bool {
        std::env::var_os("LEMONSAMPLER_NO_MODAL").is_some()
    }

    fn popup_at(owner: HWND, x: i32, y: i32, def: &MenuDef, pal: &Palette, scale: f32, parent: Option<Opener>) -> PopRes {
        if no_modal() {
            return PopRes::Cancel;
        }
        unsafe {
            let class = register("Popup", Some(pop_proc));
            let mut measure = Canvas::new(8, 8, scale).expect("canvas");
            let layout = kmenu::layout(&mut measure, &def.items, def.style);
            let (w, h) = ((layout.w * scale).ceil() as i32, (layout.h * scale).ceil() as i32);
            let wa = work_area(x, y);
            let mut px = x;
            let mut py = y;
            if px + w > wa.right {
                px = match parent {
                    Some(p) => p.menu[0] - w,
                    None => wa.right - w,
                };
            }
            if py + h > wa.bottom {
                py = (wa.bottom - h).max(wa.top);
            }
            let pop = Box::new(Pop {
                canvas: Canvas::new(w.max(1) as u32, h.max(1) as u32, scale).expect("canvas"),
                items: def.items.clone(),
                layout,
                style: def.style,
                hover: None,
                current: def.current,
                palette: pal.clone(),
                scale,
                buf: Vec::new(),
            });
            let root = GetAncestor(owner, GA_ROOT);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                px,
                py,
                w,
                h,
                root,
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            let pop = Box::into_raw(pop);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, pop as isize);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetCapture(hwnd);
            let rect = RECT { left: px, top: py, right: px + w, bottom: py + h };
            let menu = [px, py, px + w, py + h];
            let opened = Instant::now();
            let mut start = POINT { x: 0, y: 0 };
            GetCursorPos(&mut start);
            let mut moved = false;
            let item_at = |pop: &Pop, sx: i32, sy: i32| -> Option<usize> {
                let (lx, ly) = ((sx - px) as f32 / scale, (sy - py) as f32 / scale);
                pop.layout.item_at(&pop.items, lx, ly)
            };
            let inside = |r: &RECT, sx: i32, sy: i32| sx >= r.left && sx < r.right && sy >= r.top && sy < r.bottom;
            let result = 'run: loop {
                let mut msg: MSG = std::mem::zeroed();
                if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                    PostQuitMessage(msg.wParam as i32);
                    break PopRes::Cancel;
                }
                if GetCapture() != hwnd && msg.message != WM_PAINT && msg.message != WM_TIMER {
                    SetCapture(hwnd);
                }
                let mut cur = POINT { x: 0, y: 0 };
                GetCursorPos(&mut cur);
                match msg.message {
                    WM_MOUSEMOVE => {
                        if (cur.x - start.x).abs() + (cur.y - start.y).abs() > 2 {
                            moved = true;
                        }
                        if parent.is_some_and(|p| p.takes_back(menu, (cur.x, cur.y))) {
                            break 'run PopRes::Back;
                        }
                        let hov = if inside(&rect, cur.x, cur.y) { item_at(&*pop, cur.x, cur.y) } else { None };
                        let hov = hov.filter(|&i| def.items[i].clickable());
                        if hov != (*pop).hover {
                            (*pop).hover = hov;
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            UpdateWindow(hwnd);
                        }
                        // Submenu: opens while its row is hovered, until the pointer moves on to another row of this menu.
                        if let Some((i, sub)) = hov.and_then(|i| Some((i, def.sub(i)?))) {
                            let row = (&(*pop).layout.rows)[i];
                            let sx = px + ((row.x + row.w) * scale) as i32 - 2;
                            let sy = py + (row.y * scale) as i32 - 2;
                            match popup_at(owner, sx, sy, sub, pal, scale, Some(Opener::new(menu, row, scale))) {
                                PopRes::Pick(c) => break 'run PopRes::Pick(c),
                                PopRes::Cancel => break 'run PopRes::Cancel,
                                PopRes::Back => {
                                    SetCapture(hwnd);
                                }
                            }
                        }
                    }
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => {
                        if !inside(&rect, cur.x, cur.y) {
                            break 'run PopRes::Cancel;
                        }
                        moved = true;
                    }
                    WM_LBUTTONUP | WM_RBUTTONUP => {
                        // The release of the click that opened the menu does not pick.
                        if !moved && opened.elapsed().as_millis() < 400 {
                            continue;
                        }
                        if inside(&rect, cur.x, cur.y) {
                            if let Some(i) = item_at(&*pop, cur.x, cur.y) {
                                if def.items[i].clickable() && def.sub(i).is_none() {
                                    break 'run PopRes::Pick(def.cmds[i].clone());
                                }
                            }
                        }
                    }
                    WM_KEYDOWN | WM_SYSKEYDOWN => {
                        let vk = msg.wParam as u16;
                        if vk == VK_ESCAPE {
                            break 'run PopRes::Cancel;
                        }
                        let n = def.items.len();
                        if vk == VK_DOWN || vk == VK_UP {
                            let mut i = (*pop).hover.or((*pop).current).map_or(if vk == VK_DOWN { n - 1 } else { 0 }, |i| i);
                            for _ in 0..n {
                                i = if vk == VK_DOWN { (i + 1) % n } else { (i + n - 1) % n };
                                if def.items[i].clickable() {
                                    break;
                                }
                            }
                            (*pop).hover = Some(i);
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                        } else if vk == VK_RETURN {
                            if let Some(i) = (*pop).hover {
                                if def.items[i].clickable() && def.sub(i).is_none() {
                                    break 'run PopRes::Pick(def.cmds[i].clone());
                                }
                            }
                        }
                    }
                    WM_CANCELMODE | WM_ACTIVATEAPP => break 'run PopRes::Cancel,
                    _ => {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            };
            ReleaseCapture();
            DestroyWindow(hwnd);
            drop(Box::from_raw(pop));
            result
        }
    }

    /// A small edit box at screen (`x`, `y`) for "Type in value"; Enter accepts, Esc or a click elsewhere cancels.
    fn type_in(owner: HWND, x: i32, y: i32, text: &str, scale: f32) -> Option<String> {
        if no_modal() {
            return None;
        }
        unsafe {
            let class = wide("EDIT");
            let init = wide(text);
            let (w, h) = ((140.0 * scale) as i32, (22.0 * scale) as i32);
            let root = GetAncestor(owner, GA_ROOT);
            let edit = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class.as_ptr(),
                init.as_ptr(),
                WS_POPUP | WS_BORDER | ES_AUTOHSCROLL as u32,
                x,
                y,
                w,
                h,
                root,
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            if edit.is_null() {
                return None;
            }
            let face = wide("Segoe UI");
            let font = CreateFontW(-(14.0 * scale) as i32, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 5, 0, face.as_ptr());
            SendMessageW(edit, WM_SETFONT, font as WPARAM, 1);
            ShowWindow(edit, SW_SHOW);
            SetForegroundWindow(edit);
            SetFocus(edit);
            SendMessageW(edit, EM_SETSEL, 0, -1);
            let result = loop {
                let mut msg: MSG = std::mem::zeroed();
                if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                    PostQuitMessage(msg.wParam as i32);
                    break None;
                }
                if msg.message == WM_KEYDOWN && msg.wParam as u16 == VK_RETURN {
                    let mut buf = vec![0u16; 256];
                    let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32) as usize;
                    break Some(String::from_utf16_lossy(&buf[..n]));
                }
                if msg.message == WM_KEYDOWN && msg.wParam as u16 == VK_ESCAPE {
                    break None;
                }
                if matches!(msg.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN) && msg.hwnd != edit {
                    break None;
                }
                if GetFocus() != edit && msg.message == WM_KEYDOWN {
                    break None;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            };
            DestroyWindow(edit);
            DeleteObject(font);
            SetFocus(owner);
            result
        }
    }

    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;

    fn file_dialog(owner: HWND, save: bool) -> Option<String> {
        if no_modal() {
            return None;
        }
        let mut file = vec![0u16; 1024];
        let filter: Vec<u16> = if save { "WAV files\0*.wav\0\0" } else { "Audio files\0*.wav;*.flac;*.ogg;*.wv;*.aif;*.aiff;*.mp3;*.m4a;*.rx2;*.rex;*.rcy\0All files\0*.*\0\0" }
            .encode_utf16()
            .collect();
        let title = wide(if save { "Save sample as" } else { "Open sample" });
        unsafe {
            let mut ofn: OPENFILENAMEW = std::mem::zeroed();
            ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
            ofn.hwndOwner = owner;
            ofn.lpstrFilter = filter.as_ptr();
            ofn.lpstrFile = file.as_mut_ptr();
            ofn.nMaxFile = file.len() as u32;
            ofn.lpstrTitle = title.as_ptr();
            ofn.Flags = OFN_NOCHANGEDIR | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
            let ok = if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) };
            if ok == 0 {
                return None;
            }
        }
        let end = file.iter().position(|&c| c == 0).unwrap_or(file.len());
        Some(String::from_utf16_lossy(&file[..end]))
    }

    fn set_clipboard_wave(owner: HWND, bytes: &[u8]) {
        unsafe {
            if OpenClipboard(owner) == 0 {
                return;
            }
            EmptyClipboard();
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if !h.is_null() {
                let p = GlobalLock(h) as *mut u8;
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
                    GlobalUnlock(h);
                    SetClipboardData(u32::from(CF_WAVE), h);
                }
            }
            CloseClipboard();
        }
    }

    fn clipboard_wave(owner: HWND) -> Option<Vec<u8>> {
        unsafe {
            if OpenClipboard(owner) == 0 {
                return None;
            }
            let h = GetClipboardData(u32::from(CF_WAVE));
            let out = if h.is_null() {
                None
            } else {
                let size = GlobalSize(h);
                let p = GlobalLock(h) as *const u8;
                let v = (!p.is_null()).then(|| std::slice::from_raw_parts(p, size).to_vec());
                GlobalUnlock(h);
                v
            };
            CloseClipboard();
            out
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod gui {
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    use nih_plug::prelude::GuiContext;
    use os_hostlink::{Cmd, PageIcon, Peer};
    use os_plugkit::gui::{self as px, Button, Input, Window};
    use os_theme::Palette;
    use os_ui::Canvas;

    use super::{source_tempo_code, Act, Btn, Logic, Mods, NearCache, Shown, SpectrumCache, ToneCache};
    use crate::params::SamplerParams;
    use crate::view::{self, SampleView, ViewState};
    use crate::Shared;

    /// What the copy / paste audio shortcuts and menu entries say on Linux: no audio clipboard there yet.
    #[cfg(not(target_os = "macos"))]
    const NO_AUDIO_CLIPBOARD: &str = "Audio on the clipboard: not available yet on Linux";

    /// The editor on its GUI thread.
    struct Ed {
        win: Window,
        canvas: Canvas,
        buf: Vec<u32>,
        crop: Vec<u32>,
        scale: f32,
        size: (u32, u32),
        params: Arc<SamplerParams>,
        shared: Arc<Shared>,
        logic: Logic,
        palette: Palette,
        spectrum: SpectrumCache,
        tones: ToneCache,
        near: NearCache,
        /// `os_theme::waves::generation()` at the last paint: the host's colourful waveforms setting changed since.
        last_waves: u64,
        last_sig: u64,
        last_view: ViewState,
        last_ver: u64,
        last_hint: String,
        dirty: bool,
        /// The host link: the host finds the editor by the window it gave it (spec: plugins/host-link.md).
        link: Arc<Peer>,
        /// The page as last agreed with the host.
        last_page: usize,
    }

    pub fn open(parent: px::Parent, scale: f32, params: Arc<SamplerParams>, shared: Arc<Shared>, ctx: Arc<dyn GuiContext>, slot: &px::Slot) -> Option<px::EditorThread> {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let px = move |v: u32| (v as f32 * scale).round() as u32;
        // Two pages (sample, envelopes); joined, the editor is what lies below the strip row.
        let wake = slot.clone();
        let link = Peer::register(parent as u64, vec![PageIcon::Sample, PageIcon::Envelope], (view::EDITOR_W, view::HOSTED_EDITOR_H), move || px::notify(&wake));
        let peer = link.clone();
        let thread = px::spawn(parent, (px(view::EDITOR_W), px(view::EDITOR_H)), slot, move |win| {
            let full = (px(view::W), px(view::H));
            let Ok(canvas) = Canvas::new(full.0, full.1, scale) else { return };
            let logic = Logic::new(params.clone(), shared.clone(), Some(ctx));
            let ed = Ed {
                win,
                canvas,
                buf: Vec::new(),
                crop: Vec::new(),
                scale,
                size: full,
                params,
                shared,
                logic,
                palette: os_plugkit::palette(),
                spectrum: SpectrumCache::default(),
                tones: ToneCache::default(),
                near: NearCache::default(),
                last_waves: 0,
                last_sig: 0,
                last_view: ViewState::default(),
                last_ver: 0,
                last_hint: String::new(),
                dirty: true,
                link: peer,
                last_page: 0,
            };
            // Sample files dropped on the editor load (as on Windows).
            #[cfg(target_os = "macos")]
            ed.win.accept_files();
            ed.run();
        });
        if thread.is_none() {
            link.unregister();
        }
        thread
    }

    impl Drop for Ed {
        /// The editor closes: the host no longer finds it.
        fn drop(&mut self) {
            self.link.unregister();
        }
    }

    fn btn(b: Button) -> Btn {
        match b {
            Button::Left => Btn::Left,
            Button::Right => Btn::Right,
            Button::Middle => Btn::Middle,
        }
    }

    impl Ed {
        fn run(mut self) {
            loop {
                #[cfg(not(target_os = "macos"))]
                let Some(input) = self.win.next() else { break };
                #[cfg(target_os = "macos")]
                let Some(input) = self.next_macos_input() else { break };
                match input {
                    Input::Expose => self.dirty = true,
                    Input::Tick => self.poll(),
                    Input::Down { x, y, btn: b, dbl } => {
                        let (x, y) = self.to_view(x, y);
                        let acts = self.logic.down(x, y, btn(b), self.mods(), dbl && b == Button::Left);
                        self.act(acts);
                    }
                    Input::Move { x, y } => {
                        let (x, y) = self.to_view(x, y);
                        let acts = self.logic.moved(x, y, self.mods());
                        self.act_hover(acts);
                    }
                    Input::Delta { dx, dy } => {
                        let acts = self.logic.delta(dx / self.scale, dy / self.scale, self.mods());
                        self.act(acts);
                    }
                    Input::Up { .. } => {
                        self.win.unlock();
                        let acts = self.logic.up(Btn::Left);
                        self.act(acts);
                    }
                    Input::Leave => {
                        if !self.win.locked() && !self.logic.dragging() {
                            let acts = self.logic.leave();
                            self.act(acts);
                        }
                    }
                    Input::Wheel { x, y, notches } => {
                        let (x, y) = self.to_view(x, y);
                        let acts = self.logic.wheel(x, y, notches, self.mods());
                        self.act(acts);
                    }
                    // The logic takes Windows key codes: letters are their upper case.
                    Input::Key { text: Some(c), .. } if c.is_ascii_alphabetic() => {
                        let acts = self.logic.key(u32::from(c.to_ascii_uppercase()), self.mods());
                        self.act(acts);
                    }
                    Input::Key { .. } => {}
                    // A sample file dropped on the editor (macOS so far).
                    Input::Drop { path } => self.act(vec![Act::Load(path)]),
                }
                if self.dirty && self.win.idle() {
                    self.paint();
                }
            }
        }

        #[cfg(target_os = "macos")]
        fn next_macos_input(&mut self) -> Option<Input> {
            loop {
                match self.win.next_with_magnification()? {
                    px::GestureInput::Standard(input) => return Some(input),
                    px::GestureInput::Magnify { x, y, scale } => {
                        let (x, y) = self.to_view(x, y);
                        let acts = self.logic.magnify(x, y, scale);
                        self.act(acts);
                        if self.dirty && self.win.idle() { self.paint(); }
                    }
                }
            }
        }

        fn mods(&self) -> Mods {
            let (ctrl, shift, alt) = self.win.mods();
            Mods { ctrl, shift, alt }
        }

        /// Top of the shown crop in the painted frame: the strip row is left out when the host draws it.
        fn crop_y(&self) -> u32 {
            if self.logic.hosted { view::HOSTED_CROP_Y } else { view::CROP_Y }
        }

        /// Editor content size in logical px.
        fn content(&self) -> (u32, u32) {
            (view::EDITOR_W, if self.logic.hosted { view::HOSTED_EDITOR_H } else { view::EDITOR_H })
        }

        /// Window device px to painted-frame coordinates (the editor is a crop of the painted frame).
        fn to_view(&self, x: f32, y: f32) -> (f32, f32) {
            (x / self.scale + view::CROP_X as f32, y / self.scale + self.crop_y() as f32)
        }

        /// Screen position of a painted-frame point.
        fn screen(&self, x: f32, y: f32) -> (i32, i32) {
            self.win.to_root(((x - view::CROP_X as f32) * self.scale) as i32, ((y - self.crop_y() as f32) * self.scale) as i32)
        }

        /// Timer / parameter change: expire confirmed overlay values, refresh the lit keys, keep the processed sample
        /// current, repaint when anything shown changed.
        fn poll(&mut self) {
            if self.canvas.sync_stock_editor_theme() { self.dirty = true; }
            let palette=super::menu_palette(&os_theme::current());
            if self.palette!=palette {self.palette=palette;self.dirty=true;}
            let mut dirty=self.logic.sync_view_preferences(crate::show_wave_controls());
            dirty |= self.logic.vals.expire();
            dirty |= self.logic.refresh_lit();
            if self.shared.stale(&self.params) {
                self.shared.precompute_async(&self.params);
            }
            let sig = self.logic.vals.signature();
            let ver = self.shared.version();
            let waves = os_theme::waves::generation() != self.last_waves;
            if dirty || waves || sig != self.last_sig || ver != self.last_ver || self.logic.view != self.last_view || self.logic.hint != self.last_hint {
                self.dirty = true;
            }
            if self.logic.hint != self.last_hint {
                self.last_hint.clone_from(&self.logic.hint);
                // The host shows the hint in its title bar (hosted mode).
                self.link.set_hint(&self.logic.hint);
                self.link.to_host(Cmd::Changed, 0);
            }
            if self.logic.take_edit() {
                self.link.to_host(Cmd::Edited, 0);
            }
            self.sync_link();
        }

        /// Follows the host link: joining the strip (the editor shrinks to the content below the strip row, which the
        /// host now draws) and the host's page; a page the editor switched to itself goes to the host.
        fn sync_link(&mut self) {
            if self.link.hosted() && !self.logic.hosted {
                self.logic.hosted = true;
                let (cw, ch) = self.content();
                let px = |v: u32| (v as f32 * self.scale).round() as u32;
                self.win.resize(px(cw), px(ch));
                self.dirty = true;
            }
            let page = self.link.page();
            if page != self.last_page {
                self.logic.view.tab = u8::from(page > 0);
                self.last_page = page;
                self.dirty = true;
            } else if usize::from(self.logic.view.tab) != page {
                self.last_page = usize::from(self.logic.view.tab);
                self.link.set_page(self.last_page);
                self.link.to_host(Cmd::Changed, 0);
            }
        }

        /// Hover moves repaint only when the look under the mouse could change.
        fn act_hover(&mut self, acts: Vec<Act>) {
            let only_repaint = acts.iter().all(|a| *a == Act::Repaint);
            if only_repaint && !self.logic.dragging() && self.hover_target() == self.last_hover() && self.logic.hint == self.last_hint {
                return;
            }
            self.act(acts);
        }

        fn hover_target(&self) -> Option<view::Target> {
            let (x, y) = self.logic.view.mouse?;
            self.logic.hits.iter().rev().find(|h| h.r.contains(x, y)).map(|h| h.t.clone())
        }

        fn last_hover(&self) -> Option<view::Target> {
            let (x, y) = self.last_view.mouse?;
            self.logic.hits.iter().rev().find(|h| h.r.contains(x, y)).map(|h| h.t.clone())
        }

        fn act(&mut self, acts: Vec<Act>) {
            for a in acts {
                match a {
                    Act::Repaint => self.dirty = true,
                    Act::Lock => self.win.lock(),
                    Act::Menu(req, x, y) => {
                        let def = self.logic.menu(&req);
                        let (sx, sy) = self.screen(x, y);
                        if let Some(cmd) = self.win.popup(sx, sy, &def.kit(), &super::menu_palette(&os_theme::current()), self.scale) {
                            let acts = self.logic.pick(&req, cmd, x, y);
                            self.act(acts);
                        }
                        self.dirty = true;
                    }
                    Act::SourceTempo(x,y) => {
                        let (sx,sy)=self.screen(x,y);
                        if let Some(t)=self.win.type_in(sx,sy,&format!("{:.2}",self.shared.tempo()),self.scale){
                            if let Some(code)=source_tempo_code(&t){self.link.to_host(os_hostlink::Cmd::SampleFit,code);}else{self.logic.hint="Enter a source tempo between 20 and 400 BPM".into();}
                        }
                        self.dirty=true;
                    }
                    Act::Fit(code) => {self.link.to_host(os_hostlink::Cmd::SampleFit,code);}
                    Act::TypeIn(id, x, y) => {
                        let (sx, sy) = self.screen(x, y);
                        let cur = self.logic.value_text(&id);
                        if let Some(t) = self.win.type_in(sx, sy, &cur, self.scale) {
                            self.logic.typed(&id, &t);
                        }
                        self.dirty = true;
                    }
                    Act::Automate(id) => {
                        // The host makes the clip (spec: plugins/host-link.md); the index is the parameter's list position.
                        let i = nih_plug::params::Params::param_map(&*self.params).iter().position(|(p, _, _)| *p == id);
                        if let Some(i) = i {
                            self.link.to_host(Cmd::Automate, i as isize);
                        }
                    }
                    // Hosted, the host plays the preview notes on its live stream; otherwise the plugin does.
                    Act::Note(k, v, on) => {
                        if self.link.to_host(Cmd::Note, os_hostlink::pack_note(k, v, on)) != 1 {
                            if let Ok(mut q) = self.shared.previews.lock() {
                                q.push((k, f32::from(v) / 127.0, on));
                            }
                        }
                    }
                    Act::OpenDialog => {
                        if self.link.to_host(Cmd::BrowseSample,0)!=1 && let Some(path) = file_dialog(&self.win, false) {
                            self.load(&path);
                        }
                        self.dirty = true;
                    }
                    Act::Load(p) => {
                        self.load(&p);
                        self.dirty = true;
                    }
                    Act::Clear => {
                        self.shared.clear(self.logic.raw());
                        self.dirty = true;
                    }
                    Act::Reload => {
                        let p = self.params.sample_path.read().map(|p| p.clone()).unwrap_or_default();
                        if !p.is_empty() {
                            self.load(&p);
                        }
                        self.dirty = true;
                    }
                    Act::SaveAs => {
                        let s = self.shared.whole();
                        if let (Some(s), Some(path)) = (s, file_dialog(&self.win, true)) {
                            let path = if path.to_ascii_lowercase().ends_with(".wav") { path } else { format!("{path}.wav") };
                            self.logic.hint = match std::fs::write(&path, super::wav_bytes(&s, true)) {
                                Ok(()) => format!("Saved {path}"),
                                Err(e) => format!("Could not save: {e}"),
                            };
                        }
                        self.dirty = true;
                    }
                    Act::Locate => {
                        if self.link.to_host(Cmd::BrowseSample,1)==1 {continue;}
                        // The sample's folder in the file manager (on macOS a Finder window with the sample picked).
                        let p = self.params.sample_path.read().map(|p| p.clone()).unwrap_or_default();
                        if let Some(dir) = std::path::Path::new(&p).parent().filter(|d| !p.is_empty() && d.is_dir()) {
                            #[cfg(target_os = "macos")]
                            let _ = (dir, std::process::Command::new("open").arg("-R").arg(&p).spawn());
                            #[cfg(not(target_os = "macos"))]
                            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
                        }
                    }
                    #[cfg(target_os = "macos")]
                    Act::CopyAudio => {
                        if let Some(s) = self.shared.whole() {
                            if self.win.copy_audio(super::wav_bytes(&s, false)) {
                                self.logic.hint = "Audio copied to the clipboard".into();
                            }
                        }
                        self.dirty = true;
                    }
                    #[cfg(target_os = "macos")]
                    Act::PasteAudio => {
                        if let (Some(bytes), Some(path)) = (self.win.paste_audio(), super::paste_path()) {
                            if std::fs::write(&path, bytes).is_ok() {
                                self.load(&path.to_string_lossy());
                            }
                        }
                        self.dirty = true;
                    }
                    #[cfg(not(target_os = "macos"))]
                    Act::CopyAudio | Act::PasteAudio => {
                        self.logic.hint = NO_AUDIO_CLIPBOARD.into();
                        self.dirty = true;
                    }
                }
            }
        }

        fn load(&mut self, path: &str) {
            match self.shared.load(path, self.logic.raw()) {
                Ok(()) => {
                    super::remember(path);
                    self.logic.view.wave_start = 0.0;
                    self.logic.view.wave_len = 1.0;
                    self.logic.hint = format!("Loaded {}", path.rsplit(['/', '\\']).next().unwrap_or(path));
                }
                Err(e) => self.logic.hint = e,
            }
        }

        fn paint(&mut self) {
            self.canvas.sync_stock_editor_theme();
            self.palette=super::menu_palette(&os_theme::current());
            self.dirty = false;
            let path = self.params.sample_path.read().map(|p| p.clone()).unwrap_or_default();
            let shown = Shown::of(&self.shared, &self.logic.view, Some(&mut self.near));
            let bits = (self.shared.bits.load(Ordering::Relaxed) & 0x1ff) as u16;
            let ver = self.shared.version();
            let spectrum = if self.logic.view.spectrum { shown.spectrum(&mut self.spectrum, ver, &self.logic.view) } else { None };
            // Colourful waveforms, as the host has them.
            self.last_waves = os_theme::waves::generation();
            let waves = os_theme::waves::current();
            let tones = if waves.on() { shown.tones(&mut self.tones, ver) } else { None };
            let sv = SampleView { sample: shown.wave(), path: &path, bits, spectrum, tones: tones.map(|t| (t, &*waves)) };
            let hint = if self.logic.hosted { String::new() } else { self.logic.hint.clone() };
            self.logic.hits = view::paint(&mut self.canvas, &self.palette, &self.logic.vals, &self.logic.view, &sv, &hint, self.logic.hosted);
            self.last_sig = self.logic.vals.signature();
            self.last_view = self.logic.view.clone();
            self.last_ver = ver;
            // Show the editor area: the painted frame minus FL's border.
            let (ox, oy) = ((view::CROP_X as f32 * self.scale).round() as usize, (self.crop_y() as f32 * self.scale).round() as usize);
            let (cw, ch) = self.content();
            let (w, h) = ((cw as f32 * self.scale).round() as u32, (ch as f32 * self.scale).round() as u32);
            let (w, h) = (w.min(self.size.0 - ox as u32), h.min(self.size.1 - oy as u32));
            let full = self.size.0 as usize;
            self.buf.resize(full * self.size.1 as usize, 0);
            self.canvas.copy_to_xrgb(&mut self.buf);
            self.crop.clear();
            for row in oy..oy + h as usize {
                self.crop.extend_from_slice(&self.buf[row * full + ox..row * full + ox + w as usize]);
            }
            self.win.blit(&self.crop, w, h);
        }
    }

    /// The open / save sample dialog: the desktop's own (through its portal on Linux; on macOS AppKit's, run on the main
    /// thread).
    fn file_dialog(win: &Window, save: bool) -> Option<String> {
        if os_plugkit::no_modal() {
            return None;
        }
        let path = win.dialog(move || {
            let d = rfd::FileDialog::new();
            if save {
                d.set_title("Save sample as").add_filter("WAV files", &["wav"]).save_file()
            } else {
                d.set_title("Open sample").add_filter("Audio files", &["wav", "flac", "ogg", "wv", "aif", "aiff", "mp3", "m4a", "rx2", "rex", "rcy"]).pick_file()
            }
        });
        path.flatten().map(|p| p.to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_light_panels_follow_host_and_keep_controls_and_parameters() {
        let mut l=logic(0);
        let signature=l.vals.signature();
        for design in os_theme::Design::ALL {
            for name in ["Moss Light","Umber Light","Peridot"] {
                let text=os_theme::presets::PRESETS.iter().find(|(n,_)|*n==name).unwrap().1;
                let host=os_theme::design::palette(design,Some(&os_theme::FlTheme::parse(text)));
                let palette=menu_palette(&host);
                assert_eq!(palette.window_body,host.window_body);
                for scale in [1.,1.5,2.] {
                    for tab in [0,1] {
                        for fx in [0,1] {
                            l.view.tab=tab;l.view.fx_page=fx;
                            let mut c=os_ui::Canvas::new((view::W as f32*scale)as u32,(view::H as f32*scale)as u32,scale).unwrap();
                            let sv=SampleView{sample:None,path:"synthetic.wav",bits:16,spectrum:None,tones:None};
                            let hits=view::paint(&mut c,&palette,&l.vals,&l.view,&sv,"",false);
                            let pixel=c.pixmap.pixel((2.*scale)as u32,(2.*scale)as u32).unwrap();
                            assert_eq!((pixel.red(),pixel.green(),pixel.blue()),(host.window_body.r,host.window_body.g,host.window_body.b),"{name} {design:?} {tab} {scale}");
                            assert!(hits.iter().any(|h|matches!(&h.t,Target::Knob(id)if id==if tab==0{"loop_start"}else{"f_cut"})));
                            if tab==0 {
                                let pixel=c.pixmap.pixel((17.*scale)as u32,(203.*scale)as u32).unwrap();
                                assert_eq!((pixel.red(),pixel.green(),pixel.blue()),(host.toolbar.r,host.toolbar.g,host.toolbar.b),"Content panel follows {name}");
                                assert!(hits.iter().any(|h|matches!(h.t,Target::FileOpen)));
                            } else {
                                assert!(hits.iter().any(|h|matches!(h.t,Target::RootReset)));
                                assert!(hits.iter().any(|h|matches!(h.t,Target::Key(_))),"keyboard remains available");
                            }
                            assert_eq!(l.vals.signature(),signature,"appearance must not edit the sound");
                        }
                    }
                }
            }
        }
        let base=os_plugkit::palette();
        assert_eq!(menu_palette(&base),base,"dark editor appearance is retained");
    }

    #[test]
    fn waveform_visible_zoom_and_sample_detail_are_view_only_and_hide_safely() {
        let mut l=logic(0);
        let sample=Arc::new(os_engine::Sample{rate:48000,left:vec![0.1;48000],right:vec![0.1;48000]});
        *l.shared.raw.lock().unwrap()=Some(sample.clone());
        l.params.frames.store(48000,Ordering::Relaxed);
        let signature=l.vals.signature();
        let paint=|l:&mut Logic| {
            let mut c=os_ui::Canvas::new(view::W,view::H,1.).unwrap();
            let sv=SampleView{sample:Some(Wave::of(&sample)),path:"synthetic.wav",bits:16,spectrum:None,tones:None};
            l.hits=view::paint(&mut c,&os_plugkit::palette(),&l.vals,&l.view,&sv,"",false);
        };
        paint(&mut l);
        for command in [1,-1,2,0] {
            let (x,y)=centre(&l,&Target::WaveZoom(command));
            let actions=l.down(x,y,Btn::Left,Mods::default(),false);l.up(Btn::Left);
            assert_eq!(actions,vec![Act::Repaint]);
            match command {1=>assert_eq!(l.view.wave_len,0.5),-1|0=>assert_eq!(l.view.wave_len,1.),2=>assert!((l.view.wave_len*48000.-f64::from(view::wave_area().w)).abs()<1e-6),_=>unreachable!()}
            assert_eq!(l.vals.signature(),signature);
            assert!(l.held.is_none(),"view controls do not audition or hold a note");
            paint(&mut l);
        }
        let def=l.menu(&MenuReq::Wave);
        assert!(def.cmds.iter().any(|cmd|matches!(cmd,Cmd::Zoom(2))));
        l.pick(&MenuReq::Wave,Cmd::Zoom(2),0.,0.);
        let range=(l.view.wave_start,l.view.wave_len);
        assert!(l.sync_view_preferences(false));paint(&mut l);
        assert!(l.hits.iter().all(|h|!matches!(h.t,Target::WaveZoom(_))));
        assert!(l.menu(&MenuReq::Wave).cmds.iter().all(|cmd|!matches!(cmd,Cmd::Zoom(_))));
        assert_eq!((l.view.wave_start,l.view.wave_len),range,"hiding controls preserves the view");
        assert_eq!(l.vals.signature(),signature);
        l.params.frames.store(4_000_000_000,Ordering::Relaxed);
        l.pick(&MenuReq::Wave,Cmd::Zoom(2),0.,0.);
        assert!((view::wave_range(&l.view,4_000_000_000).1-f64::from(view::wave_area().w)).abs()<1e-6,"long samples can reach genuine sample detail below the former 1e-6 rendering floor");
        assert!(l.view.wave_start>=0.&&l.view.wave_start+l.view.wave_len<=1.);
    }

    #[test]
    fn sampler_idle_preference_refresh_preserves_the_view_and_sound() {
        let mut l=logic(1);
        l.view.wave_start=0.25;l.view.wave_len=0.125;l.view.wave_controls=true;
        l.held=Some((60,100));
        let before=l.view.clone();let signature=l.vals.signature();
        assert!(l.sync_view_preferences(false),"the idle poll receives a repaint signal");
        assert!(!l.sync_view_preferences(false),"unchanged settings do not keep repainting");
        let mut expected=before.clone();expected.wave_controls=false;
        assert_eq!(l.view,expected);assert_eq!(l.held,Some((60,100)));
        assert_eq!(l.vals.signature(),signature);
        assert!(l.sync_view_preferences(true));assert_eq!(l.view,before);
        assert_eq!(l.vals.signature(),signature);
    }

    #[test]
    fn light_host_themes_reach_sampler_context_and_choice_menus() {
        use os_ui::kit::menu;
        let l = logic(0);
        let signature = l.vals.signature();
        for design in os_theme::Design::ALL {
            for name in ["Moss Light", "Umber Light", "Peridot"] {
                let text = os_theme::presets::PRESETS.iter().find(|(n,_)| *n == name).unwrap().1;
                let host = os_theme::design::palette(design, Some(&os_theme::FlTheme::parse(text)));
                assert!(host.menu_pop.hsl().2 > 0.5, "{name}");
                let chosen = menu_palette(&host);
                assert_eq!(chosen.menu_pop, host.menu_pop, "{name}: context menu must follow the light host");
                for request in [MenuReq::List("ts_mode".into()), MenuReq::Knob("ts_pitch".into()), MenuReq::Wave] {
                    let def = l.menu(&request);
                    for scale in [1., 1.5, 2.] {
                        let mut canvas = os_ui::Canvas::new(1200, 1200, scale).unwrap();
                        let layout = menu::layout(&mut canvas, &def.items, def.style);
                        menu::paint(&mut canvas, &chosen, &def.items, &layout, def.style, 0., 0., None, None);
                        let color = match def.style { MenuStyle::Context => host.menu_pop, MenuStyle::List => host.s(0x1d1e1f) };
                        let pixel = canvas.pixmap.pixel(((layout.w-4.)*scale) as u32, (3.*scale) as u32).unwrap();
                        assert_eq!((pixel.red(),pixel.green(),pixel.blue()), (color.r,color.g,color.b), "{name}: {:?} at {scale}", def.style);
                    }
                }
            }
        }
        assert_eq!(l.vals.signature(), signature, "menu appearance cannot edit the sound");
        assert_eq!(menu_palette(&os_plugkit::palette()), os_plugkit::palette(), "returning to dark restores the existing menu");
    }

    #[test]
    fn waveform_zoom_pan_overview_and_reset_are_view_only() {
        let mut l = logic(0);
        let signature = l.vals.signature();
        let area = view::wave_area();
        let (x,y) = (area.x + area.w*0.7, area.cy());
        let anchor = 0.7;
        assert_eq!(l.wheel(x,y,10.,Mods::default()), vec![Act::Repaint]);
        assert!(l.view.wave_len < 0.25);
        assert!((l.view.wave_start+anchor*l.view.wave_len-anchor).abs() < 1e-6, "zoom stays anchored at the pointer");
        let len=l.view.wave_len;let start=l.view.wave_start;
        l.wheel(x,y,1.,Mods { ctrl:true,..Mods::default() });
        assert_eq!(l.view.wave_len,len);
        assert!(l.view.wave_start<start);
        let ov=view::overview_track();
        l.down(ov.x+ov.w*0.3,ov.cy(),Btn::Left,Mods::default(),false);
        l.moved(ov.x+ov.w*0.5,ov.cy(),Mods::default());l.up(Btn::Left);
        assert!(l.view.wave_start>0.3 && l.view.wave_start<0.6);
        assert_eq!(l.view.wave_len,len);
        let (ax,ay)=centre(&l,&Target::WaveArrow(1));let start=l.view.wave_start;
        l.down(ax,ay,Btn::Left,Mods::default(),false);l.up(Btn::Left);
        assert!(l.view.wave_start>start);
        l.wheel(x,y,1000.,Mods::default());
        assert_eq!(l.view.wave_len,1e-4);
        assert!(l.view.wave_start>=0. && l.view.wave_start+l.view.wave_len<=1.);
        l.down(x,y,Btn::Left,Mods::default(),true);l.up(Btn::Left);
        assert_eq!((l.view.wave_start,l.view.wave_len),(0.,1.));
        assert_eq!(l.vals.signature(),signature,"zoom never changes sample trimming, loop points or DSP values");
        assert!(!l.dragging());
        let def=l.menu(&MenuReq::Wave);
        assert!(!def.items.is_empty(),"waveform right-click remains available");
    }

    #[test]
    fn waveform_pinch_anchors_the_pointer_and_excludes_other_controls() {
        let mut editor = logic(0);
        let settings = editor.vals.signature();
        let wave = view::wave_area();
        let x = wave.x + wave.w * 0.25;
        let y = wave.cy();
        assert_eq!(editor.magnify(x, y, 2.0), vec![Act::Repaint]);
        assert_eq!(editor.view.wave_len, 0.5);
        assert!((editor.view.wave_start - 0.125).abs() < 1e-6);
        assert_eq!(editor.magnify(x, y, 0.5), vec![Act::Repaint]);
        assert_eq!((editor.view.wave_start, editor.view.wave_len), (0., 1.));
        assert!(editor.magnify(x, y, f64::NAN).is_empty());

        let pinch = (120usize << 16) | 0x0008;
        assert_eq!(editor.windows_wheel(x, y, pinch, Mods::default()), vec![Act::Repaint]);
        let (start, zoom) = (editor.view.wave_start, editor.view.wave_len);
        assert!((start + zoom * 0.25 - 0.25).abs() < 1e-6);
        assert!(zoom < 1.0);
        editor.windows_wheel(x, y, pinch, Mods { ctrl: true, ..Mods::default() });
        assert_eq!(editor.view.wave_len, zoom);
        assert!(editor.view.wave_start < start, "physical Ctrl+wheel still pans");
        let (knob_x, knob_y) = centre(&editor, &Target::Knob("ts_pitch".into()));
        assert!(editor.windows_wheel(knob_x, knob_y, pinch, Mods::default()).is_empty());
        assert_eq!(editor.vals.signature(), settings);
    }

    #[test]
    fn waveform_peak_cache_reuses_unchanged_audio_and_drops_replaced_samples() {
        let sample = Arc::new(os_engine::Sample { rate: 48000, left: vec![0.1; 1000], right: vec![0.2; 1000] });
        let mut cache = NearCache::default();
        let first = cache.ram_peaks(&sample);
        assert_eq!(Arc::strong_count(&sample), 1, "the preview must not retain audio released by Keep on disk");
        assert!(Arc::ptr_eq(&first, &cache.ram_peaks(&sample)));
        let replacement = Arc::new(os_engine::Sample { rate: 48000, left: vec![0.8; 1000], right: vec![0.4; 1000] });
        let next = cache.ram_peaks(&replacement);
        assert!(!Arc::ptr_eq(&first, &next));
        assert_eq!(Arc::strong_count(&sample), 1, "old audio must not stay retained by the cache");
        assert_eq!(next.bins[0][0], (0.8, 0.8));
        let empty = Arc::new(Shared::default());
        assert!(matches!(Shown::of(&empty, &ViewState::default(), Some(&mut cache)), Shown::None));
        assert!(cache.ram.is_none());
        assert_eq!(Arc::strong_count(&replacement), 1, "clearing the file also releases its preview cache");
    }

    fn logic(tab: u8) -> Logic {
        let params = Arc::new(SamplerParams::default());
        let mut l = Logic::new(params, Arc::new(Shared::default()), None);
        l.view.tab = tab;
        l.view.sub = 4;
        paint(&mut l);
        l
    }

    fn paint(l: &mut Logic) {
        let mut c = os_ui::Canvas::new(view::W, view::H, 1.0).unwrap();
        let sv = SampleView { sample: None, path: "", bits: 16, spectrum: None, tones: None };
        l.hits = view::paint(&mut c, &os_plugkit::palette(), &l.vals, &l.view, &sv, "", false);
    }

    // spec: ui/settings-choices.md "Display: Colorful waveforms (2026-10-16)"
    /// With the host's colourful waveforms on, the waveform and its overview strip take the colours of the sample's
    /// tones (a 100 Hz sine in Multiband: orange-red); off, they keep their greys (only the panel's own marks are red).
    #[test]
    fn colourful_waveforms_colour_the_wave_and_the_overview() {
        use os_theme::waves::{Mode, Waves};
        let l = logic(0);
        let rate = 44100u32;
        let sine: Vec<f32> = (0..rate).map(|i| (std::f32::consts::TAU * 100.0 * i as f32 / rate as f32).sin() * 0.8).collect();
        let s = os_engine::Sample { rate, left: sine.clone(), right: sine };
        let tones = os_dsp::tone::Tones::analyse_stereo(&s.left, &s.right, s.rate);
        let waves = Waves::new(Mode::Multiband, &[]);
        let draw = |tones: Option<(&os_dsp::tone::Tones, &Waves)>| {
            let mut c = os_ui::Canvas::new(view::W, view::H, 1.0).unwrap();
            let sv = SampleView { sample: Some(Wave::of(&s)), path: "sine.wav", bits: 16, spectrum: None, tones };
            view::paint(&mut c, &os_plugkit::palette(), &l.vals, &l.view, &sv, "", false);
            let mut px = vec![0u32; (view::W * view::H) as usize];
            c.copy_to_xrgb(&mut px);
            px
        };
        let red = |px: &[u32], r: os_ui::Rect| {
            let (x0, y0) = (r.x.ceil() as u32, r.y.ceil() as u32);
            let (x1, y1) = (r.right().floor() as u32, r.bottom().floor() as u32);
            (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| {
                let v = px[(y * view::W + x) as usize];
                let (r, g, b) = ((v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff);
                r > g + 40 && r > b + 60
            }).count()
        };
        let (plain, colour) = (draw(None), draw(Some((&tones, &waves))));
        for (what, area) in [("waveform", view::wave_area()), ("overview", view::overview_track())] {
            let (before, after) = (red(&plain, area), red(&colour, area));
            assert!(after > before + 100, "{what}: {before} orange-red pixels grey, {after} coloured");
        }
    }

    fn centre(l: &Logic, t: &Target) -> (f32, f32) {
        let h = l.hits.iter().rev().find(|h| &h.t == t).unwrap_or_else(|| panic!("no hit {t:?}"));
        (h.r.cx(), h.r.cy())
    }

    #[test]
    fn knob_drags_lock_the_cursor_and_follow_the_measured_speeds() {
        let mut l = logic(0);
        let k = Target::Knob("start_offset".into());
        let (x, y) = centre(&l, &k);
        let acts = l.down(x, y, Btn::Left, Mods::default(), false);
        assert!(acts.contains(&Act::Lock));
        l.delta(0.0, -20.0, Mods::default());
        assert!((l.vals.norm("start_offset") - 0.01).abs() < 1e-5);
        // Ctrl: a quarter of the speed.
        l.delta(0.0, -20.0, Mods { ctrl: true, ..Mods::default() });
        assert!((l.vals.norm("start_offset") - 0.0125).abs() < 1e-5);
        l.up(Btn::Left);
        assert!(!l.dragging());
        // Middle click resets.
        l.down(x, y, Btn::Middle, Mods::default(), false);
        assert_eq!(l.vals.norm("start_offset"), 0.0);
        // Wheel: 8 px per notch over the knob's 2000 px.
        l.wheel(x, y, 1.0, Mods::default());
        assert!((l.vals.norm("start_offset") - 0.004).abs() < 1e-5);
        // Alt+wheel jumps to the end.
        l.wheel(x, y, 1.0, Mods { alt: true, ..Mods::default() });
        assert_eq!(l.vals.norm("start_offset"), 1.0);
    }

    #[test]
    fn greyed_out_controls_only_say_so() {
        let mut l = logic(0);
        for id in ["resample", "load_regions", "load_slices"] {
            let t = Target::Toggle(id.into());
            let v0 = l.vals.plain(id);
            let (x, y) = centre(&l, &t);
            for btn in [Btn::Left, Btn::Middle, Btn::Right] {
                l.down(x, y, btn, Mods::default(), false);
            }
            assert_eq!(l.vals.plain(id), v0, "{id}");
            assert!(l.hint.ends_with(": not available yet"), "{}", l.hint);
        }
        assert!(view::works(&Target::Toggle("loop_use".into())));
        // Keep on disk works (Lemon Studio): a click turns it on.
        let t = Target::Toggle("keep_disk".into());
        assert!(view::works(&t));
        let (x, y) = centre(&l, &t);
        l.down(x, y, Btn::Left, Mods::default(), false);
        assert_eq!(l.vals.plain("keep_disk"), 1.0);
        // The envelope presets menu has no presets yet.
        let mut l = logic(1);
        let (x, y) = centre(&l, &Target::EnvMenu);
        assert!(!l.down(x, y, Btn::Left, Mods::default(), false).iter().any(|a| matches!(a, Act::Menu(..))));
        assert_eq!(l.hint, "Channel envelope presets: not available yet");
    }

    #[test]
    fn stretch_pitch_snap_supports_drag_wheel_and_exact_input() {
        let mut l = logic(0);
        let target = Target::Knob("ts_pitch".into());
        let request = MenuReq::Knob("ts_pitch".into());
        let (x, y) = centre(&l, &target);
        let menu = l.menu(&request);
        assert!(menu.subs.iter().any(|(_, submenu)| submenu.cmds.iter()
            .any(|c| matches!(c, Cmd::PitchSnap(100)))));
        l.pick(&request, Cmd::PitchSnap(100), x, y);
        let cents = |l: &Logic| params::ts_cents(l.vals.norm("ts_pitch"));
        assert_eq!(l.pitch_step(), 100);
        l.down(x, y, Btn::Left, Mods::default(), false);
        for _ in 0..29 { l.delta(0., -1., Mods::default()); }
        l.up(Btn::Left);
        assert_eq!(cents(&l), 100.);
        l.typed("ts_pitch", "-123");
        assert_eq!(cents(&l), -123.);
        l.wheel(x, y, -1.0, Mods::default());
        assert_eq!(cents(&l), -200.);
        l.wheel(x, y, 4.0, Mods::default());
        assert_eq!(cents(&l), 200.);
        let reopened = Logic::new(l.params.clone(), l.shared.clone(), None);
        assert_eq!(reopened.pitch_step(), 100);
    }

    #[test]
    fn pitch_switches_resample_to_auto() {
        let mut l = logic(0);
        assert_eq!(l.vals.plain("ts_mode") as i32, 0);
        for id in ["ts_mul", "ts_time"] {
            let (x, y) = centre(&l, &Target::Knob(id.into()));
            l.wheel(x, y, 1.0, Mods::default());
            assert_eq!(l.vals.plain("ts_mode") as i32, 0, "{id} leaves Resample alone");
        }
        let (x, y) = centre(&l, &Target::Knob("ts_pitch".into()));
        l.wheel(x, y, 1.0, Mods::default());
        assert_eq!(l.vals.plain("ts_mode") as i32, params::STRETCH_AUTO);
    }

    // spec §5.6: Stretch and Stretch Pro picked with TIME off fit the sample to its own length at the host tempo.
    #[test]
    fn picking_a_realtime_method_sets_time_to_the_sample() {
        let shared = Arc::new(Shared::default());
        // 6.4 s at 130 BPM: 2662.4 / 192 beats, stored as 2662.
        *shared.raw.lock().unwrap() = Some(Arc::new(os_engine::Sample { rate: 1000, left: vec![0.0; 6400], right: vec![0.0; 6400] }));
        shared.set_tempo(130.0);
        let mut l = Logic::new(Arc::new(SamplerParams::default()), shared, None);
        paint(&mut l);
        let req = MenuReq::List("ts_mode".into());
        let time = |l: &Logic| params::time_file(params::time_steps(l.vals.norm("ts_time")));
        l.pick(&req, Cmd::Choice(3), 0.0, 0.0);
        assert_eq!(time(&l), 0.0, "e3 generic leaves TIME off");
        l.pick(&req, Cmd::Choice(1), 0.0, 0.0);
        assert!((time(&l) - 2662.0).abs() < 0.05, "{}", time(&l));
        // A TIME already set stays.
        l.pick(&MenuReq::Knob("ts_time".into()), Cmd::Time(16), 0.0, 0.0);
        l.pick(&req, Cmd::Choice(2), 0.0, 0.0);
        assert!((time(&l) - 768.0).abs() < 0.05, "{}", time(&l));
    }

    #[test]
    fn sampler_formant_shortcut_switches_to_stretch_pro_and_exposes_the_knob() {
        let mut l = logic(0);
        let target = Target::Set("ts_mode".into(), params::STRETCH_PRO as f32);
        for mode in [0, params::STRETCH_AUTO] {
            l.edit_plain("ts_mode", mode as f32);
            paint(&mut l);
            let (x, y) = centre(&l, &target);
            l.down(x, y, Btn::Left, Mods::default(), false);
            assert_eq!(l.vals.plain("ts_mode") as i32, params::STRETCH_PRO);
            paint(&mut l);
            centre(&l, &Target::Knob("ts_formant".into()));
        }
        l.edit_plain("ts_formant", -4.5);
        assert_eq!(l.vals.plain("ts_formant"), -4.5);
    }

    // spec §2.1, §2.2, §4: TIME counts bars:steps:ticks, its menu leaves the method alone, drags land on whole steps.
    #[test]
    fn time_knob_counts_bars_steps_and_ticks() {
        let mut l = logic(0);
        let req = MenuReq::Knob("ts_time".into());
        let steps = |l: &Logic| params::time_steps(l.vals.norm("ts_time"));
        l.pick(&req, Cmd::Time(4), 0.0, 0.0);
        assert_eq!(params::time_text(steps(&l)), "0:04:00", "1 beat");
        assert_eq!(l.vals.plain("ts_mode") as i32, 0, "a Resample channel stays Resample");
        assert_eq!(params::time_text(4.488 * 4.0), "1:01:23");
        l.typed("ts_time", "1:01:23");
        assert!((steps(&l) - (17.0 + 23.0 / 24.0)).abs() < 1e-3, "{}", steps(&l));
        // 16 px of single steps, then a bar per 36 px.
        l.pick(&req, Cmd::Time(0), 0.0, 0.0);
        let (x, y) = centre(&l, &Target::Knob("ts_time".into()));
        l.down(x, y, Btn::Left, Mods::default(), false);
        l.delta(0.0, -10.0, Mods::default());
        assert!((steps(&l) - 10.0).abs() < 1e-3);
        l.delta(0.0, -42.0, Mods::default());
        assert!((steps(&l) - 32.0).abs() < 1e-3, "two bars: {}", steps(&l));
        l.delta(0.0, -1.0, Mods::default());
        assert!((steps(&l) - 32.0).abs() < 1e-3, "on whole steps: {}", steps(&l));
        l.delta(0.0, -2.0, Mods::default());
        assert!((steps(&l) - 33.0).abs() < 1e-3, "{}", steps(&l));
        l.up(Btn::Left);
        // A stored time keeps its fractions.
        assert_eq!(params::time_from_file(params::time_file(17.5)), 17.5);
        assert!((params::time_steps(params::time_norm(1234.25)) - 1234.25).abs() < 0.01);
    }

    #[test]
    fn hosted_sampler_fit_menus_send_commands_without_local_parameter_edits(){
        let mut l=logic(0);l.hosted=true;
        let req=MenuReq::Knob("ts_time".into());let menu=l.menu(&req);
        for (label,code) in [("Make it fit",1),("Detect tempo",0),("Reset stretching",3)]{
            let i=menu.items.iter().position(|i|matches!(i,MenuItem::Item{label:shown,..} if shown==label)).unwrap();
            assert_eq!(l.pick(&req,menu.cmds[i].clone(),0.,0.),vec![Act::Fit(code)]);
        }
        assert_eq!(l.pick(&req,Cmd::Fit(2),12.,24.),vec![Act::SourceTempo(12.,24.)]);
        assert_eq!(source_tempo_code("126.5"),Some(1126500));assert_eq!(source_tempo_code("NaN"),None);
        let before=l.vals.norm("ts_time");
        assert_eq!(l.pick(&req,Cmd::Time(4),0.,0.),vec![Act::Fit(101)]);
        assert_eq!(l.pick(&req,Cmd::Time(32),0.,0.),vec![Act::Fit(1002)]);
        assert_eq!(l.pick(&MenuReq::Wave,Cmd::DetectTempo,0.,0.),vec![Act::Fit(0)]);
        assert_eq!(l.vals.norm("ts_time"),before);
    }

    #[test]
    fn sampler_envelope_division_scales_with_tempo_and_preserves_other_times() {
        use crate::params::Live;
        let mut l = logic(1);
        l.shared.set_tempo(90.0);
        let decay = time_knob_norm(0.33, true);
        l.edit("envvol_dec", decay);
        let request = MenuReq::Knob("envvol_att".into());
        let menu = l.menu(&request);
        let row = menu.items.iter().position(|item| matches!(item, MenuItem::Item { label, .. } if label == "Beat division")).unwrap();
        assert_eq!(menu.sub(row).unwrap().cmds.len(), LFO_BEAT_DENOMINATORS.len());
        l.pick(&request, Cmd::EnvDivision(4), 0.0, 0.0);
        assert!(l.params.env(1).tempo.live());
        for tempo in [90.0, 120.0, 162.0] {
            let attack = crate::envelope::knob_seconds(params::time_field(l.params.env(1).att.live())) * 120.0 / tempo;
            assert!((attack - 60.0 / tempo).abs() < 0.001);
        }
        let held = crate::envelope::fall_seconds(params::time_field(l.params.env(1).dec.live())) * 120.0 / 90.0;
        assert!((held - 0.33).abs() < 0.001, "{held}");
        assert!(!l.params.env(2).tempo.live());
    }

    #[test]
    fn sampler_lfo_beat_divisions_set_exact_relative_periods() {
        use crate::params::Live;
        let mut l = logic(1);
        let req = MenuReq::Knob("envvol_lfo_speed".into());
        let menu = l.menu(&req);
        let row = menu.items.iter().position(|item| matches!(item, MenuItem::Item { label, .. } if label == "Beat division")).unwrap();
        let commands = menu.sub(row).unwrap().cmds.clone();
        assert_eq!(commands.len(), LFO_BEAT_DENOMINATORS.len());
        for cmd in commands {
            let Cmd::LfoDivision(denominator) = cmd else { panic!("unexpected beat division") };
            l.pick(&req, Cmd::LfoDivision(denominator), 0.0, 0.0);
            assert!(l.params.env(1).lfo_tempo.live());
            for bpm in [80.0, 120.0, 162.0] {
                let rate = crate::lfo(l.params.env(1), bpm).hz;
                let expected = bpm / 60.0 * f64::from(denominator) / 4.0;
                assert!((rate - expected).abs() < 1e-8, "{denominator} at {bpm}: {rate}");
            }
        }
        let menu = l.menu(&MenuReq::Knob("gain".into()));
        assert!(!menu.items.iter().any(|item| matches!(item, MenuItem::Item { label, .. } if label == "Beat division")));
    }

    #[test]
    fn menus_and_typed_values() {
        let mut l = logic(1);
        let m = l.menu(&MenuReq::Knob("envpitch_att".into()));
        let set = m.items.iter().position(|i| matches!(i, MenuItem::Item { label, .. } if label == "Set")).expect("Set row");
        assert_eq!(m.sub(set).map(|s| s.items.len()), Some(9));
        let before = l.vals.norm("envpitch_att");
        l.pick(&MenuReq::Knob("envpitch_att".into()), Cmd::Steps(4), 0.0, 0.0);
        assert_ne!(l.vals.norm("envpitch_att"), before);
        // Copy / paste value.
        l.pick(&MenuReq::Knob("envpitch_att".into()), Cmd::CopyValue, 0.0, 0.0);
        l.pick(&MenuReq::Knob("envpitch_dec".into()), Cmd::PasteValue, 0.0, 0.0);
        assert_eq!(l.vals.norm("envpitch_dec"), l.vals.norm("envpitch_att"));
        // A time-stretch mode list has every mode.
        let modes = l.menu(&MenuReq::List("ts_mode".into()));
        assert_eq!(modes.cmds.iter().filter(|c| matches!(c, Cmd::Choice(_))).count(), params::STRETCH.len());
        l.typed("root", "C4");
        assert_eq!(l.vals.plain("root") as i32, 48);
        l.typed("ts_pitch", "-1200");
        assert!(l.vals.norm("ts_pitch").abs() < 1e-5);
    }

    #[test]
    fn keyboard_previews_and_sets_the_root() {
        let mut l = logic(1);
        let key = l.hits.iter().find_map(|h| match h.t {
            Target::Key(k) => Some((k, h.r)),
            _ => None,
        });
        let Some((k, r)) = key else { panic!("no keys") };
        let acts = l.down(r.cx(), r.bottom() - 2.0, Btn::Left, Mods::default(), false);
        assert!(acts.iter().any(|a| matches!(a, Act::Note(n, _, true) if i32::from(*n) == k)));
        let acts = l.up(Btn::Left);
        assert!(acts.iter().any(|a| matches!(a, Act::Note(_, _, false))));
        l.down(r.cx(), r.bottom() - 2.0, Btn::Right, Mods::default(), false);
        assert_eq!(l.vals.plain("root") as i32, k);
    }

    /// A press on the waveform plays the sample at its root note until the button is let go (issue #93); a double
    /// click still zooms out.
    #[test]
    fn waveform_press_previews_the_sample() {
        let mut l = logic(0);
        l.typed("root", "C4");
        let (x, y) = centre(&l, &Target::Wave(view::wave_area()));
        let acts = l.down(x, y, Btn::Left, Mods::default(), false);
        assert!(acts.contains(&Act::Note(48, 100, true)), "{acts:?}");
        l.moved(x + 30.0, y, Mods::default());
        assert!(l.up(Btn::Left).contains(&Act::Note(48, 0, false)));
        l.view.wave_len = 0.5;
        let acts = l.down(x, y, Btn::Left, Mods::default(), true);
        assert!(!acts.iter().any(|a| matches!(a, Act::Note(..))));
        assert_eq!(l.view.wave_len, 1.0);
    }

    #[test]
    fn envelope_graph_follows_the_measured_law() {
        let l = logic(1);
        // Defaults: nodes at x 19, 47, 75, 100, 127 (measured, spec §3).
        let eg = view::env_geom(&l.vals, "envvol", view::env_rect());
        let want = [46.5, 74.0, 99.0, 126.5];
        for (got, w) in eg.x[2..].iter().zip(want) {
            assert!((got - w).abs() < 1.2, "{:?}", eg.x);
        }
    }

    // spec §4: double click does not reset; the fine-tune slider resets with a middle click.
    #[test]
    fn a_double_click_on_the_fine_slider_does_not_reset_it() {
        let mut l = logic(1);
        let (t, r) = l.hits.iter().find_map(|h| matches!(h.t, Target::Slider(..)).then(|| (h.t.clone(), h.r))).expect("fine slider");
        let Target::Slider(_, track) = t else { unreachable!() };
        let x = track.x + track.w * 0.75;
        l.down(x, r.cy(), Btn::Left, Mods::default(), false);
        l.up(Btn::Left);
        l.down(x, r.cy(), Btn::Left, Mods::default(), true);
        l.up(Btn::Left);
        assert!((l.vals.norm("fine") - 0.75).abs() < 0.01, "{}", l.vals.norm("fine"));
        l.down(x, r.cy(), Btn::Middle, Mods::default(), false);
        assert_eq!(l.vals.norm("fine"), l.vals.default_norm("fine"));
    }

    /// A typed text several values show keeps the current value, else the default; finer texts and plain numbers
    /// name their own value; a box left as it opened changes nothing.
    #[test]
    fn typed_values_keep_the_current_value_or_the_default_on_a_tie() {
        let mut l = logic(1);
        let id = "envvol_att";
        let default = l.vals.default_norm(id);
        assert_eq!(l.value_text(id), "31%");
        l.edit(id, 0.3125);
        l.typed(id, "31%");
        assert_eq!(l.vals.norm(id), 0.3125, "the current value shows 31%");
        l.edit(id, 0.5);
        l.typed(id, "31");
        assert_eq!(l.vals.norm(id), default, "the default shows 31%");
        l.typed(id, "31.4%");
        assert!((l.vals.norm(id) - 0.314).abs() < 1e-6, "{}", l.vals.norm(id));
        l.typed(id, "40%");
        assert!((l.vals.norm(id) - 0.4).abs() < 1e-6);
        // Typing PITCH in Resample switches to Auto (spec §5.6), but the unchanged box is no edit at all.
        let shown = l.value_text("ts_pitch");
        l.typed("ts_pitch", &shown);
        assert_eq!(l.vals.plain("ts_mode") as i32, 0);
    }

    #[test]
    fn page_tabs_do_not_overlap() {
        let l = logic(0);
        let tab = |i| l.hits.iter().find(|h| h.t == Target::Tab(i)).map(|h| h.r).unwrap();
        assert!(tab(0).right() <= tab(1).x, "{:?} {:?}", tab(0), tab(1));
        assert!(tab(0).contains(25.0, 30.0) && tab(1).contains(70.0, 30.0));
    }

    /// Keys scrolled partly out of view are hit only where drawn: inside the keyboard, never past the editor.
    #[test]
    fn key_hits_stay_inside_the_keyboard() {
        for hand in [false, true] {
            let mut l = logic(1);
            l.view.hand = hand;
            paint(&mut l);
            let keys: Vec<Rect> = l.hits.iter().filter(|h| matches!(h.t, Target::Key(_))).map(|h| h.r).collect();
            assert!(keys.len() > 20, "hand {hand}");
            for r in keys {
                assert!(r.x >= view::KEYS_X && r.right() <= view::KEYS_X + view::KEYS_W, "hand {hand}: {r:?}");
            }
        }
    }

    /// The waveform readout never shows a negative zero.
    #[test]
    fn waveform_hint_has_no_negative_zero() {
        let l = logic(0);
        let s = os_engine::Sample { rate: 1000, left: vec![0.0; 1000], right: vec![0.0; 1000] };
        let sv = SampleView { sample: Some(Wave::of(&s)), path: "x.wav", bits: 16, spectrum: None, tones: None };
        let area = view::wave_area();
        let t = Target::Wave(area);
        for yy in [area.cy() + 0.01, area.cy() - 0.01, area.y + 0.001, area.bottom() - 0.001] {
            let h = view::hint(&t, &l.vals, &l.view, &sv, area.cx(), yy);
            assert!(!h.contains("-0.00"), "{h:?}");
        }
    }

    /// A long file name ends in an ellipsis inside its room; a short one stays whole.
    #[test]
    fn long_names_are_elided() {
        let mut c = os_ui::Canvas::new(view::W, view::H, 1.5).unwrap();
        let f = os_ui::kit::inst::LABEL;
        let long = "an-extremely-long-sample-file-name-that-goes-on-and-on";
        let s = view::elide(&mut c, f, long, 120.0);
        assert!(s.ends_with('…') && c.text_width(f, &s) <= 120.0 && s.len() > 10, "{s:?}");
        assert!(long.starts_with(s.trim_end_matches('…')));
        assert_eq!(view::elide(&mut c, f, "Kick.wav", 120.0), "Kick.wav");
    }

    // spec §2.2: the declicking list box (124..270) shows every mode whole, clear of its chevron, at every scale.
    #[test]
    fn declicking_modes_fit_their_box() {
        let w = view::rr(124.0, 270.0, 199.0, 219.0).w;
        for k in [1.0, 1.5, 2.0] {
            let mut c = os_ui::Canvas::new(view::W, view::H, k).unwrap();
            for s in params::DECLICK {
                let f = view::list_font(&mut c, s, w);
                assert!(c.text_width(f, s) <= view::list_room(w), "{s:?} at {k}x");
            }
        }
    }
}
