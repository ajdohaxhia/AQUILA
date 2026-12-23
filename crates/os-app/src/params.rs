// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Plugin parameters in the app: the parameter lists of hosted instances (shown in the browser, "Show all parameters"),
//! the last tweaked parameter (Tools / Add menus), the parameter menu, and automation clips on plugin parameters
//! (targets, names, value texts).
//!
// spec: plugins/plugin-parameters.md §3 (targets), §4 (clip names), §5 (last tweaked; §5.1, §5.2 the parameter
// menu), §6 (browse parameters); plugins/patcher/README.md §4.2 (the effects inside a container)

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

use os_model::target::{self, Target};

use crate::app::{Action, App, State};
use crate::playlist::{Cmd, Mark, PItem, Popup};
use crate::plugins::{fx_key, fx_of, MEMBER_KEY};

/// The values of an instance's parameters, by id.
fn read_values(p: &dyn os_host::Plugin, params: &[Entry]) -> BTreeMap<u32, f64> {
    let ids: Vec<u32> = params.iter().map(|e| e.id).collect();
    ids.iter().zip(p.param_values(&ids)).filter_map(|(&id, v)| Some((id, v?))).collect()
}

/// Browser tab of the project tree, and the sections plugin nodes live in (spec: ui/browser.md §2).
pub(crate) const GENERIC_GESTURES_VISIBILITY: &str = "visible_browser_generic_gestures";
const PROJECT_TAB: usize = 1;
pub const ROOT: &str = "1:Current project";

/// One parameter of a hosted instance, as the browser and menus show it.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: u32,
    pub name: String,
    /// Hidden parameters keep their index but are not listed (spec §1).
    pub hidden: bool,
    pub read_only: bool,
    pub automatable: bool,
    /// The default value (normalized) and the number of steps (0 = continuous), for "Set..." (§5.2).
    pub default: f64,
    pub steps: u32,
}

impl Entry {
    fn can_automate(&self) -> bool {
        self.automatable && !self.hidden && !self.read_only
    }
}

/// A hosted instance's parameter list in plugin order (position = automation index k).
#[derive(Debug, Clone)]
pub struct List {
    pub uid: String,
    revision: u64,
    /// Whether an active editor gesture already owns an undo step.
    pub gestures: BTreeMap<u32,bool>,
    pub plugin: Weak<Mutex<dyn os_host::Plugin>>,
    pub params: Vec<Entry>,
    /// When `params_tick` last took the instance's events (`Hosted::due`).
    pub seen: crate::plugins::Look,
    /// The parameters' values as last read or sent by the plugin, by id: what an edit in the plugin's window moves
    /// from (its undo step's value).
    pub values: BTreeMap<u32, f64>,
    /// The parameters being edited in the plugin's window (a gesture begun and not ended): the value each moves from.
    pub open: BTreeMap<u32, f64>,
    /// When `values` were last read from the plugin, and whether they are to be read again (the host set a parameter
    /// whose value it does not know: `ParamUi::reread`).
    pub read_at: std::time::Instant,
    pub reread: bool,
}

/// `values` are read again at most this often when the plugin reports something other than its editor's edits (an
/// automation clip moving a parameter does on every tick).
const REREAD_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// Something the user moved last (spec §5).
#[derive(Debug, Clone, PartialEq)]
pub enum Tweak {
    /// A plugin parameter changed in the plugin's own editor: hosted key, parameter index.
    Plugin { key: usize, index: usize },
    /// A host control with an automation target (knob, fader, tempo).
    Host(Action),
}

impl ParamUi {
    /// The host set parameter `id` of instance `key` to `v` (an undo, the value box, Paste): what the plugin's window
    /// moves it from next.
    pub fn set_by_host(&mut self, key: usize, id: u32, v: f64) {
        if let Some(l) = self.lists.get_mut(&key) {
            l.values.insert(id, v);
        }
    }

    /// The host set parameters of instance `key` it does not know the value of: they are read again next tick.
    pub fn reread(&mut self, key: usize) {
        if let Some(l) = self.lists.get_mut(&key) {
            l.reread = true;
        }
    }
}

/// What the app knows about plugin parameters.
#[derive(Debug, Default)]
pub struct ParamUi {
    pub playback:std::collections::HashMap<os_model::target::Target,f64>,
    pub record_edits:Vec<crate::typein::Target>,
    pub record_values:Vec<(u32,String,f64)>,
    pub collaboration: std::cell::RefCell<BTreeMap<(usize,u32),f64>>,
    pub generic_editor:Option<usize>,
    pub capture_armed: bool,
    capture_pending: std::collections::BTreeSet<usize>,
    /// By hosted key (`plugins::Plugins::hosted`).
    pub lists: BTreeMap<usize, List>,
    /// Newest first: "Most recent", "Second most recent".
    pub last: Vec<Tweak>,
    /// The effects inside containers, by hosted key: mixer track, slot and member id (`App::sync_containers`).
    pub members: BTreeMap<usize, (u16, u8, u32)>,
}

impl ParamUi {
    /// Visible parameters of hosted instance `key`: (index, entry).
    pub fn visible(&self, key: usize) -> impl Iterator<Item = (usize, &Entry)> {
        self.lists.get(&key).into_iter().flat_map(|l| l.params.iter().enumerate().filter(|(_, e)| !e.hidden))
    }

    pub fn has_params(&self, key: usize) -> bool {
        self.visible(key).next().is_some()
    }

    /// The hosted instances moved (`m(old key) = new key`, `None`: gone): "Most recent" and "Second most recent"
    /// follow their plugin's parameter; one whose plugin went is forgotten.
    pub fn remap(&mut self, m: impl Fn(usize) -> Option<usize>) {
        self.last.retain_mut(|t| match t {
            Tweak::Plugin { key, .. } => m(*key).map(|k| *key = k).is_some(),
            Tweak::Host(_) => true,
        });
    }

    pub(crate) fn note(&mut self, t: Tweak) {
        if self.last.first() == Some(&t) {
            return;
        }
        self.last.retain(|x| *x != t);
        self.last.insert(0, t);
        self.last.truncate(2);
    }

    /// The instance behind `key`, if it is still hosted.
    fn plugin(&self, key: usize) -> Option<Arc<Mutex<dyn os_host::Plugin>>> {
        self.lists.get(&key)?.plugin.upgrade()
    }
}

/// Commands from the parameter menus.
#[derive(Debug, Clone, PartialEq)]
pub enum PCmd {
    /// Plugin window ▸ "Show all parameters": hosted key.
    Browse(usize),
    /// "Copy value" / "Paste value" of parameter (hosted key, index).
    Copy(usize, usize),
    Paste(usize, usize),
    /// A value of the "Set..." submenu: parameter (hosted key, index), normalized value.
    Set(usize, usize, f64),
    /// "Edit automation clip...": the automation clip channel (its index) that drives the parameter.
    EditClip(u16),
}

/// The hosted key of the instance an automation target points at, and the parameter index. A container's parameter
/// (a slot's or a channel's) is its member's (`None` for a member's level, or a member whose plugin is not loaded).
pub fn key_of(s: &State, t: Target) -> Option<(usize, usize)> {
    if let Some((track, slot, k)) = crate::container::target_place(s, t) {
        let (id, item) = target::member_of(k).filter(|m| m.1 < target::MEMBER_WET)?;
        return Some((crate::container::member_key(s, crate::container::place_key(track, slot), id)?, usize::from(item)));
    }
    match t {
        Target::ChannelParam(ch, k) => Some((s.project.channels.iter().position(|c| c.index == ch)?, usize::from(k))),
        Target::SlotParam(track, slot, k) => Some((fx_key(track, slot), usize::from(k))),
        _ => None,
    }
}

/// The automation target of parameter `index` of hosted instance `key` (spec §3). A plugin inside a container's is
/// the container slot's or channel's parameter that names the member and the index (`os_model::target::member_item`).
pub fn target_of(s: &State, key: usize, index: usize) -> Option<u32> {
    let k = u16::try_from(index).ok().filter(|&k| k < 0x8000)?;
    if key >= MEMBER_KEY {
        let &(track, slot, id) = s.params.members.get(&key)?;
        return crate::container::item_target(s, track, slot, target::member_item(id, k).filter(|_| k < target::MEMBER_WET)?);
    }
    Some(match fx_of(key) {
        Some((track, slot)) => target::slot_param(track, slot, k),
        None => target::channel_param(s.project.channels.get(key)?.index, k),
    })
}

/// What a remote control link and the value box take parameter `index` of instance `key` as: an effect inside a
/// container by its place and id, which keep (its hosted key is the session's), the others by key.
pub fn link_target(s: &State, key: usize, index: usize) -> crate::typein::Target {
    match s.params.members.get(&key) {
        Some(&(track, slot, id)) => crate::typein::Target::MemberParam(track, slot, id, index),
        None => crate::typein::Target::Param(key, index),
    }
}

/// Who owns hosted instance `key`, as clip names write it (spec §4): the channel name, or "<slot plugin> - <track>",
/// or for an effect inside a container "<effect> in <container> - <track>".
pub(crate) fn owner_name(s: &State, key: usize) -> String {
    if let Some(&(track, slot, id)) = s.params.members.get(&key) {
        let name = crate::container::members(s, track, slot).and_then(|l| l.into_iter().find(|m| m.id == id)).map_or_else(|| "Effect".into(), |m| m.shown().to_string());
        if slot == crate::container::CHANNEL {
            return format!("{name} in Container - {}", crate::container::place_name(s, track, slot));
        }
        let plugin = crate::mixer::slot_name(s, track, slot).unwrap_or_else(|| format!("Slot {}", slot + 1));
        return format!("{name} in {} - {}", crate::plugins::slot_label(&plugin), crate::mixer::name(s, track));
    }
    match fx_of(key) {
        Some((track, slot)) => {
            let plugin = crate::mixer::slot_name(s, track, slot).unwrap_or_else(|| format!("Slot {}", slot + 1));
            format!("{} - {}", crate::plugins::slot_label(&plugin), crate::mixer::name(s, track))
        }
        None => {
            let ch = s.project.channels.get(key);
            ch.and_then(|c| c.name.clone().or_else(|| c.plugin.clone())).unwrap_or_else(|| format!("Channel {}", key + 1))
        }
    }
}

/// The automation clip name for parameter `index` of instance `key` (spec §4).
pub fn clip_name(s: &State, key: usize, index: usize) -> String {
    let param = s.params.lists.get(&key).and_then(|l| l.params.get(index)).map_or_else(|| format!("Parameter {}", index + 1), |e| e.name.clone());
    format!("{} - {param}", owner_name(s, key))
}

/// Current normalized value of parameter `index` of instance `key`.
fn value_of(s: &State, key: usize, index: usize) -> Option<f64> {
    if let Some(t)=target_of(s,key,index) && let Some(&v)=s.params.playback.get(&target::decode(t)){return Some(v);}
    raw_value_of(s,key,index)
}
fn raw_value_of(s:&State,key:usize,index:usize)->Option<f64> {
    let id=s.params.lists.get(&key)?.params.get(index)?.id;
    s.params.plugin(key)?.lock().ok()?.param_value(id)
}

/// Parameter `index` of instance `key`: its name, its normalized value, and setting it (the value box, spec:
/// ui/type-in-value.md).
pub(crate) fn param_name(s: &State, key: usize, index: usize) -> Option<String> {
    Some(s.params.lists.get(&key)?.params.get(index)?.name.clone())
}

pub(crate) fn param_value(s: &State, key: usize, index: usize) -> Option<f64> {
    value_of(s, key, index)
}

/// Manual tools start at the stored base, rather than baking a moving modulation readback into it.
pub(crate) fn edit_value(s:&State,key:usize,index:usize)->Option<f64> {
    crate::plugin_modulation::base::value(s,key,index).or_else(||param_value(s,key,index))
}

pub(crate) fn set_param_value(s: &mut State, key: usize, index: usize, v: f64) -> bool {
    let Some(id) = s.params.lists.get(&key).and_then(|l| l.params.get(index)).map(|e| e.id) else { return false };
    let set = s.params.plugin(key).is_some_and(|p| p.lock().is_ok_and(|mut p| p.set_param(id, v)));
    if set {
        s.params.set_by_host(key, id, v);
        if s.collaborating {
            s.params.collaboration.borrow_mut().insert((key, id), v);
        }
    }
    set
}

/// "Create automation clip" for parameter `index` of instance `key`: target, clip name, current value.
pub fn automation(s: &State, key: usize, index: usize) -> Option<(u32, String, f64)> {
    let list = s.params.lists.get(&key)?;
    let entry = list.params.get(index)?;
    if !entry.can_automate() || list.plugin.strong_count() == 0 {
        return None;
    }
    let value = list.values.borrow().get(&entry.id).copied().unwrap_or(entry.default);
    Some((target_of(s, key, index)?, clip_name(s, key, index), edit_value(s, key, index).unwrap_or(value)))
}

/// The plugin's text for normalized `v` on a plugin-parameter target ("6.0dB"), when the instance is hosted.
pub fn value_text(s: &State, t: Target, v: f64) -> Option<String> {
    let (key, index) = key_of(s, t)?;
    let id = s.params.lists.get(&key)?.params.get(index)?.id;
    let p = s.params.plugin(key)?;
    let text = p.lock().ok()?.param_text(id, v);
    text
}

/// The hint of a parameter row in the browser (spec §6): "<parameter>: <value text>".
pub fn row_hint(s: &State, key: usize, index: usize) -> String {
    let Some(e) = s.params.lists.get(&key).and_then(|l| l.params.get(index)) else { return String::new() };
    let text = s.params.plugin(key).and_then(|p| {
        let p = p.lock().ok()?;
        let v = p.param_value(e.id)?;
        p.param_text(e.id, v)
    });
    match text {
        Some(t) => format!("{}: {t}", e.name),
        None => e.name.clone(),
    }
}

/// The automation clip channel that drives target `t`: the first in rack order whose clip is linked to it.
pub(crate) fn driving_clip(s: &State, t: u32) -> Option<u16> {
    s.project.channels.iter().map(|c| c.index).find(|&ch| s.project.automation(ch).is_some_and(|a| a.targets.contains(&t)))
}

/// Stepped parameters with up to this many steps list every value under "Set..." (a Lemon Studio choice).
const SET_STEPS: u32 = 32;

/// The values "Set..." offers for parameter `index` of instance `key` (§5.2, a Lemon Studio choice): every value of a
/// stepped parameter with up to `SET_STEPS` steps, named by the plugin's text; otherwise the default, then minimum,
/// 25 %, 50 %, 75 % and maximum with the plugin's text after them. The current value has the radio mark.
fn set_items(s: &State, key: usize, index: usize) -> Vec<PItem> {
    let Some(e) = s.params.lists.get(&key).and_then(|l| l.params.get(index)) else { return Vec::new() };
    let plugin = s.params.plugin(key);
    let p = plugin.as_ref().and_then(|p| p.lock().ok());
    let now = p.as_ref().and_then(|p| p.param_value(e.id));
    let text = |v: f64| p.as_ref().and_then(|p| p.param_text(e.id, v)).filter(|t| !t.trim().is_empty());
    let item = |label: String, v: f64| PItem::new(label, Cmd::Param(PCmd::Set(key, index, v))).mark(Mark::Radio(now.is_some_and(|n| (n - v).abs() < 1e-6)));
    if (1..=SET_STEPS).contains(&e.steps) {
        let n = f64::from(e.steps);
        return (0..=e.steps).map(|k| f64::from(k) / n).map(|v| item(text(v).unwrap_or_else(|| format!("{:.0}%", v * 100.0)), v)).collect();
    }
    let named = |name: &str, v: f64| item(text(v).map_or_else(|| name.to_string(), |t| format!("{name} ({t})")), v);
    let mut v = vec![named("Default", e.default.clamp(0.0, 1.0)), PItem::sep()];
    v.extend([("Minimum", 0.0), ("25%", 0.25), ("50%", 0.5), ("75%", 0.75), ("Maximum", 1.0)].map(|(name, x)| named(name, x)));
    v
}

/// The parameter menu of a container member's wet or dry level (`container::list_popup`, Lemon Studio's design): the
/// parameter menu with `link` for remote control and Enter value..., and no Copy, Paste or Set.
pub fn level_items(s: &State, create: Option<(u32, String, f64)>, link: crate::typein::Target) -> Vec<PItem> {
    parameter_items(s, None, create, Some(link))
}

/// The parameter menu FL shows on a parameter row and in TOOLS ▸ Last tweaked (FL observed, spec §5, §5.1, §6):
/// automation, remote control and value entries. `param` = (hosted key, index) of a plugin parameter; `create` = what
/// "Create automation clip" makes (`None` = disabled); `link` = what Link to controller... and Enter value... take.
fn parameter_items(s: &State, param: Option<(usize, usize)>, create: Option<(u32, String, f64)>, link: Option<crate::typein::Target>) -> Vec<PItem> {
    // spec: ui/settings-choices.md "Advanced: Initialize controls automatically"
    let [init, delete] = crate::init::items(s, create.as_ref().map(|c| (c.0, c.2)));
    // Enabled only while a clip drives the parameter (FL observed); it shows that clip in the playlist (§5.2).
    let driven = create.as_ref().and_then(|c| driving_clip(s, c.0));
    let edit = match driven {
        Some(ch) => PItem::new("Edit automation clip...", Cmd::Param(PCmd::EditClip(ch))),
        None => PItem::new("Edit automation clip...", Cmd::Nothing).off(),
    };
    let peak=create.as_ref().map(|(t,_,v)|crate::peak_link::menu(s,*t,*v));
    // spec: ui/event-editor.md §1
    let range = param.and_then(|(key, index)| s.params.plugin(key).and_then(|p| p.lock().ok()?.param_info(index))).map(|i| (i.min, i.max));
    let events = crate::events::menu_item(create.as_ref(), range);
    let window = crate::events::window_item(create.as_ref(), range);
    let create = match create {
        Some((tgt, name, v)) => PItem::new("Create automation clip", Cmd::CreateAutomation(tgt, name, v)),
        None => PItem::new("Create automation clip", Cmd::Nothing).off(),
    };
    let copy = match param {
        Some((key, index)) => PItem::new("Copy value", Cmd::Param(PCmd::Copy(key, index))),
        None => PItem::new("Copy value", Cmd::Nothing).off(),
    };
    let paste = match param.filter(|_| s.value_clip.is_some()) {
        Some((key, index)) => PItem::new(crate::playlist::paste_label(s), Cmd::Param(PCmd::Paste(key, index))),
        None => PItem::new("Paste value", Cmd::Nothing).off(),
    };
    let set = param.map(|(key, index)| set_items(s, key, index)).filter(|v| !v.is_empty());
    let mut v = vec![
        // FL showed the other two disabled; Lemon Studio opens a second event editor window (ui/event-editor.md §3a).
        events,
        window,
        PItem::new("Edit automation in piano roll", Cmd::Nothing).off(),
        init,
        delete,
        PItem::sep(),
        create,
        edit,
    ];
    // spec: ui/remote-control.md §1. Ticked on a parameter an automation clip drives (FL observed) or a controller
    // is linked to.
    let linked = driven.is_some() || link.is_some_and(|t| crate::remote::link_of(t).is_some());
    let mut remote = crate::remote::menu_items(link);
    if let Some(link) = remote.iter_mut().find(|i| i.label == "MIDI learn...") {
        link.mark = Mark::Check(linked);
    }
    if let Some(peak)=peak {v.insert(0,peak);}
    if let Some((key,index))=param && let Some(item)=crate::plugin_modulation::parameter_item(s,key,index){v.insert(0,item);}
    v.extend(remote);
    v.extend([
        PItem::head("Value"),
        copy,
        paste,
        // spec: ui/type-in-value.md §8 (normalized mode only)
        match link {
            Some(t) => PItem::new("Enter value...", Cmd::TypeIn(t)),
            None => PItem::not_yet("Enter value..."),
        },
        match set {
            Some(values) => PItem::sub("Set...", values),
            None => PItem::not_yet("Set..."),
        },
    ]);
    v
}

/// The menu of a parameter row (browser right-click, spec §6).
pub fn param_menu(s: &State, key: usize, index: usize, x: f32, y: f32) -> Option<Popup> {
<<<<<<< HEAD
    let create = automation(s, key, index)?;
    Some(Popup { x, y, items: parameter_items(s, Some((key, index)), Some(create), Some(link_target(s, key, index))), sub: None, scroll: [0; 2], cascade: Vec::new() })
||||||| 1e1823b5
    let create = automation(s, key, index)?;
    Some(Popup { x, y, items: parameter_items(s, Some((key, index)), Some(create)), sub: None, scroll: [0; 2], cascade: Vec::new() })
=======
    let create = automation(s, key, index);
    if create.is_none() && s.params.generic_editor != Some(key) {
        return None;
    }
    Some(Popup { x, y, items: parameter_items(s, Some((key, index)), create), sub: None, scroll: [0; 2], cascade: Vec::new() })
}

#[derive(Debug, Clone)]
pub struct ParamDrag {
    pub key: usize,
    pub index: usize,
    id: u32,
    plugin: Weak<Mutex<dyn os_host::Plugin>>,
    steps: u32,
    y: f32,
    value: f64,
    applied: f64,
    undo_from: Option<f64>,
    pub moved: bool,
}

impl ParamDrag {
    pub fn update(&mut self, app: &mut App, y: f32) {
        let delta = self.y - y;
        if !self.moved && delta.abs() < 3.0 {
            return;
        }
        self.moved = true;
        self.y = y;
        let fine = if app.shift { 0.1 } else { 1.0 };
        self.value = (self.value + f64::from(delta * crate::prefs::control_drag() * fine) / 160.0).clamp(0.0, 1.0);
        let steps = f64::from(self.steps);
        let value = if steps > 0.0 { (self.value * steps).round() / steps } else { self.value };
        let s = &mut app.state;
        let matches = s.params.lists.get(&self.key).is_some_and(|list| {
            list.plugin.ptr_eq(&self.plugin)
                && list.params.get(self.index).is_some_and(|entry| entry.id == self.id && !entry.read_only && !entry.hidden)
        });
        if value == self.applied || !matches || crate::mixer::locked_effect(s, self.key) {
            return;
        }
        if !set_param_value(s, self.key, self.index, value) {
            return;
        }
        crate::plugin_modulation::base::set(s,self.key,self.index,value);
        if let Some(before) = self.undo_from.take() {
            crate::history::param(s, self.key, self.index, Some(before), value);
        }
        self.applied = value;
        app.plugins.mark_edited(self.key);
        app.record_plugin_parameter(self.key, self.index, value);
        app.invalidate();
    }
>>>>>>> ml-new
}

/// The browser node key of instance `key` (spec §6): Generators ▸ channel, Effects ▸ "<track> - <slot>".
pub fn node_key(s: &State, key: usize) -> Option<String> {
    if key >= MEMBER_KEY {
        return Some(format!("{ROOT}/Effects/{}", crate::container::member_label(s, key)?));
    }
    Some(match fx_of(key) {
        Some((track, slot)) => format!("{ROOT}/Effects/{}", effect_label(s, track, slot)?),
        None => format!("{ROOT}/Generators/{}", crate::views::browser::channel_label(s, key)?),
    })
}

/// A slot's row label under Effects: "<slot plugin> (<track name>)" (FL observed, spec §6).
pub fn effect_label(s: &State, track: u16, slot: u8) -> Option<String> {
    Some(format!("{} ({})", crate::mixer::slot_name(s, track, slot)?, crate::mixer::name(s, track)))
}

/// The menu entries for the last tweaked parameters (spec §5; `views::menus::MenuCmd::Params`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuEntry {
    /// ADD > Automation for the most recent parameter: its automation clip at once.
    Automation,
    /// TOOLS > Most recent ▸ / Second most recent ▸: the parameter's menu, at the mouse.
    Last,
    NextToLast,
}

fn sampler_wave_switch(name: &str) -> bool {
    matches!(name, "Reverse" | "Normalize")
}

impl App {
    /// Every plugin tick: keeps the parameter lists of hosted instances and records the parameters their editors moved.
    pub(crate) fn toggle_automation_capture(&mut self) {
        if self.state.params.capture_armed {
            self.state.params.capture_armed=false;
            self.state.message=Some("Automation capture cancelled".into());
        } else {
            self.params_tick();
            self.state.params.capture_pending.clear();
            // Discard queued edits from before the click. Busy instances drain next tick.
            for (&key,h) in &self.state.session.plugins.hosted {
                if let Ok(mut p)=h.plugin.try_lock() {p.take_param_events();}
                else {self.state.params.capture_pending.insert(key);}
            }
            self.state.params.capture_armed=true;
            self.state.message=Some("Move a control to create automation; click capture again to cancel".into());
        }
        self.invalidate();
    }

    pub(crate) fn capture_control(&mut self,target:u32,name:&str,value:f64)->bool {
        if !self.state.params.capture_armed || !value.is_finite() {return false;}
        self.state.params.capture_armed=false;
        self.state.message=Some(if crate::playlist::capture_automation(&mut self.state,target,name,value).is_some() {
            self.state.raise(crate::app::Win::Playlist);
            format!("Created automation clip \"{name}\"")
        } else {"No empty playlist track available".into()});
        self.invalidate();
        true
    }

    pub(crate) fn record_plugin_parameter(&mut self,key:usize,index:usize,value:f64) {
        if crate::mixer::locked_effect(&self.state,key){return;}
        let Some(plugin)=self.state.params.plugin(key) else {return;};
        let eligible=match plugin.try_lock() {
            Ok(p)=>p.param_info(index).is_some_and(|i|i.automatable&&!i.read_only&&!i.hidden),
            Err(_)=>{self.state.params.record_edits.push(crate::typein::Target::Param(key,index));return;}
        };
        if eligible && let Some(target)=target_of(&self.state,key,index) {
            crate::plugin_modulation::base::set(&mut self.state,key,index,value);
            self.state.params.note(Tweak::Plugin { key, index });
            let name=clip_name(&self.state,key,index);
            if !self.capture_control(target,&name,value){self.smart_record_value(target,name,value);}
        }
    }
    pub(crate) fn params_tick(&mut self) {
        self.update_params(false, false);
    }

    pub(crate) fn params_frame_tick(&mut self) {
        #[cfg(windows)]
        let editor_input = crate::plugin_window::active_editor_input().is_some();
        #[cfg(not(windows))]
        let editor_input = false;
        self.update_params(cfg!(windows), editor_input);
    }

    fn update_params(&mut self, frame: bool, editor_input: bool) {
        let mut manual_bases=crate::plugin_modulation::base::all(&self.state);
        #[cfg(any(windows, target_os = "macos"))]
        let rack_during_fader_drag = (matches!(self.drag, Some(crate::app::Drag::Fader { .. }))
            && crate::mixer::view(&self.state) == crate::rack_mixer::VIEW)
            .then_some(&self.state.project.mixer);
        let ui = &mut self.state.params;
        ui.lists.retain(|k, _| self.state.session.plugins.hosted.contains_key(k));
        let mut moved = None;
        let mut edited = Vec::new();
        let mut ara_changes=Vec::new();
        let mut native_edits=Vec::new();
        let mut automate = Vec::new();
        let mut recorded = Vec::new();
        // Window gestures for ML Studio's smart automation recording: (key, index, event, value before, fresh, eligible).
        let mut gestures = Vec::new();
        let mut stretch = Vec::new();
        let mut undo=Vec::new();
        let (mut seen, mut steps) = (Vec::new(), Vec::new());
        // Value snapshots a plugin's controller can take without the audio lock (ML Studio's `param_values_job`): run
        // once the instance is unlocked, so a large bank never holds the audio thread up.
        let mut snapshots: Vec<(usize, os_host::ParamValuesJob)> = Vec::new();
        for (&key, h) in &self.state.session.plugins.hosted {
            // Only an instance with something new is locked, and never waited for: one the audio thread is rendering
            // is read again next tick (its events stay queued).
            let Some(look) = h.due(ui.lists.get(&key).map_or(crate::plugins::Look::never(), |l| l.seen), false) else { continue };
            // A plugin's parameters can take a few ms to read (`lock_for_tick`).
            let Some(mut p) = crate::plugins::lock_for_tick(&h.plugin, h.meter.as_deref()) else { continue };
            // The dropout log is Linux only; elsewhere the hold is only timed.
            #[cfg(target_os = "linux")]
            let t0 = crate::dropout_log::Hold::start();
            #[cfg(not(target_os = "linux"))]
            let t0 = std::time::Instant::now();
            let weak = Arc::downgrade(&h.plugin);
            let count = p.param_count();
            let revision = p.param_revision();
            let native_controller = (p.desc().format == os_host::Format::Vst3 || crate::arcade::is_builtin(p.desc()))
                && !self.state.project.channels.get(key).is_some_and(crate::ara::is);
            let defer_native_poll = frame && native_controller && editor_input;
            let stale = ui.lists.get(&key).is_none_or(|l| l.revision != revision || l.params.len() != count || !Weak::ptr_eq(&l.plugin, &weak));
            // A docked controller may make a slow native call while reading its
            // parameter bank. A host fader gesture only needs the cached values
            // and queued plugin events. Resume polling as soon as it ends.
            #[cfg(any(windows, target_os = "macos"))]
            let defer_docked_poll = h.window.is_none() && rack_during_fader_drag.is_some_and(|mixer| {
                crate::plugins::fx_of(key).is_some_and(|(track, slot)| mixer.iter().any(|m| {
                    m.index == track && m.rack_strip.as_ref().is_some_and(|strip| strip.slot == slot)
                }))
            });
            #[cfg(not(any(windows, target_os = "macos")))]
            let defer_docked_poll = false;
            if stale {
                // Keep discovery's complete baseline for Undo and explicit
                // parameter tools. On a frame tick, give other plugin instances
                // a turn after one slow discovery has spent the poll budget.
                if defer_docked_poll || defer_native_poll
                    || (frame && native_controller && poll_time >= POLL_BUDGET)
                {
                    continue;
                }
                let initial_at = std::time::Instant::now();
                let params: Vec<Entry> = (0..count)
                    .map(|i| match p.param_info(i) {
                        Some(info) => Entry { id: info.id, name: info.name, hidden: info.hidden, read_only:info.read_only, automatable:info.automatable, default: info.default, steps: info.steps },
                        None => Entry { id: u32::MAX, name: String::new(), hidden: true, read_only:true, automatable:false, default: 0.0, steps: 0 },
                    })
                    .collect();
<<<<<<< HEAD
                let job = p.param_values_job();
                let values = if job.is_none() { read_values(&*p, &params) } else { BTreeMap::new() };
                snapshots.extend(job.map(|j| (key, j)));
                let now = std::time::Instant::now();
                ui.lists.insert(key, List { plugin: weak, params, seen: look, values, open: BTreeMap::new(), read_at: now, reread: false, gestures: BTreeMap::new() });
||||||| 1e1823b5
                // First discovery/rebuilding a list must use the same unlocked
                // controller path as subsequent ticks. Re-reading the entire
                // bank here used to stall audio even after periodic polling was fixed.
                let initial_job = p.param_values_job();
                let values = if initial_job.is_none() {
                    params.iter().filter(|entry|entry.id!=u32::MAX).filter_map(|entry| Some((entry.id,p.param_value(entry.id)?))).collect()
                } else { BTreeMap::new() };
                let mut list = List { poll_index: 0, plugin: weak, params, seen: crate::plugins::Look::never(), values:std::cell::RefCell::new(values),gestures:BTreeMap::new() };
                if let Some(job) = initial_job {
                    drop(p);
                    *list.values.get_mut() = job().into_iter().filter(|(_,value)|value.is_finite()).collect();
                    ui.lists.insert(key,list);
                    // Events stay queued when audio takes the lock meanwhile.
                    // Look::never ensures discovery does not mark them consumed.
                    let Ok(locked) = h.plugin.try_lock() else { continue };
                    p = locked;
                } else { ui.lists.insert(key,list); }
=======
                // First discovery/rebuilding a list must use the same unlocked
                // controller path as subsequent ticks. Re-reading the entire
                // bank here used to stall audio even after periodic polling was fixed.
                let initial_job = p.param_values_job();
                let values = if initial_job.is_none() {
                    params.iter().filter(|entry|entry.id!=u32::MAX).filter_map(|entry| Some((entry.id,p.param_value(entry.id)?))).collect()
                } else { BTreeMap::new() };
                let mut list = List { uid: p.desc().uid(), revision, poll_index: 0, plugin: weak, params, seen: crate::plugins::Look::never(), values:std::cell::RefCell::new(values),gestures:BTreeMap::new() };
                if let Some(job) = initial_job {
                    drop(p);
                    *list.values.get_mut() = job().into_iter().filter(|(_,value)|value.is_finite()).collect();
                    ui.lists.insert(key,list);
                    if frame && native_controller {
                        poll_time += initial_at.elapsed();
                        ui.poll_after = Some(key);
                    }
                    // Events stay queued when audio takes the lock meanwhile.
                    // Look::never ensures discovery does not mark them consumed.
                    let Ok(locked) = h.plugin.try_lock() else { continue };
                    p = locked;
                } else {
                    ui.lists.insert(key,list);
                    if frame && native_controller {
                        poll_time += initial_at.elapsed();
                        ui.poll_after = Some(key);
                    }
                }
>>>>>>> ml-new
            }
            let events = p.take_param_events();
            if let Some(l) = ui.lists.get_mut(&key) {
                let moved_count = l.seen.count != look.count;
                l.seen = look;
                let owner = h.owner;
                // What this tick's edits in the window change, by parameter: the value each moved from and to, and
                // whether a value came without a gesture.
                let mut changed: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
                let mut loose = false;
                for e in &events {
                    match *e {
                        os_host::ParamEvent::Begin(id) => {
                            let from = l.values.get(&id).copied().or_else(|| p.param_value(id));
                            if let Some(from) = from {
                                l.open.entry(id).or_insert(from);
                            }
                        }
                        os_host::ParamEvent::Value(id, v) => {
                            let from = l.values.insert(id, v);
                            seen.push((owner, id, v));
                            if let (false, Some(from)) = (l.open.contains_key(&id), from) {
                                changed.entry(id).or_insert((from, v)).1 = v;
                                loose = true;
                            }
                        }
                        // A value mirrored from playback or the host: the next edit's starting value, never a step.
                        os_host::ParamEvent::Sync(id, v) => {
                            if v.is_finite() && !l.open.contains_key(&id) {
                                l.values.insert(id, v);
                            }
                        }
                        os_host::ParamEvent::End(id) => {
                            if let Some(from) = l.open.remove(&id) {
                                let now = l.values.get(&id).copied().unwrap_or(from);
                                changed.entry(id).or_insert((from, now)).1 = now;
                            }
                        }
                    }
                }
                let changed: Vec<(u32, f64)> = changed.into_iter().filter(|(_, (from, now))| from != now).map(|(id, (from, _))| (id, from)).collect();
                if !changed.is_empty() && !owner.is_none() {
                    steps.push((owner.0, changed, loose));
                }
                // The plugin reported something other than its editor's edits (a preset it loaded, a restart,
                // automation), or the host set what it doesn't know: the values are read again, so an undo moves
                // back to what was there. Never during a gesture, whose start is kept.
                let due = l.reread || (events.is_empty() && moved_count && l.read_at.elapsed() >= REREAD_EVERY);
                if !stale && due && l.open.is_empty() {
                    match p.param_values_job() {
                        Some(job) => snapshots.push((key, job)),
                        None => l.values = read_values(&*p, &l.params),
                    }
                    (l.read_at, l.reread) = (std::time::Instant::now(), false);
                }
            }
            let sampler = key < crate::plugins::FX_KEY && p.desc().name == crate::plugins::LEMON_SAMPLER;
            if p.take_state_changed(){edited.push(key);if self.state.session.project.channels.get(key).is_some_and(crate::ara::is){ara_changes.push((key,p.save_state()));}}
            let state_undo = p.state_undo_supported();
            native_edits.extend(p.take_state_edits().into_iter().map(|edit| (key, edit)));
            let pending=ui.capture_pending.remove(&key);
            for e in events {
                // Preserve gesture order even when Begin/Value/End arrive in one poll.
                let id=match e {os_host::ParamEvent::Begin(id)|os_host::ParamEvent::End(id)|os_host::ParamEvent::Value(id,_)=>Some(id),_=>None};
                if let Some(id)=id && let Some(l)=ui.lists.get(&key)
                    && let Some(index)=l.params.iter().position(|x|x.id==id) {
<<<<<<< HEAD
                    let eligible=p.param_info(index).is_some_and(|i|i.automatable&&!i.read_only&&!i.hidden);
                    gestures.push((key,index,e,l.values.get(&id).copied(),!pending,eligible));
||||||| 1e1823b5
                    let eligible=p.param_info(index).is_some_and(|i|i.automatable&&!i.read_only&&!i.hidden);
                    recorded.push((key,index,e,l.values.borrow().get(&id).copied(),!pending,eligible));
=======
                    let eligible = l.params[index].can_automate();
                    let before=manual_bases.get(&(key,index)).copied().or_else(||l.values.borrow().get(&id).copied());
                    recorded.push((key,index,e,before,!pending,eligible));
>>>>>>> ml-new
                }
                if let Some(l)=ui.lists.get_mut(&key) {
                    match e {
                        os_host::ParamEvent::Begin(id)=>{l.gestures.insert(id,false);}
                        os_host::ParamEvent::End(id)=>{l.gestures.remove(&id);}
<<<<<<< HEAD
                        // Undo steps for the window's edits are made above (one per gesture, at its end).
||||||| 1e1823b5
                        os_host::ParamEvent::Value(id,v) if v.is_finite()=>{
                            let before=l.values.borrow_mut().insert(id,v);
                            if !state_undo && before.is_some_and(|old|old!=v) && !l.gestures.get(&id).copied().unwrap_or(false) {
                                if let Some(index)=l.params.iter().position(|x|x.id==id) {
                                    undo.push((key,index,before,v));
                                    if let Some(done)=l.gestures.get_mut(&id){*done=true;}
                                }
                            }
                        }
=======
                        os_host::ParamEvent::Value(id,v) if v.is_finite()=>{
                            let before=l.values.borrow_mut().insert(id,v);
                            let index=l.params.iter().position(|x|x.id==id);
                            let before=index.and_then(|index|manual_bases.get(&(key,index)).copied()).or(before);
                            if !state_undo && before.is_some_and(|old|old!=v) && !l.gestures.get(&id).copied().unwrap_or(false) {
                                if let Some(index)=l.params.iter().position(|x|x.id==id) {
                                    undo.push((key,index,before,v));
                                    if let Some(done)=l.gestures.get_mut(&id){*done=true;}
                                }
                            }
                            if let Some(index)=index && l.params[index].can_automate() && manual_bases.contains_key(&(key,index)) {
                                manual_bases.insert((key,index),v.clamp(0.,1.));
                            }
                        }
>>>>>>> ml-new
                        _=>{}
                    }
                }
                if let (true, os_host::ParamEvent::Value(id, v)) = (sampler, &e) {
                    if let Some(x) = ui.lists.get(&key).and_then(|l| l.params.iter().find(|x| x.id == *id)) {
                        stretch.push((key, x.name.clone(), *v));
                    }
                }
                let (os_host::ParamEvent::Begin(id) | os_host::ParamEvent::Value(id, _)) = e else { continue };
                edited.push(key);
                if let Some(list) = ui.lists.get(&key)
                    && let Some(index) = list.params.iter().position(|x| x.id == id && x.can_automate()) {
                    moved = Some((key, index, list.values.borrow().get(&id).copied()));
                    // What automation recording takes: the value with the parameter's stated range.
                    if let (os_host::ParamEvent::Value(_, v), Some(info)) = (e, p.param_info(index)) {
                        recorded.push((key, index, (info.min, info.max), v));
                    }
                }
            }
<<<<<<< HEAD
            // Automation and host changes establish the next gesture's starting value without making history.
            if let Some(l)=ui.lists.get_mut(&key){for entry in &l.params {if !l.gestures.contains_key(&entry.id){if let Some(v)=p.param_value(entry.id){l.values.insert(entry.id,v);if sampler&&entry.name=="Reverse"{stretch.push((key,entry.name.clone(),v));}}}}}
||||||| 1e1823b5
            // A VST3 controller can read hundreds of values here. Prepare its
            // UI-only snapshot now, then run it after releasing the DSP lock.
            let defer_poll = poll_time >= POLL_BUDGET;
            let list = ui.lists.get_mut(&key).expect("parameter list initialized");
            // Reverse immediately changes the visible waveform. Its single native parameter
            // read follows attention even when the rest of the bank is polled in batches.
            if sampler
                && let Some(reverse) = list.params.iter().find(|entry| entry.name == "Reverse")
                && !list.gestures.contains_key(&reverse.id)
                && let Some(value) = p.param_value(reverse.id).filter(|v| v.is_finite())
            {
                list.values.borrow_mut().insert(reverse.id, value);
                stretch.push((key, reverse.name.clone(), value));
            }
            let start = if count > 64 { list.poll_index.min(count.saturating_sub(1)) } else { 0 };
            let end = if count > 64 { (start + POLL_BATCH).min(count) } else { count };
            let values_job = if defer_poll { None } else if count > 64 {
                p.param_values_job_range(start..end)
            } else { p.param_values_job() };
            if !defer_poll {
                list.poll_index = if end == count { 0 } else { end };
                ui.poll_after = Some(key);
            }
            if !defer_poll && values_job.is_none() {
                let at = std::time::Instant::now();
                if let Some(l)=ui.lists.get_mut(&key){for entry in &l.params[start..end] {if !l.gestures.contains_key(&entry.id){if let Some(v)=p.param_value(entry.id){l.values.borrow_mut().insert(entry.id,v);}}}}
                poll_time += at.elapsed();
            }
=======
            // A VST3 controller can read hundreds of values here. Prepare its
            // UI-only snapshot now, then run it after releasing the DSP lock.
            let defer_poll = defer_docked_poll || defer_native_poll || poll_time >= POLL_BUDGET;
            let list = ui.lists.get_mut(&key).expect("parameter list initialized");
            // Refresh the two waveform switches even while the rest of the bank is polled in batches.
            // A preset, a host change or Undo can update these without an editor gesture.
            if sampler {
                for entry in list.params.iter().filter(|entry| sampler_wave_switch(&entry.name)) {
                    if !list.gestures.contains_key(&entry.id)
                        && let Some(value) = p.param_value(entry.id).filter(|v| v.is_finite())
                    {
                        list.values.borrow_mut().insert(entry.id, value);
                        stretch.push((key, entry.name.clone(), value));
                    }
                }
            }
            let start = if count > 64 { list.poll_index.min(count.saturating_sub(1)) } else { 0 };
            let end = if count > 64 { (start + POLL_BATCH).min(count) } else { count };
            let values_job = if defer_poll { None } else if count > 64 {
                p.param_values_job_range(start..end)
            } else { p.param_values_job() };
            if !defer_poll {
                list.poll_index = if end == count { 0 } else { end };
                ui.poll_after = Some(key);
            }
            if !defer_poll && values_job.is_none() {
                let at = std::time::Instant::now();
                if let Some(l)=ui.lists.get_mut(&key){for entry in &l.params[start..end] {if !l.gestures.contains_key(&entry.id){if let Some(v)=p.param_value(entry.id){l.values.borrow_mut().insert(entry.id,v);}}}}
                poll_time += at.elapsed();
            }
>>>>>>> ml-new
            // "Create automation clip" picked in the plugin's own menu (CLAP context menu).
            for id in p.take_automation_requests() {
                if let Some(index) = ui.lists.get(&key).and_then(|l| l.params.iter().position(|x| x.id == id)) {
                    automate.push((key, index));
                }
            }
<<<<<<< HEAD
            if let Some(m) = &h.meter {
                m.note_hold(t0.elapsed());
            }
            #[cfg(target_os = "linux")]
            crate::dropout_log::held(&p.desc().name, "reading its parameters", t0);
        }
        for (key, job) in snapshots {
            let values = job();
            if let Some(l) = ui.lists.get_mut(&key) {
                for (id, v) in values {
                    if v.is_finite() && !l.open.contains_key(&id) {
                        l.values.insert(id, v);
||||||| 1e1823b5
            drop(p);
            if let Some(job) = values_job {
                // Automation and host changes establish the next gesture's
                // starting value without making history or replacing an active
                // gesture's baseline. No UI messages are pumped by the host here.
                let at = std::time::Instant::now();
                let values = job();
                poll_time += at.elapsed();
                ui.poll_after = Some(key);
                if let Some(l) = ui.lists.get_mut(&key) {
                    let reverse = sampler.then(|| l.params.iter().find(|entry| entry.name == "Reverse").map(|entry| entry.id)).flatten();
                    let mut cached = l.values.borrow_mut();
                    for (id, value) in values {
                        if value.is_finite() && !l.gestures.contains_key(&id) {
                            cached.insert(id, value);
                            if reverse == Some(id) { stretch.push((key, "Reverse".into(), value)); }
                        }
=======
            drop(p);
            if let Some(job) = values_job {
                // Automation and host changes establish the next gesture's
                // starting value without making history or replacing an active
                // gesture's baseline. No UI messages are pumped by the host here.
                let at = std::time::Instant::now();
                let values = job();
                poll_time += at.elapsed();
                ui.poll_after = Some(key);
                if let Some(l) = ui.lists.get_mut(&key) {
                    let waveform_switches = if sampler {
                        ["Reverse", "Normalize"].map(|name| {
                            l.params.iter().find(|entry| entry.name == name).map(|entry| (entry.id, name))
                        })
                    } else { [None; 2] };
                    let mut cached = l.values.borrow_mut();
                    for (id, value) in values {
                        if value.is_finite() && !l.gestures.contains_key(&id) {
                            cached.insert(id, value);
                            if let Some((_, name)) = waveform_switches.iter().flatten().find(|(param, _)| *param == id) {
                                stretch.push((key, (*name).into(), value));
                            }
                        }
>>>>>>> ml-new
                    }
                }
            }
        }
        // An edit in a plugin's window is an undo step (by the owner's id, so it follows moves): a gesture's from its
        // begin to its end, values sent without one joined while they come in a row.
        for (owner, id, v) in seen {
            if !owner.is_none() {
                self.state.control.saw_param(owner.0, id, v);
            }
        }
        for (owner, changed, run) in steps {
            crate::control::param_edit(&mut self.state, owner, &changed, run);
        }
        for (key,index,before,v) in undo {crate::history::param(&mut self.state,key,index,before,v);}
        self.pending_plugin_state_edits(native_edits);
        for (key,blob) in ara_changes {crate::ara::edited(self,key,blob);}
        // A knob moved in a plugin's own window is the user's edit (`Plugins::mark_edited`).
        for key in edited {
            self.plugins.mark_edited(key);
        }
        // Lemon Sampler's time-stretch knobs are the channel's own settings: the channel takes the editor's edits, so
        // its audio clips get their new length (`playlist::fit_audio`), playback and saving follow (ui/playlist.md §9c).
        // So are its root note page's: the engine applies the main pitch switch.
        let mut sample_wave_changed=false;
        for (row, name, v) in stretch {
            let Some(ch) = self.state.project.channels.get_mut(row) else { continue };
            if name=="Reverse"{let bit=os_model::SampleFx::REVERSE;let flags=if v>=0.5{ch.sound.fx.flags|bit}else{ch.sound.fx.flags&!bit};if flags!=ch.sound.fx.flags{ch.sound.fx.flags=flags;self.state.piano.dirty=true;sample_wave_changed=true;}continue;}
            if name == "Normalize" {
                let enabled = v >= 0.5;
                if ch.sound.fx.normalize != enabled {
                    ch.sound.fx.normalize = enabled;
                    sample_wave_changed = true;
                }
                continue;
            }
            let mut st = ch.sound.stretch;
            let mut misc = ch.misc;
            if crate::plugins::stretch_param(&name, v, &mut st) && st != ch.sound.stretch {
                ch.sound.stretch = st;
                self.state.piano.dirty = true;
            } else if crate::plugins::misc_param(&name, v, &mut misc) && misc != ch.misc {
                ch.misc = misc;
                self.state.piano.dirty = true;
            }
        }
        if sample_wave_changed{self.invalidate();}
        if let Some((key, index, value)) = moved {
            self.state.params.note(Tweak::Plugin { key, index });
            if let Some(value) = value { self.tweak_hint(key, index, value); }
            if crate::mixer::view(&self.state) == crate::rack_mixer::VIEW
                && let Some((n,k)) = crate::plugins::fx_of(key)
                && crate::rack_mixer::slot(&self.state,n) == Some(k)
                && crate::rack_mixer::mapped::get(&self.state,n).is_some()
            { self.invalidate(); }
        }
        for &(key, index, range, v) in &recorded {
            if let Some(target) = target_of(&self.state, key, index) {
                self.record_param(target, range, v);
            }
        }
        for (key, index) in automate {
            self.state.message = self.create_parameter_automation(key, index);
            self.invalidate();
        }
        for (key,index,event,before,fresh,eligible) in gestures {
            if let os_host::ParamEvent::Value(_,v)=event && self.state.collaborating {
                if let Some(id)=self.state.params.lists.get(&key).and_then(|l|l.params.get(index)).map(|p|p.id){self.state.params.collaboration.borrow_mut().insert((key,id),v);}
            }
            if !eligible {continue;}
            if let os_host::ParamEvent::Value(_,value)=event {
                crate::plugin_modulation::base::set(&mut self.state,key,index,value);
            }
            if let Some(target)=target_of(&self.state,key,index) {
                match event {
                    os_host::ParamEvent::Begin(_)=>self.smart_begin_parameter(target,before.unwrap_or(0.5),true),
                    os_host::ParamEvent::End(_)=>self.smart_end_parameter(target),
                    os_host::ParamEvent::Value(_,v) if fresh=>{
                        if let Some(before)=before {self.smart_begin_parameter(target,before,false);}
                        let name=clip_name(&self.state,key,index);
                        if !self.capture_control(target,&name,v){self.smart_record_value(target,name,v);}
                    }
                    _=>{}
                }
            }
        }
        for edit in std::mem::take(&mut self.state.params.record_edits) {
            match edit {
                crate::typein::Target::Knob(k)=>self.smart_record_host(&Action::Knob(k)),
                crate::typein::Target::Fader(t)=>self.smart_record_host(&Action::Fader(t)),
                crate::typein::Target::Param(k,i)=>if let Some(v)=edit_value(&self.state,k,i){self.record_plugin_parameter(k,i,v);},
                _=>{}
            }
        }
        for (target,name,value) in std::mem::take(&mut self.state.params.record_values){self.smart_record_value(target,name,value);}
    }

    /// A plugin parameter set from outside its window (a remote control) to `level`, for automation recording.
    pub(crate) fn record_plugin_param(&mut self, key: usize, index: usize, level: f64) {
        let Some(target) = target_of(&self.state, key, index) else { return };
        if crate::record::Opt::Smart.on() {
            self.smart_record_value(target, clip_name(&self.state, key, index), level);
            return;
        }
        let range = self.state.params.plugin(key).and_then(|p| p.lock().ok()?.param_info(index)).map(|i| (i.min, i.max));
        if let Some(range) = range {
            self.record_param(target, range, level);
        }
    }

    /// A press on a host control: it becomes the last tweaked parameter when it has an automation target.
    pub(crate) fn note_host_tweak(&mut self, a: &Action) {
        self.smart_begin_host(a);
        if self.automation_target(a).is_some() {
            self.state.params.note(Tweak::Host(a.clone()));
            crate::auto_targets::tweaked(self);
        }
    }

    /// Target, clip name and current value of a tweak.
    pub(crate) fn tweak_automation(&self, t: &Tweak) -> Option<(u32, String, f64)> {
        match t {
            Tweak::Plugin { key, index } => automation(&self.state, *key, *index),
            Tweak::Host(a) => self.automation_target(a),
        }
    }

    /// The hint bar shows the plugin parameter that just moved: "<owner> - <parameter>: <value>" (spec §5).
    fn tweak_hint(&mut self, key: usize, index: usize, v: f64) {
        let s = &self.state;
        let Some(id) = s.params.lists.get(&key).and_then(|l| l.params.get(index)).map(|e| e.id) else { return };
        let text = s.params.plugin(key).and_then(|plugin| {
            let guard = plugin.try_lock().ok()?;
            if let Some(job) = guard.param_text_job(id, v) {
                drop(guard);
                job()
            } else if guard.desc().format == os_host::Format::Vst3 {
                None
            } else {
                guard.param_text(id, v)
            }
        }).unwrap_or_else(|| format!("{:.0}%", v * 100.0));
        self.hint = std::borrow::Cow::Owned(format!("{}: {text}", clip_name(s, key, index)));
        self.damage_band(crate::app::HINT_RECT);
    }

    /// ADD / TOOLS menu entries for the last tweaked parameters (spec §5); returns a message.
    pub(crate) fn params_menu(&mut self, entry: MenuEntry) -> Option<String> {
        self.params_tick();
        let nth = usize::from(entry == MenuEntry::NextToLast);
        let tweak = self.state.params.last.get(nth).cloned();
        let create = tweak.as_ref().and_then(|t| self.tweak_automation(t));
        if entry == MenuEntry::Automation {
            let Some((tgt, name, v)) = create else {
                return Some("No parameter tweaked yet: move a plugin control or a knob first".into());
            };
            return crate::playlist::run(self, Cmd::CreateAutomation(tgt, name, v));
        }
        // The submenu, at the mouse (the main menu has no submenus of its own): the parameter's name, then the
        // parameter menu; "No parameter" and everything disabled while nothing was tweaked (FL observed).
        let (x, y) = self.mouse;
        let param = match tweak {
            Some(Tweak::Plugin { key, index }) => Some((key, index)),
            _ => None,
        };
        let head = create.as_ref().map_or_else(|| "No parameter".to_string(), |c| c.1.clone());
        let mut items = vec![PItem { head: true, ..PItem::new(head, Cmd::Nothing) }, PItem::head("Automation")];
        let link = param.map(|(key, index)| link_target(&self.state, key, index));
        items.extend(parameter_items(&self.state, param, create, link));
        items.extend([PItem::sep(), PItem::not_yet("Override temporary mapping...")]);
        self.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
        self.invalidate();
        None
    }

    /// "Create automation clip" from a plugin's own parameter menu (host link, spec §6): parameter `index` of instance
    /// `key`. Returns a message.
    pub(crate) fn params_automate(&mut self, key: usize, index: usize) -> Option<String> {
        self.params_tick();
        self.create_parameter_automation(key, index)
    }

    fn create_parameter_automation(&mut self, key: usize, index: usize) -> Option<String> {
        let Some((tgt, name, v)) = automation(&self.state, key, index) else {
            return Some("This parameter cannot be automated".into());
        };
        crate::playlist::run(self, Cmd::CreateAutomation(tgt, name, v))
    }

    /// Parameter commands (popup menus).
    pub(crate) fn params_cmd(&mut self, c: PCmd) -> Option<String> {
        match c {
            PCmd::Browse(key) => self.browse_params(key),
            PCmd::Copy(key, index) => {
                self.state.value_clip = value_of(&self.state, key, index);
                None
            }
            PCmd::Paste(key, index) => {
                let v = self.state.value_clip?;
                self.params_set(key, index, v)
            }
            PCmd::Set(key, index, v) => self.params_set(key, index, v),
            PCmd::EditClip(ch) => {
                let found = crate::playlist::reveal_source(&mut self.state, ch);
                self.invalidate();
                let name = self.state.project.channel(ch).and_then(|c| c.name.clone()).unwrap_or_else(|| "the automation clip".into());
                (!found).then(|| format!("No clip of \"{name}\" in this arrangement"))
            }
        }
    }

    /// Parameter `index` of instance `key` set to `v` from a menu (Paste value, Set...): a host edit (spec §2) that
    /// counts as the user's edit of the plugin; one undo step, "Plugin parameter" (`control::param_set`). Returns a message
    /// when the plugin did not take it.
    fn params_set(&mut self, key: usize, index: usize, v: f64) -> Option<String> {
        if crate::mixer::locked_effect(&self.state, key) { return Some(crate::mixer::LOCK_MESSAGE.into()); }
        let before = edit_value(&self.state, key, index);
        let ok = set_param_value(&mut self.state, key, index, v);
        if ok {
<<<<<<< HEAD
            crate::control::param_set(&mut self.state, key, index, before, v);
||||||| 1e1823b5
            crate::history::param(&mut self.state, key, index, before, v);
=======
            crate::plugin_modulation::base::set(&mut self.state,key,index,v);
            crate::history::param(&mut self.state, key, index, before, v);
>>>>>>> ml-new
            self.plugins.mark_edited(key);
            self.record_plugin_parameter(key,index,v);
        }
        (!ok).then(|| "The plugin did not take the value".to_string())
    }

    pub(crate) fn press_generic_value(&mut self, key: usize, index: usize) {
        self.press_parameter(key, index, crate::workspace_visibility::shown(GENERIC_GESTURES_VISIBILITY));
    }

    pub(crate) fn press_mapped_value(&mut self, key: usize, index: usize) {
        self.press_parameter(key, index, true);
    }

    fn press_parameter(&mut self, key: usize, index: usize, gestures: bool) {
        use crate::app::Drag;
        let s = &self.state;
        let Some(list) = s.params.lists.get(&key) else { return };
        let Some(entry) = list.params.get(index).filter(|e| !e.read_only && !e.hidden) else { return };
        if crate::mixer::locked_effect(s, key) {
            return;
        }
        if !gestures {
            crate::typein::open(&mut self.state, crate::typein::Target::Param(key, index), self.mouse);
        } else if self.alt {
            self.state.message = self.params_set(key, index, entry.default);
            self.invalidate();
        } else if let Some(value) = edit_value(s, key, index) {
            self.drag = Some(Drag::GenericParam(ParamDrag {
                key, index, id: entry.id, plugin: list.plugin.clone(), steps: entry.steps,
                y: self.mouse.1, value, applied: value, undo_from: Some(value), moved: false,
            }));
        }
    }

    pub(crate) fn open_generic_editor(&mut self,key:usize)->bool{
        if crate::mixer::locked_effect(&self.state, key) { return false; }
        let no_editor=self.plugins.hosted.get(&key).is_some_and(|h|h.plugin.lock().is_ok_and(|p|!p.has_editor()));
        if !no_editor{return false;}
        self.state.params.generic_editor=Some(key);
        self.state.message=self.browse_params(key);
        crate::plugin_modulation::open_generic_frame(self,key);
        self.invalidate();
        true
    }

    /// "Show all parameters" (spec §6): the browser shows the instance's parameters in the Current project tab.
    pub(crate) fn browse_params(&mut self, key: usize) -> Option<String> {
        self.params_tick();
        let s = &mut self.state;
        if !s.params.has_params(key) {
            return Some("This plugin has no parameters to browse".into());
        }
        s.show_browser = true;
        s.browser_auto_hidden = false;
        s.browser_hovered = false;
        if crate::views::browser::opt(s, crate::views::browser::OPT_PARAMETERS) {
            let node = crate::views::browser::parameter_node_key(key);
            crate::views::browser::tab_clones::select_base(s, crate::views::browser::PARAMETERS_TAB);
            s.browser_search.clear();
            s.browser_open.insert(node.clone());
            s.browser_sel = Some(node);
            crate::browser::reveal(s);
            self.invalidate();
            return None;
        }
        let node = node_key(s, key)?;
        s.show_browser = true;
        crate::views::browser::tab_clones::select_base(s, PROJECT_TAB);
        s.browser_search.clear();
        let section = node.rsplit_once('/').map_or(ROOT.to_string(), |(a, _)| a.to_string());
        for k in [ROOT.to_string(), section, node.clone()] {
            s.browser_open.insert(k);
        }
        s.browser_sel = Some(node);
        crate::browser::reveal(s);
        self.invalidate();
        None
    }

    pub(crate) fn generic_param_menu(&mut self, key: usize, index: usize, x: f32, y: f32) {
        self.state.playlist.popup = param_menu(&self.state, key, index, x, y);
        self.invalidate();
    }

    /// Right-click on a browser row: a parameter row opens its automation menu (spec §6). True when handled.
    pub(crate) fn params_browser_right(&mut self, row: usize, x: f32, y: f32) -> bool {
        let rows = crate::views::browser::rows(&self.state);
        let Some(crate::views::browser::Item::Param(key, index)) = rows.get(row).map(|r| r.item.clone()) else { return false };
        self.state.playlist.popup = param_menu(&self.state, key, index, x, y);
        self.invalidate();
        true
    }

    /// A parameter row dropped on the playlist at (`track`, `tick`): an automation clip there (spec §6).
    pub(crate) fn params_drop(&mut self, key: usize, index: usize, track: u16, tick: u32) -> Option<String> {
        let (tgt, name, v) = automation(&self.state, key, index)?;
        let s = &mut self.state;
        crate::playlist::create_automation(s, tgt, &name, v);
        let arr = crate::playlist::arr_mut(s);
        if let Some(c) = arr.clips.last_mut() {
            c.position = tick;
            c.track = track;
        }
        s.piano.dirty = true;
        Some(format!("Created automation clip \"{name}\""))
    }
}

#[cfg(test)]
mod tests {
    /// ML EQ's parameters: Parametric EQ 2's 36 (Main level is the 36th), then its dynamic bands, De-harsh and the rest.
    const EQ_PARAMS: usize = 83;
    use super::*;

    #[test]
    fn targets_and_names() {
        let mut app = App::new(None);
        let s = &mut app.state;
        s.project.channels[0].name = Some("Lead".into());
        let ch = s.project.channels[0].index;
        assert_eq!(target_of(s, 0, 7), Some(target::channel_param(ch, 7)));
        assert_eq!(target_of(s, fx_key(2, 3), 35), Some(target::slot_param(2, 3, 35)));
        assert_eq!(key_of(s, Target::ChannelParam(ch, 7)), Some((0, 7)));
        assert_eq!(key_of(s, Target::SlotParam(2, 3, 35)), Some((fx_key(2, 3), 35)));
<<<<<<< HEAD
        let cutoff = Entry { id: 9, name: "Cutoff".into(), hidden: false, read_only: false, default: 1.0, steps: 0 };
        s.params.lists.insert(0, List { plugin: Weak::<Mutex<Dummy>>::new(), params: vec![cutoff], seen: crate::plugins::Look::never(), values: BTreeMap::new(), open: BTreeMap::new(), read_at: std::time::Instant::now(), reread: false, gestures: Default::default() });
||||||| 1e1823b5
        let cutoff = Entry { id: 9, name: "Cutoff".into(), hidden: false, read_only:false, default: 1.0, steps: 0 };
        s.params.lists.insert(0, List { poll_index: 0, plugin: Weak::<Mutex<Dummy>>::new(), params: vec![cutoff], seen: crate::plugins::Look::never(), values:Default::default(),gestures:Default::default() });
=======
        let cutoff = Entry { id: 9, name: "Cutoff".into(), hidden: false, read_only:false, automatable:true, default: 1.0, steps: 0 };
        s.params.lists.insert(0, List { uid:String::new(), revision: 0, poll_index: 0, plugin: Weak::<Mutex<Dummy>>::new(), params: vec![cutoff], seen: crate::plugins::Look::never(), values:Default::default(),gestures:Default::default() });
>>>>>>> ml-new
        assert_eq!(clip_name(s, 0, 0), "Lead - Cutoff");
        // Last tweaked keeps the two newest, newest first, without repeats.
        let p = &mut s.params;
        p.note(Tweak::Plugin { key: 0, index: 0 });
        p.note(Tweak::Host(Action::Tempo));
        p.note(Tweak::Plugin { key: 0, index: 0 });
        assert_eq!(p.last, vec![Tweak::Plugin { key: 0, index: 0 }, Tweak::Host(Action::Tempo)]);
    }

    /// "Most recent" follows its plugin's parameter when the plugin's rack row moves, and is forgotten when the row goes.
    #[test]
    fn the_most_recent_parameter_follows_its_row() {
        let mut app = App::new(None);
        app.state.params.last = vec![Tweak::Plugin { key: 2, index: 5 }, Tweak::Plugin { key: fx_key(3, 1), index: 2 }];
        app.remap_rows(&|r| Some(match r {
            1 => 2,
            2 => 1,
            r => r,
        }));
        assert_eq!(app.state.params.last, vec![Tweak::Plugin { key: 1, index: 5 }, Tweak::Plugin { key: fx_key(3, 1), index: 2 }]);
        app.remap_rows(&|r| (r != 1).then_some(r));
        assert_eq!(app.state.params.last, vec![Tweak::Plugin { key: fx_key(3, 1), index: 2 }], "its row went");
    }

    /// The built-in EQ in a mixer slot: "Show all parameters" lists its parameters in the browser, a parameter row makes
    /// an automation clip (menu or drop on the playlist) aimed at the slot parameter and named after it, clip values read
    /// as the plugin's text, and the last tweaked parameter feeds the ADD / TOOLS entries.
    #[test]
    fn optional_parameters_tab_persists_searches_and_automates_correct_instance() {
        use crate::views::browser as view;
        use crate::browser::BCmd;
        let mut a = App::new(None);
        assert!(!view::tabs(&a.state).iter().any(|t| t.0 == view::PARAMETERS_TAB));
        a.browser_cmd(BCmd::Toggle(view::OPT_PARAMETERS));
        assert!(view::tabs(&App::new(None).state).iter().any(|t| t.0 == view::PARAMETERS_TAB));
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.reset_hosted();
        a.plugins.effects = crate::plugins::builtin_effects();
        for slot in [1, 2] {
            a.state.project.mixer[2].slots[slot] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: crate::plugins::EQ_FILE_NAME.into(), state: lemon_parametric_eq_2::params::default_state() });
        }
        a.sync_effects();
        a.browser_act(&Action::BrowserTab(view::PARAMETERS_TAB));
        let mut canvas = os_ui::Canvas::new(1280, 800, 1.).unwrap();
        a.state.show_browser = true;
        a.paint(&mut canvas, None);
        a.mouse_move(4.,view::list_top(&a.state)+8.);
        a.paint(&mut canvas,None);
        assert!(a.hits.iter().any(|h| h.action == Action::BrowserTab(view::PARAMETERS_TAB)));
        let keys = [fx_key(2, 1), fx_key(2, 2)];
        for key in keys { a.state.browser_open.insert(view::parameter_node_key(key)); }
        let rows = view::rows(&a.state);
        // ML EQ: the 36 parameters of the Parametric EQ 2 it plays, then its dynamics (`EQ_PARAMS`).
        for key in keys { assert_eq!(rows.iter().filter(|r| matches!(r.item, view::Item::Param(k, _) if k == key)).count(), EQ_PARAMS); }
        assert_ne!(view::parameter_node_key(keys[0]), view::parameter_node_key(keys[1]));
        a.state.browser_search = "main level".into();
        let rows = view::rows(&a.state);
        assert_eq!(rows.iter().filter(|r| matches!(r.item, view::Item::Param(_, 35))).count(), 2);
        let row = rows.iter().position(|r| r.item == view::Item::Param(keys[1], 35)).unwrap();
        assert!(a.params_browser_right(row, 10., 10.));
        let menu = a.state.playlist.popup.take().unwrap();
        let create = menu.items.iter().find(|i| i.label == "Create automation clip").unwrap();
        assert!(matches!(create.cmd, Cmd::CreateAutomation(t, _, _) if t == target::slot_param(2, 2, 35)));
        crate::playlist::run(&mut a, create.cmd.clone());
        assert_eq!(a.state.project.automations.last().unwrap().target(), Some(target::slot_param(2, 2, 35)));
        assert_eq!(a.browse_params(keys[0]), None);
        assert_eq!(a.state.browser_tab, view::PARAMETERS_TAB);
        assert_eq!(a.state.browser_sel.as_deref(), Some(view::parameter_node_key(keys[0]).as_str()));
        a.browser_cmd(BCmd::Toggle(view::OPT_PARAMETERS));
        assert_eq!(a.state.browser_tab, 0);
        assert!(!view::tabs(&App::new(None).state).iter().any(|t| t.0 == view::PARAMETERS_TAB));
    }

    #[test]
    fn slot_plugin_parameters_browse_and_automate() {
        use crate::views::browser::{rows, Item};
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.reset_hosted();
        a.plugins.effects = crate::plugins::builtin_effects();
        let eq = os_model::SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: crate::plugins::EQ_FILE_NAME.into(), state: lemon_parametric_eq_2::params::default_state() };
        a.state.project.mixer[2].slots[1] = Some(eq);
        a.sync_effects();
        let key = fx_key(2, 1);
        assert_eq!(a.browse_params(key), None);
        assert_eq!(a.state.params.visible(key).count(), EQ_PARAMS);
        let node = "1:Current project/Effects/ML EQ (Bus 2)";
        assert_eq!((a.state.show_browser, a.state.browser_tab, a.state.browser_sel.as_deref()), (true, PROJECT_TAB, Some(node)));
        let list = rows(&a.state);
        let names: Vec<&str> = list.iter().filter(|r| matches!(r.item, Item::Param(k, _) if k == key)).map(|r| r.label.as_str()).collect();
        assert_eq!((names.len(), names[0], names[35]), (EQ_PARAMS, "Band 1 level", "Main level"));
        assert_eq!(row_hint(&a.state, key, 0), "Band 1 level: 0.0dB");

        assert!(a.params_menu(ADD_LAST).is_some_and(|m| m.starts_with("No parameter")));
        assert_eq!(a.params_menu(TOOLS_LAST), None);
        let menu = a.state.playlist.popup.take().unwrap();
        assert_eq!((menu.items[0].label.as_ref(), menu.items[0].head), ("No parameter", true));
        assert!(menu.items.iter().any(|i| i.label == "Create automation clip" && !i.enabled));

        // Right-click a parameter row: its automation menu.
        let row = list.iter().position(|r| r.item == Item::Param(key, 35)).unwrap();
        assert!(a.params_browser_right(row, 10.0, 10.0));
        let menu = a.state.playlist.popup.take().unwrap();
        let tgt = target::slot_param(2, 1, 35);
        let create = menu.items.iter().find(|i| i.label == "Create automation clip").unwrap();
        assert_eq!(create.cmd, Cmd::CreateAutomation(tgt, "ML EQ - Bus 2 - Main level".into(), 0.5));
        // A plugin parameter's stored units aren't known: no initial value (spec: ui/settings-choices.md "Advanced:
        // Initialize controls automatically").
        let init = menu.items.iter().find(|i| i.label == crate::init::INIT_LABEL).unwrap();
        assert!(!init.enabled && matches!(init.cmd, Cmd::NotYet(_)));
        // Copy value (main level), then paste another value onto band 1 level.
        crate::playlist::run(&mut a, Cmd::Param(PCmd::Copy(key, 35)));
        assert_eq!(a.state.value_clip, Some(0.5));
        a.state.value_clip = Some(0.75);
        assert_eq!(crate::playlist::run(&mut a, Cmd::Param(PCmd::Paste(key, 0))), None);
        a.plugins.hosted[&key].plugin.lock().unwrap().idle();
        assert!((value_of(&a.state, key, 0).unwrap() - 0.75).abs() < 1e-6);

        // Dropped on the playlist: a clip there, aimed at the parameter.
        let msg = a.params_drop(key, 35, 3, 384);
        assert_eq!(msg.as_deref(), Some("Created automation clip \"ML EQ - Bus 2 - Main level\""));
        let ch = a.state.project.channels.last().unwrap().index;
        assert_eq!(a.state.project.automations.last().map(|x| (x.channel, x.target())), Some((ch, Some(tgt))));
        let clip = crate::playlist::arr_mut(&mut a.state).clips.last().cloned().unwrap();
        assert_eq!((clip.position, clip.track, clip.source), (384, 3, os_model::ClipSource::Channel(ch)));
        assert_eq!(value_text(&a.state, Target::SlotParam(2, 1, 0), 1.0).as_deref(), Some("30.0dB"));

<<<<<<< HEAD
        // Last tweaked: nothing yet ("No parameter", disabled entries), then a plugin parameter; a second clip on it
        // gets a numbered name.
        assert!(a.params_menu(MenuEntry::Automation).is_some_and(|m| m.starts_with("No parameter")));
        assert_eq!(a.params_menu(MenuEntry::Last), None);
        let menu = a.state.playlist.popup.take().unwrap();
        assert_eq!((menu.items[0].label.as_ref(), menu.items[0].head), ("No parameter", true));
        assert!(menu.items.iter().any(|i| i.label == "Create automation clip" && !i.enabled));
||||||| 1e1823b5
        // Last tweaked: nothing yet ("No parameter", disabled entries), then a plugin parameter; a second clip on it
        // gets a numbered name.
        assert!(a.params_menu(ADD_LAST).is_some_and(|m| m.starts_with("No parameter")));
        assert_eq!(a.params_menu(TOOLS_LAST), None);
        let menu = a.state.playlist.popup.take().unwrap();
        assert_eq!((menu.items[0].label.as_ref(), menu.items[0].head), ("No parameter", true));
        assert!(menu.items.iter().any(|i| i.label == "Create automation clip" && !i.enabled));
=======
        // Pasting is a host edit. A second clip for an existing target gets a numbered name.
        assert_eq!(a.state.params.last.first(), Some(&Tweak::Plugin { key, index: 0 }));
>>>>>>> ml-new
        a.state.params.note(Tweak::Plugin { key, index: 35 });
        a.params_menu(MenuEntry::Automation);
        let last = a.state.project.channels.last().unwrap();
        assert_eq!(last.name.as_deref(), Some("ML EQ - Bus 2 - Main level #2"));
        // A plugin's own knob menu (host link): a clip on band 1 frequency.
        a.params_automate(key, 7);
        let last = a.state.project.channels.last().unwrap();
        assert_eq!(last.name.as_deref(), Some("ML EQ - Bus 2 - Band 1 freq"));
        assert_eq!(a.state.project.automations.last().and_then(|x| x.target()), Some(target::slot_param(2, 1, 7)));
        a.note_host_tweak(&Action::Tempo);
        assert_eq!(a.params_menu(MenuEntry::NextToLast), None);
        let menu = a.state.playlist.popup.take().unwrap();
        assert!(menu.items.iter().any(|i| matches!(&i.cmd, Cmd::CreateAutomation(t, _, _) if *t == tgt)));
    }

    /// The app with the built-in EQ hosted in mixer track 2's slot 2, its parameters listed in the browser.
    fn eq_app() -> (App, usize) {
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.reset_hosted();
        a.plugins.effects = crate::plugins::builtin_effects();
        let eq = os_model::SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: crate::plugins::EQ_FILE_NAME.into(), state: lemon_parametric_eq_2::params::default_state() };
        a.state.project.mixer[2].slots[1] = Some(eq);
        a.sync_effects();
        let key = fx_key(2, 1);
        assert_eq!(a.browse_params(key), None);
        (a, key)
    }

    fn modulated_app() -> (App, usize, Arc<Mutex<Vec<os_host::ParamEvent>>>) {
        use os_model::modulation::{Owner,Plugin,Route,Source};
        let (mut app,key)=eq_app();
        let desc=app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events=Arc::new(Mutex::new(Vec::new()));
        let plugin=CapturePlugin{delay:std::time::Duration::ZERO,bank:1,desc,events:events.clone(),value:0.9,snapshot:None,reads:Default::default()};
        app.plugins.hosted.insert(key,crate::plugins::Hosted::new(Arc::new(Mutex::new(plugin))));
        let mut modulation=Plugin::new(Owner::Effect(2,1));
        modulation.sources=vec![Source::default();2];
        modulation.routes=vec![Route{source:0,parameter:0,base:0.4,amount:0.25},Route{source:1,parameter:0,base:0.4,amount:0.1}];
        app.state.project.plugin_modulation=vec![modulation];
        app.params_tick();app.state.history.reset();
        app.state.params.playback.insert(Target::SlotParam(2,1,0),0.9);
        (app,key,events)
    }

    fn assert_base(app:&App,key:usize,want:f64) {
        assert_eq!(edit_value(&app.state,key,0),Some(want));
        assert!(app.state.project.plugin_modulation[0].routes.iter().all(|route|route.base==want),"all sources share one unmodulated parameter value");
    }

    #[test]
    fn modulated_manual_menu_typein_and_drag_edit_the_base_and_undo() {
        let (mut app,key,_)=modulated_app();
        assert_eq!(param_value(&app.state,key,0),Some(0.9));
        assert_base(&app,key,0.4);
        assert_eq!(automation(&app.state,key,0).unwrap().2,0.4,"a new clip starts at the base");
        app.params_cmd(PCmd::Set(key,0,0.6));assert_base(&app,key,0.6);
        crate::history::undo(&mut app.state);assert_base(&app,key,0.4);
        crate::history::redo(&mut app.state);assert_base(&app,key,0.6);

        // A later effective readback must not become the before-value of a manual type-in.
        app.state.params.playback.insert(Target::SlotParam(2,1,0),0.95);
        crate::typein::accept(&mut app.state,crate::typein::Target::Param(key,0),true,"0.3");
        assert_base(&app,key,0.3);
        app.params_tick();assert_base(&app,key,0.3);
        crate::history::undo(&mut app.state);assert_base(&app,key,0.6);
        crate::history::redo(&mut app.state);assert_base(&app,key,0.3);

        app.state.params.playback.insert(Target::SlotParam(2,1,0),0.95);
        app.mouse=(100.,100.);app.press_generic_value(key,0);
        app.mouse_move(100.,84.);app.mouse_up();
        let dragged=edit_value(&app.state,key,0).unwrap();
        assert!(dragged>0.3 && dragged<0.9,"drag starts at the stored base, not moving output");
        crate::history::undo(&mut app.state);assert_base(&app,key,0.3);
        crate::history::redo(&mut app.state);assert_base(&app,key,dragged);
    }

    #[test]
    fn modulated_editor_sync_is_readback_and_gestures_keep_base_history() {
        use os_host::ParamEvent::{Begin,Value,End,Sync};
        let (mut app,key,events)=modulated_app();
        events.lock().unwrap().extend([Sync(7,0.95)]);app.params_tick();
        assert_base(&app,key,0.4);assert_eq!(app.state.history.len(),0);
        events.lock().unwrap().extend([Begin(7),Value(7,0.6),End(7),Begin(7),Value(7,0.7),End(7)]);
        app.params_tick();assert_base(&app,key,0.7);assert_eq!(app.state.history.len(),2);
        crate::history::undo(&mut app.state);assert_base(&app,key,0.6);
        crate::history::undo(&mut app.state);assert_base(&app,key,0.4);
        crate::history::redo(&mut app.state);assert_base(&app,key,0.6);
        crate::history::redo(&mut app.state);assert_base(&app,key,0.7);

        // Capture's stale-event guard governs clip creation, not the underlying user edit.
        app.state.params.capture_pending.insert(key);
        events.lock().unwrap().extend([Begin(7),Value(7,0.2),End(7)]);app.params_tick();
        assert_base(&app,key,0.2);
    }

    #[test]
    fn modulated_remote_relative_input_uses_and_updates_the_base() {
        use crate::remote::{Link,Mode};
        let (mut app,key,_)=modulated_app();
        let target=crate::typein::Target::Param(key,0);
        let mut link=Link::new(0,21,target);link.mode=Mode::RelativeTwosComplement;
        crate::remote::add(link,true);
        assert!(app.remote_cc("Synthetic modulation controller",0,21,1));
        let up=edit_value(&app.state,key,0).unwrap();
        assert!(up>0.4 && up<0.5,"relative input starts at the base, not effective output");
        assert!(app.remote_cc("Synthetic modulation controller",0,21,127));
        assert!((edit_value(&app.state,key,0).unwrap()-0.4).abs()<1e-6);
        crate::remote::remove(target);
    }

    #[test]
    fn modulated_opaque_editor_burst_is_one_native_and_base_undo_transaction() {
        opaque_editor_burst(false);
    }
    #[test]
    #[cfg(plugin_windows)]
    fn modulated_late_native_requests_keep_pre_event_bases_and_batch_history() {
        opaque_editor_burst(true);
    }
    fn opaque_editor_burst(late:bool) {
        use os_host::ParamEvent::{Begin,Value,End};
        let (mut app,key,events)=modulated_app();
        let desc=app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let inner=CapturePlugin{delay:std::time::Duration::ZERO,bank:1,desc,events:events.clone(),value:0.4,snapshot:None,reads:Default::default()};
        let concrete=Arc::new(Mutex::new(OpaqueCapturePlugin{inner,state:serde_json::json!({"params":{"value":0.4},"fields":{"repeat":"before","keep":9}}),edits:Vec::new(),loads:0}));
        app.plugins.hosted.insert(key,crate::plugins::Hosted::new(concrete.clone()));
        app.params_tick();app.state.history.reset();
        let before=crate::plugin_modulation::base::all(&app.state);
        let patches=vec![
            serde_json::json!({"params":{"value":0.4},"fields":{"repeat":"before","added":null}}).to_string(),
            serde_json::json!({"params":{"value":0.6},"fields":{"repeat":"middle","added":"middle"}}).to_string(),
        ];
        {
            let mut plugin=concrete.lock().unwrap();
            plugin.state["fields"]["repeat"]=serde_json::json!("final");
            plugin.state["fields"]["added"]=serde_json::json!("final");
            if !late {plugin.edits=patches.clone();}
        }
        events.lock().unwrap().extend([Begin(7),Value(7,0.6),End(7),Begin(7),Value(7,0.7),End(7)]);
        app.params_tick();assert_base(&app,key,0.7);
        if late {
            #[cfg(plugin_windows)]
            {
                let mut requests:Vec<_>=patches.into_iter().map(|edit|crate::plugins::Request::StateEdit(key,edit)).collect();
                requests.push(crate::plugins::Request::Close(key));
                app.record_plugin_state_requests(&mut requests,&before);
                assert!(matches!(requests.as_slice(),[crate::plugins::Request::Close(k)] if *k==key),"unrelated requests keep their order and content");
            }
        }
        assert_eq!(app.state.history.len(),1);
        crate::history::undo(&mut app.state);assert_base(&app,key,0.4);
        {
            let plugin=concrete.lock().unwrap();
            assert_eq!(plugin.inner.value,0.4);
            assert_eq!(plugin.state["fields"],serde_json::json!({"repeat":"before","keep":9}));
        }
        crate::history::redo(&mut app.state);assert_base(&app,key,0.7);
        {
            let plugin=concrete.lock().unwrap();
            assert_eq!(plugin.inner.value,0.7);
            assert_eq!(plugin.state["fields"],serde_json::json!({"repeat":"final","added":"final","keep":9}));
        }
        app.params_tick();assert_eq!(app.state.history.len(),1,"restoration does not echo native edits");

        // Saving may observe the engine's effective value. It must keep the
        // separate base authority and never load/mutate opaque vendor state.
        concrete.lock().unwrap().inner.value=0.95;
        let before_loads=concrete.lock().unwrap().loads;
        let path=std::env::temp_dir().join(format!("ml-modulation-base-{}-{late}.mlp",std::process::id()));
        app.save_copy(path.clone()).expect("save allowed").expect("save copy");
        assert_eq!(concrete.lock().unwrap().loads,before_loads,"save does not temporarily restore vendor parameters");
        assert_eq!(concrete.lock().unwrap().inner.value,0.95);
        let bytes=std::fs::read(&path).unwrap();let _=std::fs::remove_file(&path);
        let file=os_flp::FlpFile::parse(&bytes).unwrap();
        let reopened=os_flp::project::load(&file).unwrap();
        assert_eq!(reopened.plugin_modulation[0].routes[0].base,0.7,"reopened baseline is independent of the saved effective vendor value");
    }

    #[test]
    fn modulated_host_program_and_parameter_preset_rebase_following_manual_undo() {
        let (mut app,key,_)=modulated_app();
        let message=crate::presets::run(&mut app,crate::presets::PCmd::Native(key,0,1));
        assert_eq!(message.as_deref(),Some("Preset: Bright"));
        app.params_tick();assert_base(&app,key,0.8);
        crate::typein::accept(&mut app.state,crate::typein::Target::Param(key,0),true,"0.3");
        crate::history::undo(&mut app.state);assert_base(&app,key,0.8);

        let desc=app.plugins.descriptor(key).unwrap();
        let header=crate::presets::Header{plugin:desc.name.clone(),id:desc.uid(),format:desc.format.as_str().into(),body:String::new()};
        let path=std::env::temp_dir().join(format!("ml-modulation-preset-{}.ospreset",std::process::id()));
        std::fs::write(&path,crate::presets::encode_params(&header,&[("Peak Reduction".into(),0.25)])).unwrap();
        let message=crate::presets::run(&mut app,crate::presets::PCmd::Load(key,path.clone()));
        let _=std::fs::remove_file(path);
        assert!(message.as_deref().is_some_and(|m|m.starts_with("Preset:")));
        assert_base(&app,key,0.25);
        crate::typein::accept(&mut app.state,crate::typein::Target::Param(key,0),true,"0.6");
        crate::history::undo(&mut app.state);assert_base(&app,key,0.25);
    }

    /// The parameter menu of a browser parameter row (right-click).
    fn row_menu(a: &mut App, key: usize, index: usize) -> Popup {
        use crate::views::browser::{rows, Item};
        let row = rows(&a.state).iter().position(|r| r.item == Item::Param(key, index)).unwrap();
        assert!(a.params_browser_right(row, 10.0, 10.0));
        a.state.playlist.popup.take().unwrap()
    }

    fn entry(m: &Popup, label: &str) -> PItem {
        m.items.iter().find(|i| i.label == label).cloned().unwrap_or_else(|| panic!("no {label:?}"))
    }

    /// The parameter menu's entries past "Create automation clip" (spec §5.1, §5.2): the event entries greyed (Edit
    /// events "not yet", the other two disabled as FL shows them); "Set..." lists a stepped parameter's values by the
    /// plugin's text and a continuous one's default and quarter values, the current one marked, and a pick sets the
    /// parameter; "Edit automation clip..." is enabled once a clip drives the parameter and shows that clip in the
    /// playlist; "MIDI learn..." is ticked while a clip drives the parameter or a controller is linked to it.
    /// Set... is one undo step, "Plugin parameter": Ctrl+Z puts the parameter back, redo sets it again; a pick of the
    /// value it has makes none (OS, `control::param_set`).
    /// A plugin parameter set from the app makes the project unsaved, as its state is saved with it; a copy written (an
    /// autosave) leaves it so, saving clears it.
    #[test]
    fn a_plugin_parameter_change_is_unsaved() {
        let (mut a, key) = eq_app();
        a.mark_saved();
        assert!(!a.unsaved());
        crate::playlist::run(&mut a, Cmd::Param(PCmd::Set(key, 35, 1.0)));
        assert!(a.unsaved(), "a parameter set");
        let copy = std::env::temp_dir().join(format!("lemon-unsaved-copy-{}.flp", std::process::id()));
        assert_eq!(a.save_copy(copy.clone()), Some(Ok(())));
        let _ = std::fs::remove_file(&copy);
        assert!(a.unsaved(), "after a copy");
        a.mark_saved();
        assert!(!a.unsaved(), "saved");
    }

    #[test]
    fn parameter_set_is_an_undo_step() {
        let (mut a, key) = eq_app();
        let idle = |a: &App| a.plugins.hosted[&key].plugin.lock().unwrap().idle();
        let v0 = value_of(&a.state, key, 35).unwrap();
        a.state.history.reset();
        crate::playlist::run(&mut a, Cmd::Param(PCmd::Set(key, 35, 1.0)));
        idle(&a);
        assert!((value_of(&a.state, key, 35).unwrap() - 1.0).abs() < 1e-6);
        // The newest step by its number: "Show recent changes at the top" turns the list round.
        let h = &a.state.history;
        assert_eq!(h.entries(&a.state.session.settings).into_iter().find(|e| e.0 == h.at()).map(|e| e.1), Some(crate::control::command::PLUGIN_PARAMETER));
        assert_eq!(crate::history::undo(&mut a.state).as_deref(), Some(crate::control::command::PLUGIN_PARAMETER));
        a.host_commands();
        idle(&a);
        assert!((value_of(&a.state, key, 35).unwrap() - v0).abs() < 1e-6, "back");
        assert_eq!(crate::history::redo(&mut a.state).as_deref(), Some(crate::control::command::PLUGIN_PARAMETER));
        a.host_commands();
        idle(&a);
        assert!((value_of(&a.state, key, 35).unwrap() - 1.0).abs() < 1e-6, "redone");
        crate::playlist::run(&mut a, Cmd::Param(PCmd::Set(key, 35, 1.0)));
        assert_eq!(a.state.history.len(), 1, "the same value again");
    }

    #[test]
    fn parameter_menu_set_edit_clip_and_link() {
        let (mut a, key) = eq_app();
        let m = row_menu(&mut a, key, 35);
        // spec: ui/event-editor.md §1: the parameter's events, in the range the plugin states.
        let ev = entry(&m, "Edit automation");
        assert!(ev.enabled && matches!(ev.cmd, Cmd::EditEvents(_, _, _, Some(_))), "{:?}", ev.cmd);
        // ui/event-editor.md §3a: a second editor window, on the same control and range.
        let win = entry(&m, "Edit automation in a window");
        assert!(win.enabled && matches!(win.cmd, Cmd::EditEventsWindow(_, _, _, Some(_))), "{:?}", win.cmd);
        let piano = entry(&m, "Edit automation in piano roll");
        assert!(!piano.enabled && piano.cmd == Cmd::Nothing);
        assert!(!entry(&m, "Edit automation clip...").enabled);
        assert!(!entry(&m, "Override global mapping...").enabled);
        assert_eq!(entry(&m, "MIDI learn...").mark, Mark::Check(false));

        // Set... on Main level (continuous, at its default 0.5): default, then the quarters, with the plugin's text.
        let set = entry(&m, "Set...");
        assert!(set.enabled);
        let labels: Vec<&str> = set.children.iter().map(|i| i.label.as_ref()).collect();
        assert_eq!(labels.len(), 7);
        assert!(labels[0].starts_with("Default (") && labels[2].starts_with("Minimum (") && labels[6].starts_with("Maximum ("), "{labels:?}");
        assert!(set.children[1].sep);
        let marked: Vec<&str> = set.children.iter().filter(|i| i.mark == Mark::Radio(true)).map(|i| i.label.as_ref()).collect();
        assert_eq!(marked.len(), 2, "the default and 50%: {labels:?}");
        let max = set.children[6].cmd.clone();
        assert_eq!(max, Cmd::Param(PCmd::Set(key, 35, 1.0)));
        assert_eq!(crate::playlist::run(&mut a, max), None);
        a.plugins.hosted[&key].plugin.lock().unwrap().idle();
        assert!((value_of(&a.state, key, 35).unwrap() - 1.0).abs() < 1e-6);
        let set = entry(&row_menu(&mut a, key, 35), "Set...");
        assert_eq!(set.children.iter().position(|i| i.mark == Mark::Radio(true)), Some(6), "Maximum is marked now");

        // A stepped parameter (Band 1 type): one entry per value, named by the plugin.
        let steps = a.state.params.lists[&key].params[21].steps;
        assert!((1..=SET_STEPS).contains(&steps), "{steps}");
        let set = entry(&row_menu(&mut a, key, 21), "Set...");
        assert_eq!(set.children.len(), steps as usize + 1);
        let last = set.children.last().unwrap();
        let text = param_text_of(&a, key, 21, 1.0);
        assert_eq!(last.label.as_ref(), text);
        crate::playlist::run(&mut a, last.cmd.clone());
        a.plugins.hosted[&key].plugin.lock().unwrap().idle();
        assert!((value_of(&a.state, key, 21).unwrap() - 1.0).abs() < 1e-6);

        // A clip on Main level: Edit automation clip... is enabled and Link to controller... ticked.
        let (tgt, name, v) = automation(&a.state, key, 35).unwrap();
        crate::playlist::run(&mut a, Cmd::CreateAutomation(tgt, name, v));
        let ch = a.state.project.channels.last().unwrap().index;
        let m = row_menu(&mut a, key, 35);
        assert_eq!(entry(&m, "MIDI learn...").mark, Mark::Check(true));
        let edit = entry(&m, "Edit automation clip...");
        assert_eq!((edit.enabled, &edit.cmd), (true, &Cmd::Param(PCmd::EditClip(ch))));
        // Picked: the clip is the current source, selected and in view, the playlist in front.
        let clip = crate::playlist::clips(&a.state).iter().position(|c| c.source == os_model::ClipSource::Channel(ch)).unwrap();
        let first = crate::playlist::clips(&a.state)[clip].clone();
        a.state.playlist.sel.clear();
        a.state.playlist_scroll = (5000.0, 900.0);
        a.state.raise(crate::app::Win::Mixer);
        assert_eq!(crate::playlist::run(&mut a, edit.cmd), None);
        let s = &a.state;
        assert_eq!((s.playlist.source, s.playlist.picker), (Some(os_model::ClipSource::Channel(ch)), crate::playlist::PickKind::Automation));
        assert_eq!(s.playlist.sel, vec![clip]);
        assert_eq!(s.playlist_scroll.1, crate::playlist::Rows::new(s).top(first.track));
        assert!(s.playlist_scroll.0 < 5000.0);
        assert_eq!(s.z.last(), Some(&crate::app::Win::Playlist));
        // Its clips gone from the arrangement: a message, the source still picked.
        crate::playlist::arr_mut(&mut a.state).clips.retain(|c| c.source != os_model::ClipSource::Channel(ch));
        let msg = crate::playlist::run(&mut a, Cmd::Param(PCmd::EditClip(ch)));
        assert!(msg.is_some_and(|m| m.starts_with("No clip of")));
        // Another parameter: no clip, not linked; a controller linked to it ticks Link to controller... too.
        let m = row_menu(&mut a, key, 0);
        assert!(!entry(&m, "Edit automation clip...").enabled);
        assert_eq!(entry(&m, "MIDI learn...").mark, Mark::Check(false));
        crate::remote::add(crate::remote::Link::new(0, 7, crate::typein::Target::Param(key, 0)), true);
        assert_eq!(entry(&row_menu(&mut a, key, 0), "MIDI learn...").mark, Mark::Check(true));
        crate::remote::remove(crate::typein::Target::Param(key, 0));

        // TOOLS ▸ Last tweaked on the tempo (a host control): Edit automation clip... follows a tempo clip too.
        a.note_host_tweak(&Action::Tempo);
        let (tgt, name, v) = a.automation_target(&Action::Tempo).unwrap();
        crate::playlist::run(&mut a, Cmd::CreateAutomation(tgt, name, v));
        assert_eq!(a.params_menu(MenuEntry::Last), None);
        let m = a.state.playlist.popup.take().unwrap();
        let tempo = a.state.project.channels.last().unwrap().index;
        assert_eq!(entry(&m, "Edit automation clip...").cmd, Cmd::Param(PCmd::EditClip(tempo)));
        assert!(!entry(&m, "Set...").enabled, "no plugin parameter");
    }

    /// The plugin's text for value `v` of parameter `index` of instance `key`.
    fn param_text_of(a: &App, key: usize, index: usize, v: f64) -> String {
        let id = a.state.params.lists[&key].params[index].id;
        a.state.params.plugin(key).unwrap().lock().unwrap().param_text(id, v).unwrap()
    }

    /// Corpus check (OPENSTUDIO_FLP_CORPUS): automation clips made on Parametric EQ 2 slot parameters load as slot
    /// parameter targets of the hosted Lemon Parametric EQ, and every clip whose name still ends in the parameter
    /// name ("... - Band 7 freq") points at the parameter of that name: the index maps 1:1 (spec §3, §7).
    #[test]
    fn corpus_eq_automation_points_at_the_same_parameters() {
        let Some(list) = std::env::var_os("OPENSTUDIO_FLP_CORPUS") else { return };
        let text = std::fs::read_to_string(list).unwrap();
        let (mut checked, mut bad) = (0, Vec::new());
        for path in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let Some(project) = std::fs::read(path).ok().and_then(|b| os_flp::FlpFile::parse(&b).ok()).and_then(|f| os_flp::project::load(&f).ok()) else {
                continue;
            };
            let eq_slot = |t: u16, k: u8| {
                let m = project.mixer.iter().find(|m| m.index == t);
                m.and_then(|m| m.slots.get(usize::from(k))?.as_ref()).is_some_and(|p| p.name == crate::plugins::EQ_FILE_NAME)
            };
            let links: Vec<(u16, Target)> = project
                .automations
                .iter()
                .filter_map(|x| Some((x.channel, target::decode(x.target()?))))
                .filter(|&(_, t)| matches!(t, Target::SlotParam(tr, sl, _) if eq_slot(tr, sl)))
                .collect();
            if links.is_empty() {
                continue;
            }
            let mut a = App::new(None);
            a.state.session.project = crate::locked::Locked::new(project);
            a.reset_hosted();
            a.plugins.effects = crate::plugins::builtin_effects();
            a.sync_effects();
            a.params_tick();
            for (ch, t) in links {
                let s = &a.state;
                let (key, k) = key_of(s, t).unwrap();
                let param = s.params.lists.get(&key).and_then(|l| l.params.get(k)).map(|e| e.name.clone());
                assert!(param.is_some(), "{path}: {t:?} has no hosted parameter");
                let name = s.project.channels.iter().find(|c| c.index == ch).and_then(|c| c.name.clone()).unwrap_or_default();
                let base = name.rsplit_once(" #").filter(|(_, n)| n.parse::<u32>().is_ok()).map_or(name.as_str(), |(b, _)| b);
                let Some((_, tail)) = base.rsplit_once(" - ").filter(|(_, t)| t.starts_with("Band ") || t.starts_with("Main ")) else { continue };
                checked += 1;
                if param.as_deref() != Some(tail) {
                    bad.push(format!("{path}: {name:?} -> {param:?}"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
        assert!(checked >= 10, "only {checked} named EQ clips");
    }

    /// Writes a project with an automation clip on a slot plugin parameter, for opening in other software:
    /// OS_PARAM_FLP_IN (a project with a parametric EQ in a mixer slot) -> OS_PARAM_FLP_OUT, one clip on the EQ's band 1
    /// frequency (parameter OS_PARAM_K, default 7) rising from 0 to 1 over its 4 bars (spec §7).
    #[test]
    #[ignore]
    fn write_parameter_automation_project() {
        let (Some(input), Some(out)) = (std::env::var_os("OS_PARAM_FLP_IN"), std::env::var_os("OS_PARAM_FLP_OUT")) else { return };
        let k: usize = std::env::var("OS_PARAM_K").ok().and_then(|v| v.parse().ok()).unwrap_or(7);
        let mut a = App::new(None);
        a.open(input.into());
        a.plugins.effects = crate::plugins::builtin_effects();
        a.sync_effects();
        a.params_tick();
        let key = a.state.params.lists.keys().copied().find(|&k| fx_of(k).is_some()).expect("a hosted EQ slot");
        println!("{:?}", a.params_automate(key, k));
        let auto = a.state.project.automations.last_mut().unwrap();
        println!("target {:#010x}", auto.target().unwrap());
        let end = auto.points.last().map_or(16.0, |p| p.beat.max(16.0));
        auto.points = vec![os_model::AutoPoint::new(0.0, 0.0), os_model::AutoPoint::new(end, 1.0)];
        a.save_to(out.into());
        println!("{:?}", a.state.message);
    }


    #[test]
    fn smart_plugin_recording_does_not_also_write_pattern_controls() {
        use crate::record::Opt;
        use os_host::ParamEvent::Value;
        let (mut app, key) = eq_app();
        let desc = app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events = Arc::new(Mutex::new(Vec::new()));
        let plugin: Arc<Mutex<dyn os_host::Plugin>> = Arc::new(Mutex::new(CapturePlugin {
            desc, events: events.clone(), value: 0.2,
        }));
        app.plugins.hosted.insert(key, crate::plugins::Hosted::new(plugin));
        app.params_tick();
        app.state.history.reset();
        app.record_menu(0., 0.);
        app.state.playlist.popup = None;
        crate::playlist::run(&mut app, crate::playlist::Cmd::Record(Opt::Automation));
        app.toggle_record();
        app.transport.pretend_at(24., false);
        events.lock().unwrap().push(Value(7, 0.7));
        app.params_tick();
        app.transport.pretend_at(48., false);
        app.record_plugin_param(key, 0, 0.9);
        // ML Studio's smart recorder writes the clip when the pass ends, so check it after Stop.
        app.transport.stop();
        app.record_tick();
        assert!(app.state.project.pattern(app.state.pattern).unwrap().controls.is_empty(),
            "smart automation must not also create pattern control points");
        assert_eq!(app.state.project.automations.len(), 1);
        assert_eq!(app.state.history.len(), 1, "only the automation clip owns the take's undo");
        let points = &app.state.project.automations[0].points;
        assert!(points.iter().any(|p| (p.value - 0.7).abs() < 1e-6), "the plugin's own gesture is recorded");
        assert_eq!(points.last().unwrap().value, 0.9,
            "remote parameter edits continue the same smart take");
        crate::history::undo(&mut app.state);
        assert!(app.state.project.automations.is_empty());
        assert!(app.state.project.pattern(app.state.pattern).unwrap().controls.is_empty());
        crate::mixer_recording::flag(Opt::Wait, true);
        crate::mixer_recording::flag(Opt::WaitFilter, true);
        app.state.rec.waiting = true;
        app.record_plugin_param(key, 0, 0.4);
        // A test build with no audio output plays on the simulated device (`device.rs`), so playback really starts.
        assert!(!app.state.rec.waiting && app.transport.playing(),
            "remote plugin automation must release Start on input");
        app.transport.stop();
        app.record_tick();
        assert_eq!(app.state.project.automations.len(), 1);
    }

    #[test]
    fn stock_filter_and_press_automation_from_the_host_workflow() {
        use os_engine::effects::love_philter::state::{self as filter, State};
        use crate::plugins::{self, LOVE_PHILTER_FILE_NAME, PULP_FILTER, PRESS};
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.reset_hosted();
        app.plugins.effects = plugins::builtin_effects();
        let cutoff = filter::control_index(0, filter::C_CUT).unwrap();
        let mut old = State::new_default();
        old.set_param(cutoff, 64);
        app.state.project.mixer[2].slots[1] = Some(os_model::SlotPlugin {
            midi: Default::default(),
            name: LOVE_PHILTER_FILE_NAME.into(), state: old.to_bytes(),
        });
        app.state.project.mixer[2].slots[2] = Some(plugins::new_slot(PRESS));
        app.sync_effects();
        app.params_tick();
        let key = fx_key(2, 1);
        let press = fx_key(2, 2);
        assert_eq!(app.plugins.descriptor(key).unwrap().name, PULP_FILTER);
        assert_eq!(app.plugins.descriptor(press).unwrap().name, PRESS);
        assert_eq!(app.state.params.lists[&key].params[cutoff].name, "Filter 1 Cutoff frequency");
        assert_eq!(automation(&app.state, key, cutoff).unwrap().2, 0.25);
        assert!(app.state.params.lists[&key].params.iter().all(Entry::can_automate));
        assert!(app.state.params.lists[&press].params.iter().all(Entry::can_automate));
        let target = target::slot_param(2, 1, cutoff as u16);
        app.params_automate(key, cutoff); // editor host-link action
        assert_eq!(app.state.project.automations.last().unwrap().target(), Some(target));
        assert!(crate::history::undo(&mut app.state).is_some());
        assert!(app.state.project.automations.is_empty());

        assert_eq!(app.params_cmd(PCmd::Set(key, cutoff, 0.75)), None);
        app.plugins.hosted[&key].plugin.lock().unwrap().idle();
        app.params_menu(ADD_LAST);
        assert_eq!(app.state.project.automations.last().unwrap().target(), Some(target));
        assert_eq!(app.state.project.automations.last().unwrap().points[0].value, 0.75);
        let restored = app.plugins.love_philter_file_state(key).unwrap();
        assert_eq!(State::from_bytes(&restored).unwrap().param(cutoff), Some(192));

        app.toggle_automation_capture();
        let post = os_engine::effects::maximus::state::band(3, os_engine::effects::maximus::state::B_POST);
        assert_eq!(app.params_cmd(PCmd::Set(press, post, 0.4)), None);
        assert!(!app.state.params.capture_armed);
        assert_eq!(app.state.project.automations.last().unwrap().target(), Some(target::slot_param(2, 2, post as u16)));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Stock plugin automation.lmn");
        app.save_copy(path.clone()).unwrap().unwrap();
        let mut reopened = App::new(None);
        reopened.plugins.effects = plugins::builtin_effects();
        reopened.open(path);
        reopened.sync_effects();
        reopened.params_tick();
        assert_eq!(automation(&reopened.state, key, cutoff).unwrap().2, 0.75);
        assert!(reopened.state.project.automations.iter().any(|a| a.target() == Some(target)));
        assert!(automation(&reopened.state, key, usize::MAX).is_none());

        // Exercise the linked CLAP DSP: host writes must reach the filter on the next audio block.
        let plugin = reopened.plugins.hosted[&key].plugin.clone();
        let mut plugin = plugin.lock().unwrap();
        let master = plugin.param_info(filter::MASTER).unwrap().id;
        let mut run = |level| {
            assert!(plugin.set_param(master, level));
            let mut peak = 0.0f32;
            for block in 0..8 {
                let mut left: [f32; 256] = std::array::from_fn(|i| {
                    ((block * 256 + i) as f32 * 0.08).sin() * 0.2
                });
                let mut right = left;
                plugin.process_fx(48000, &mut left, &mut right);
                peak = left.into_iter().chain(right).map(f32::abs).fold(0.0f32, f32::max);
            }
            peak
        };
        assert!(run(0.8) > 0.01);
        assert!(run(0.0) < 0.0001);
    }

    #[test]
    fn stock_plugin_automation_catalog() {
        use crate::plugins;
        for list in [plugins::builtin(), plugins::builtin_effects()] {
            for available in list {
                let id = available.desc.id.clone();
                let instance = available.lib.create(&id).unwrap_or_else(|e| panic!("{}: {e}", available.desc.name));
                let p = instance.lock().unwrap();
                let mut seen = std::collections::BTreeSet::new();
                let count = (0..p.param_count()).filter_map(|i| p.param_info(i))
                    .filter(|info| info.automatable && !info.read_only && !info.hidden)
                    .inspect(|info| assert!(seen.insert(info.id), "Duplicate parameter ID in {}", available.desc.name)).count();
                eprintln!("{}: {count} automatable controls", available.desc.name);
                if matches!(available.desc.name.as_str(), "ML Filter" | "ML Press" | "ML Gain" | "ML Time Shaper" | "ML Citrus") {
                    assert!(count > 0, "{}", available.desc.name);
                }
            }
        }
    }

    #[test]
    fn automation_capture_overlays_routed_clip_and_restores_deleted_instance() {
        use os_host::ParamEvent::{Begin,Value};
        use crate::playlist as pl;
        let (mut app,key)=eq_app();
        let desc=app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events=Arc::new(Mutex::new(vec![Value(7,0.2)]));
        let plugin:Arc<Mutex<dyn os_host::Plugin>>=Arc::new(Mutex::new(CapturePlugin{desc,events:events.clone(),value:0.7}));
        app.plugins.hosted.insert(key,crate::plugins::Hosted::new(plugin));
        pl::arr_mut(&mut app.state).clips.clear();
        app.state.project.patterns[0].notes.push(os_model::Note::step(1, 0));
        pl::arr_mut(&mut app.state).clips.push(os_model::Clip::new(384,768,2,os_model::ClipSource::Pattern(1)));
        app.state.project.playlist_loop=Some((96,480));
        let before=app.state.project.clone();
        app.toggle_automation_capture();
        assert!(app.state.params.capture_armed);
        assert_eq!(app.state.project.automations.len(),before.automations.len());
        events.lock().unwrap().push(Begin(7));app.params_tick();
        assert!(app.state.params.capture_armed);
        events.lock().unwrap().extend([Value(7,0.7),Value(7,0.8)]);app.params_tick();
        assert!(!app.state.params.capture_armed);
        assert_eq!(app.state.project.automations.len(),before.automations.len()+1);
        let auto=app.state.project.automations.last().unwrap();
        assert_eq!(auto.target(),Some(target::slot_param(2,1,0)));
        assert_eq!(auto.points[0].value,0.7);
        let clip=pl::clips(&app.state).last().unwrap();
        assert_eq!((clip.track,clip.position,clip.length),(2,384,768));
        assert_eq!(app.state.playlist.automation_owners.get(&auto.channel),Some(&2));
        assert_eq!(app.state.playlist.automation_views.get(&2),Some(&auto.channel));
        assert!(app.state.project.channels.last().unwrap().name.as_ref().unwrap().contains("Peak Reduction"));
        let file=os_flp::project::create(&app.state.project).unwrap();
        let back=os_flp::project::load(&os_flp::FlpFile::parse(&file.to_bytes().unwrap()).unwrap()).unwrap();
        assert_eq!(back.automations.last().unwrap().target(),auto.target());
        assert_eq!(back.arrangement().unwrap().clips.last().unwrap().track,2);
        events.lock().unwrap().push(Value(7,0.9));app.params_tick();
        assert_eq!(app.state.project.automations.len(),before.automations.len()+1);
        crate::history::undo(&mut app.state);assert_eq!(app.state.project,before);
        app.toggle_automation_capture();app.toggle_automation_capture();
        events.lock().unwrap().push(Value(7,0.3));app.params_tick();
        assert_eq!(app.state.project,before);
        app.toggle_automation_capture();
        app.smart_record_host(&Action::Fader(2));
        assert!(!app.state.params.capture_armed);
        let overlay = pl::clips(&app.state).last().unwrap().clone();
        assert_eq!(overlay.track, 2);
        let os_model::ClipSource::Channel(ch) = overlay.source else { panic!("expected automation"); };
        let curve = app.state.project.automation(ch).unwrap().clone();
        pl::delete(&mut app.state, vec![1]);
        pl::automation_menu(&mut app.state, 2, (0.0, 0.0));
        let command = app.state.playlist.popup.as_ref().unwrap().items.iter()
            .find(|item| item.cmd == pl::Cmd::TrackAutomation(2, Some(ch))).unwrap().cmd.clone();
        pl::run(&mut app, command.clone());
        assert_eq!(pl::clips(&app.state).len(), 2);
        assert_eq!(pl::clips(&app.state)[1], overlay);
        assert_eq!(app.state.project.automation(ch), Some(&curve));
        assert_eq!(app.state.playlist.automation_views.get(&2), Some(&ch));
        pl::run(&mut app, command);
        assert_eq!(pl::clips(&app.state).len(), 2, "choosing it again must not duplicate it");
        crate::history::undo(&mut app.state);
        assert_eq!(pl::clips(&app.state).len(), 1);
        assert_eq!(app.state.project.automation(ch), Some(&curve));
    }
    /// A stand-in instance for typing `Weak` (never upgraded).
    #[test]
    fn native_plugin_touch_gestures_record_in_order_and_ignore_host_sync() {
        use os_host::ParamEvent::{Begin,Value,End,Sync};
        let (mut a,key)=eq_app();let desc=a.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events=Arc::new(Mutex::new(Vec::new()));
        let p:Arc<Mutex<dyn os_host::Plugin>>=Arc::new(Mutex::new(CapturePlugin{desc,events:events.clone(),value:0.2}));
        a.plugins.hosted.insert(key,crate::plugins::Hosted::new(p));a.params_tick();a.state.history.reset();
        crate::settings_file::set_flag("rec_automation",true);a.state.rec.armed=true;a.transport.pretend_at(96.,true);
        events.lock().unwrap().extend([Sync(7,0.1)]);a.params_tick();assert!(!a.smart_pending());
        events.lock().unwrap().extend([Begin(7),Value(7,0.4)]);a.params_tick();
        assert_eq!(a.state.rec.smart.active.len(),1);
        a.transport.pretend_at(144.,true);events.lock().unwrap().extend([Value(7,0.8),End(7)]);a.params_tick();
        assert!(a.state.rec.smart.active.is_empty());assert!(a.smart_pending());
        a.transport.pretend_at(192.,true);events.lock().unwrap().extend([Begin(7),Value(7,0.6),End(7)]);a.params_tick();
        a.smart_record_tick();a.transport.stop();a.smart_record_tick();
        assert_eq!(a.state.project.automations.len(),1,"native editor gestures reuse one clip by default");
        let clips=crate::playlist::clips(&a.state);assert_eq!(clips.last().unwrap().length,97);
        let curve=a.state.project.automations.last().unwrap();
        for (beat,want) in [(0.,0.4),(0.5,0.8),(0.75,0.8),(1.,0.6)] {
            assert!((curve.value_at(beat).unwrap()-want).abs()<1e-6,"gesture or release gap at {beat}");
        }
        assert_eq!(a.state.project.automations.last().unwrap().targets,vec![target_of(&a.state,key,0).unwrap()]);
    }
    #[test]
    #[ignore = "ML Studio's per-value plugin undo was replaced by Lemon Studio's per-gesture steps; covered by control::tests::edits_in_a_plugin_s_window_are_undo_steps"]
    fn forum_editor_gesture_undo_redo() {
        use os_host::ParamEvent::{Begin,Value,End};
        let (mut a,key)=eq_app();let desc=a.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events=Arc::new(Mutex::new(Vec::new()));
        let p:Arc<Mutex<dyn os_host::Plugin>>=Arc::new(Mutex::new(CapturePlugin{desc,events:events.clone(),value:0.2}));
        let owner=os_model::Id(0x4242);a.state.project.mixer[2].slots[1].as_mut().unwrap().id=owner;let mut h=crate::plugins::Hosted::new(p);h.owner=owner;
        a.plugins.hosted.insert(key,h);a.params_tick();a.state.history.reset();
        events.lock().unwrap().extend([Begin(7),Value(7,0.4)]);a.params_tick();
        events.lock().unwrap().extend([Value(7,0.8),End(7)]);a.params_tick();
        assert_eq!(a.state.history.len(),1);
        crate::history::undo(&mut a.state);assert_eq!(param_value(&a.state,key,0),Some(0.2));
        crate::history::redo(&mut a.state);assert_eq!(param_value(&a.state,key,0),Some(0.8));
        events.lock().unwrap().extend([Begin(7),Value(7,0.6),End(7)]);a.params_tick();
        assert_eq!(a.state.history.len(),2);crate::history::undo(&mut a.state);assert_eq!(param_value(&a.state,key,0),Some(0.8));
        a.params_tick();assert_eq!(a.state.history.len(),2,"host undo must not produce editor history");
    }
<<<<<<< HEAD
    struct CapturePlugin { desc: os_host::Descriptor, events: Arc<Mutex<Vec<os_host::ParamEvent>>>, value:f64 }
||||||| 1e1823b5
    #[test]
    fn controller_snapshot_releases_audio_lock_and_preserves_gesture_undo() {
        use os_host::ParamEvent::{Begin,Value,End};
        let (mut a,key)=eq_app();
        let desc=a.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events=Arc::new(Mutex::new(Vec::new()));
        let concrete=Arc::new(Mutex::new(CapturePlugin{delay:std::time::Duration::ZERO,bank:1,desc,events:events.clone(),value:0.2,snapshot:None,reads:Default::default()}));
        let shared:os_host::SharedPlugin=concrete.clone();
        concrete.lock().unwrap().snapshot=Some(Arc::downgrade(&shared));
        a.plugins.hosted.insert(key,crate::plugins::Hosted::new(shared));
        a.params_tick();a.state.history.reset();
        assert_eq!(concrete.lock().unwrap().reads.load(std::sync::atomic::Ordering::Relaxed),0,"first discovery uses the unlocked snapshot");
        a.state.params.lists.remove(&key);a.params_tick();
        assert_eq!(concrete.lock().unwrap().reads.load(std::sync::atomic::Ordering::Relaxed),0,"rebuilding also avoids serialized bank reads");
        events.lock().unwrap().extend([Begin(7),Value(7,0.4)]);a.params_tick();
        // Host/automation values must not replace the editor's in-flight gesture.
        concrete.lock().unwrap().value=0.9;a.params_tick();
        assert_eq!(a.state.params.lists[&key].values.borrow()[&7],0.4);
        events.lock().unwrap().extend([Value(7,0.8),End(7)]);a.params_tick();
        assert_eq!(a.state.history.len(),1);
        crate::history::undo(&mut a.state);assert_eq!(param_value(&a.state,key,0),Some(0.2));
        crate::history::redo(&mut a.state);assert_eq!(param_value(&a.state,key,0),Some(0.8));
        // A host update establishes the next before-value without adding history.
        concrete.lock().unwrap().value=0.3;a.params_tick();
        assert_eq!(a.state.params.lists[&key].values.borrow()[&7],0.3);
        assert_eq!(a.state.history.len(),1);
        events.lock().unwrap().extend([Begin(7),Value(7,0.6),End(7)]);a.params_tick();
        assert_eq!(a.state.history.len(),2);
        crate::history::undo(&mut a.state);assert_eq!(param_value(&a.state,key,0),Some(0.3));
    }
    #[test]
    fn controller_snapshot_preserves_sampler_reverse_sync() {
        let (mut a,key)=eq_app();
        let mut desc=a.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        desc.name=crate::plugins::LEMON_SAMPLER.into();
        let concrete=Arc::new(Mutex::new(CapturePlugin{delay:std::time::Duration::ZERO,bank:1,desc,events:Default::default(),value:0.,snapshot:None,reads:Default::default()}));
        let shared:os_host::SharedPlugin=concrete.clone();
        concrete.lock().unwrap().snapshot=Some(Arc::downgrade(&shared));
        a.plugins.hosted.insert(0,crate::plugins::Hosted::new(shared));a.params_tick();
        let bit=os_model::SampleFx::REVERSE;
        concrete.lock().unwrap().value=1.;a.params_tick();
        assert_ne!(a.state.project.channels[0].sound.fx.flags&bit,0);
        concrete.lock().unwrap().value=0.;a.params_tick();
        assert_eq!(a.state.project.channels[0].sound.fx.flags&bit,0);
    }
    #[test]
    fn generic_editor_exposes_values_and_plugin_programs() {
        let (mut app,key)=eq_app();
        let mut desc=app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        desc.name = "Test plugin with native programs only".into();
        let plugin=CapturePlugin{delay:std::time::Duration::ZERO,bank:1,desc,events:Default::default(),value:0.2,snapshot:None,reads:Default::default()};
        app.plugins.hosted.insert(key,crate::plugins::Hosted::new(Arc::new(Mutex::new(plugin))));
        assert!(app.open_generic_editor(key));
        assert!(app.state.show_browser && app.state.params.has_params(key));
        assert_eq!(param_value(&app.state,key,0),Some(0.2));
        assert!(set_param_value(&app.state,key,0,0.4));
        assert_eq!(param_value(&app.state,key,0),Some(0.4));
        let items=crate::presets::items(&app,key,true);
        let program=crate::presets::PCmd::Native(key,0,1);
        assert!(items.iter().any(|row| row.cmd==crate::playlist::Cmd::Preset(program.clone()) && row.label=="Bright"));
        crate::presets::run(&mut app,program);
        app.params_tick();
        assert_eq!(param_value(&app.state,key,0),Some(0.8));
        assert_eq!(app.plugins.preset_name(key).as_deref(), Some("Bright"));
        crate::presets::run(&mut app, crate::presets::PCmd::Step(key, 1));
        app.params_tick();
        assert_eq!(param_value(&app.state, key, 0), Some(0.2));
        assert_eq!(app.plugins.preset_name(key).as_deref(), Some("Soft"));
        crate::presets::run(&mut app, crate::presets::PCmd::Step(key, -1));
        app.params_tick();
        assert_eq!(param_value(&app.state, key, 0), Some(0.8));
        assert_eq!(app.plugins.preset_name(key).as_deref(), Some("Bright"));
    }
    #[test]
    fn large_controller_refresh_is_incremental_and_events_stay_immediate() {
        use os_host::ParamEvent::{Begin, Value, End};
        use std::sync::atomic::Ordering;
        let (mut app,key)=eq_app();
        let desc=app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events=Arc::new(Mutex::new(Vec::new()));
        let concrete=Arc::new(Mutex::new(CapturePlugin{delay:std::time::Duration::ZERO,bank:873,desc,events:events.clone(),value:0.2,snapshot:None,reads:Default::default()}));
        let plugin: Arc<Mutex<dyn os_host::Plugin>>=concrete.clone();
        concrete.lock().unwrap().snapshot=Some(Arc::downgrade(&plugin));
        app.plugins.hosted.insert(key,crate::plugins::Hosted::new(plugin));
        app.params_tick();
        app.state.history.reset();
        let reads=concrete.lock().unwrap().reads.clone();
        reads.store(0,Ordering::Relaxed);
        concrete.lock().unwrap().value=0.3;
        app.params_tick();
        assert_eq!(reads.load(Ordering::Relaxed),POLL_BATCH);
        // A gesture near the end of the bank must bypass the passive refresh cursor.
        let id=7+872;
        events.lock().unwrap().extend([os_host::ParamEvent::Sync(id,0.3),Begin(id),Value(id,0.8),End(id)]);
        app.params_tick();
        assert_eq!(app.state.params.lists[&key].values.borrow()[&id],0.8);
        assert_eq!(app.state.history.len(),1);
        app.key(&winit::keyboard::Key::Character("z".into()),true,false);
        assert_eq!(concrete.lock().unwrap().value,0.3,"Undo uses the immediate playback baseline, not the older polled value");
        app.key(&winit::keyboard::Key::Character("y".into()),true,false);
        assert_eq!(concrete.lock().unwrap().value,0.8);
        let before = reads.load(Ordering::Relaxed);
        for _ in 0..30 { app.params_tick(); }
        assert!(app.state.params.lists[&key].values.borrow().values().all(|&v| v==0.8));
        assert_eq!(app.state.history.len(),1,"background refresh creates no undo action");
        assert!(reads.load(Ordering::Relaxed)-before<=30*POLL_BATCH);
        app.state.params.lists.remove(&key);
        app.params_tick();
        assert_eq!(app.state.params.lists[&key].params.len(),873);
        assert_eq!(app.state.params.lists[&key].values.borrow()[&id],0.8);
    }

    #[test]
    fn controller_poll_budget_is_fair_and_never_defers_edit_events() {
        use std::sync::atomic::Ordering;
        let (mut app,key)=eq_app();
        let desc=app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        app.plugins.hosted.clear();
        let mut probes=Vec::new();
        for n in 0..3 {
            let events=Arc::new(Mutex::new(Vec::new()));
            let concrete=Arc::new(Mutex::new(CapturePlugin{delay:std::time::Duration::from_millis(3),bank:873,desc:desc.clone(),events:events.clone(),value:0.2,snapshot:None,reads:Default::default()}));
            let plugin:Arc<Mutex<dyn os_host::Plugin>>=concrete.clone();
            concrete.lock().unwrap().snapshot=Some(Arc::downgrade(&plugin));
            let reads=concrete.lock().unwrap().reads.clone();
            app.plugins.hosted.insert(key+n,crate::plugins::Hosted::new(plugin));
            probes.push((events,reads));
        }
        app.params_tick();
        for (_,reads) in &probes { reads.store(0,Ordering::Relaxed); }
        for tick in 0..9 {
            for (events,_) in &probes { events.lock().unwrap().push(os_host::ParamEvent::Value(879,0.5+tick as f64/100.)); }
            let before:usize=probes.iter().map(|(_,r)|r.load(Ordering::Relaxed)).sum();
            app.params_tick();
            let after:usize=probes.iter().map(|(_,r)|r.load(Ordering::Relaxed)).sum();
            assert_eq!(after-before,POLL_BATCH,"one slow batch exhausts the shared budget");
            for n in 0..3 { assert_eq!(app.state.params.lists[&(key+n)].values.borrow()[&879],0.5+tick as f64/100.); }
        }
        for (_,reads) in &probes { assert_eq!(reads.load(Ordering::Relaxed),3*POLL_BATCH,"no plugin starved"); }
    }

    struct CapturePlugin { delay:std::time::Duration, bank:usize, desc: os_host::Descriptor, events: Arc<Mutex<Vec<os_host::ParamEvent>>>, value:f64, snapshot:Option<Weak<Mutex<dyn os_host::Plugin>>>, reads:Arc<std::sync::atomic::AtomicUsize> }
=======
    #[test]
    fn controller_snapshot_releases_audio_lock_and_preserves_gesture_undo() {
        use os_host::ParamEvent::{Begin,Value,End};
        let (mut a,key)=eq_app();
        let desc=a.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events=Arc::new(Mutex::new(Vec::new()));
        let concrete=Arc::new(Mutex::new(CapturePlugin{delay:std::time::Duration::ZERO,bank:1,desc,events:events.clone(),value:0.2,snapshot:None,reads:Default::default()}));
        let shared:os_host::SharedPlugin=concrete.clone();
        concrete.lock().unwrap().snapshot=Some(Arc::downgrade(&shared));
        a.plugins.hosted.insert(key,crate::plugins::Hosted::new(shared));
        a.params_tick();a.state.history.reset();
        assert_eq!(concrete.lock().unwrap().reads.load(std::sync::atomic::Ordering::Relaxed),0,"first discovery uses the unlocked snapshot");
        a.state.params.lists.remove(&key);a.params_tick();
        assert_eq!(concrete.lock().unwrap().reads.load(std::sync::atomic::Ordering::Relaxed),0,"rebuilding also avoids serialized bank reads");
        events.lock().unwrap().extend([Begin(7),Value(7,0.4)]);a.params_tick();
        // Host/automation values must not replace the editor's in-flight gesture.
        assert_eq!(concrete.lock().unwrap().reads.load(std::sync::atomic::Ordering::Relaxed), 0,
            "an editor value event already contains the new value; the hint must not re-read it under the audio lock");
        {
            let _processing = concrete.lock().unwrap();
            a.tweak_hint(key, 0, 0.4);
            assert!(a.hint.ends_with("40%"), "audio may own the instance while the editor paints its value");
        }
        concrete.lock().unwrap().value=0.9;a.params_tick();
        assert_eq!(a.state.params.lists[&key].values.borrow()[&7],0.4);
        events.lock().unwrap().extend([Value(7,0.8),End(7)]);a.params_tick();
        assert_eq!(a.state.history.len(),1);
        crate::history::undo(&mut a.state);assert_eq!(param_value(&a.state,key,0),Some(0.2));
        crate::history::redo(&mut a.state);assert_eq!(param_value(&a.state,key,0),Some(0.8));
        // A host update establishes the next before-value without adding history.
        concrete.lock().unwrap().value=0.3;a.params_tick();
        assert_eq!(a.state.params.lists[&key].values.borrow()[&7],0.3);
        assert_eq!(a.state.history.len(),1);
        events.lock().unwrap().extend([Begin(7),Value(7,0.6),End(7)]);a.params_tick();
        assert_eq!(a.state.history.len(),2);
        crate::history::undo(&mut a.state);assert_eq!(param_value(&a.state,key,0),Some(0.3));
    }
    #[test]
    fn controller_snapshot_preserves_sampler_reverse_sync() {
        let (mut a,key)=eq_app();
        let mut desc=a.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        desc.name=crate::plugins::LEMON_SAMPLER.into();
        let concrete=Arc::new(Mutex::new(CapturePlugin{delay:std::time::Duration::ZERO,bank:1,desc,events:Default::default(),value:0.,snapshot:None,reads:Default::default()}));
        let shared:os_host::SharedPlugin=concrete.clone();
        concrete.lock().unwrap().snapshot=Some(Arc::downgrade(&shared));
        a.plugins.hosted.insert(0,crate::plugins::Hosted::new(shared));a.params_tick();
        let bit=os_model::SampleFx::REVERSE;
        concrete.lock().unwrap().value=1.;a.params_tick();
        assert_ne!(a.state.project.channels[0].sound.fx.flags&bit,0);
        concrete.lock().unwrap().value=0.;a.params_tick();
        assert_eq!(a.state.project.channels[0].sound.fx.flags&bit,0);
    }
    #[test]
    fn generic_editor_exposes_values_and_plugin_programs() {
        let (mut app,key)=eq_app();
        let mut desc=app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        desc.name = "Test plugin with native programs only".into();
        let plugin=CapturePlugin{delay:std::time::Duration::ZERO,bank:1,desc,events:Default::default(),value:0.2,snapshot:None,reads:Default::default()};
        app.plugins.hosted.insert(key,crate::plugins::Hosted::new(Arc::new(Mutex::new(plugin))));
        assert!(app.open_generic_editor(key));
        crate::playlist::run(&mut app, Cmd::PluginModulation(key, crate::plugin_modulation::Command::Show(true)));
        assert!(crate::plugin_modulation::view(&app.state,key).unwrap().data.shown);
        crate::playlist::run(&mut app,Cmd::PluginModulation(key,crate::plugin_modulation::Command::LinkNew(0)));
        assert_eq!(crate::plugin_modulation::view(&app.state,key).unwrap().data.routes[0].parameter,0);
        assert!(app.state.show_browser && app.state.params.has_params(key));
        assert_eq!(param_value(&app.state,key,0),Some(0.2));
        assert!(set_param_value(&app.state,key,0,0.4));
        assert_eq!(param_value(&app.state,key,0),Some(0.4));
        let items=crate::presets::items(&app,key,true);
        let program=crate::presets::PCmd::Native(key,0,1);
        assert!(items.iter().any(|row| row.cmd==crate::playlist::Cmd::Preset(program.clone()) && row.label=="Bright"));
        crate::presets::run(&mut app,program);
        app.params_tick();
        assert_eq!(param_value(&app.state,key,0),Some(0.8));
        assert_eq!(app.plugins.preset_name(key).as_deref(), Some("Bright"));
        crate::presets::run(&mut app, crate::presets::PCmd::Step(key, 1));
        app.params_tick();
        assert_eq!(param_value(&app.state, key, 0), Some(0.2));
        assert_eq!(app.plugins.preset_name(key).as_deref(), Some("Soft"));
        crate::presets::run(&mut app, crate::presets::PCmd::Step(key, -1));
        app.params_tick();
        assert_eq!(param_value(&app.state, key, 0), Some(0.8));
        assert_eq!(app.plugins.preset_name(key).as_deref(), Some("Bright"));
        let mut canvas = os_ui::Canvas::new(1500, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let hit = app.hits.iter().find(|h| h.action == Action::GenericValue(key, 0)).unwrap().rect;
        app.mouse_move(hit.cx(), hit.cy());
        app.mouse_down();
        app.mouse_move(hit.cx(), hit.cy() + 40.0);
        app.mouse_move(hit.cx(), hit.cy() + 64.0);
        app.mouse_up();
        let dragged = param_value(&app.state, key, 0).unwrap();
        assert!(dragged < 0.8);
        assert!(!crate::typein::is_open(&app.state));
        assert!(crate::history::undo(&mut app.state).is_some());
        assert_eq!(param_value(&app.state, key, 0), Some(0.8));
        assert!(crate::history::redo(&mut app.state).is_some());
        assert_eq!(param_value(&app.state, key, 0), Some(dragged));

        app.mouse_move(hit.cx(), hit.cy());
        app.mouse_down_right();
        app.mouse_up();
        assert!(app.state.playlist.popup.take().is_some());
        app.alt = true;
        app.mouse_down();
        app.mouse_up();
        app.alt = false;
        assert_eq!(param_value(&app.state, key, 0), Some(app.state.params.lists[&key].params[0].default));
        app.mouse_down();
        app.mouse_up();
        assert!(crate::typein::is_open(&app.state));
    }
    #[test]
    fn large_controller_refresh_is_incremental_and_events_stay_immediate() {
        use os_host::ParamEvent::{Begin, Value, End};
        use std::sync::atomic::Ordering;
        let (mut app,key)=eq_app();
        let desc=app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events=Arc::new(Mutex::new(Vec::new()));
        let concrete=Arc::new(Mutex::new(CapturePlugin{delay:std::time::Duration::ZERO,bank:873,desc,events:events.clone(),value:0.2,snapshot:None,reads:Default::default()}));
        let plugin: Arc<Mutex<dyn os_host::Plugin>>=concrete.clone();
        concrete.lock().unwrap().snapshot=Some(Arc::downgrade(&plugin));
        app.plugins.hosted.insert(key,crate::plugins::Hosted::new(plugin));
        app.params_tick();
        app.state.history.reset();
        let reads=concrete.lock().unwrap().reads.clone();
        reads.store(0,Ordering::Relaxed);
        concrete.lock().unwrap().value=0.3;
        app.params_tick();
        assert_eq!(reads.load(Ordering::Relaxed),POLL_BATCH);
        // A gesture near the end of the bank must bypass the passive refresh cursor.
        let id=7+872;
        events.lock().unwrap().extend([os_host::ParamEvent::Sync(id,0.3),Begin(id),Value(id,0.8),End(id)]);
        app.params_tick();
        assert_eq!(app.state.params.lists[&key].values.borrow()[&id],0.8);
        assert_eq!(app.state.history.len(),1);
        app.key(&winit::keyboard::Key::Character("z".into()),true,false);
        assert_eq!(concrete.lock().unwrap().value,0.3,"Undo uses the immediate playback baseline, not the older polled value");
        app.key(&winit::keyboard::Key::Character("y".into()),true,false);
        assert_eq!(concrete.lock().unwrap().value,0.8);
        let before = reads.load(Ordering::Relaxed);
        for _ in 0..30 { app.params_tick(); }
        assert!(app.state.params.lists[&key].values.borrow().values().all(|&v| v==0.8));
        assert_eq!(app.state.history.len(),1,"background refresh creates no undo action");
        assert!(reads.load(Ordering::Relaxed)-before<=30*POLL_BATCH);
        app.state.params.lists.remove(&key);
        app.params_tick();
        assert_eq!(app.state.params.lists[&key].params.len(),873);
        assert_eq!(app.state.params.lists[&key].values.borrow()[&id],0.8);
    }

    #[test]
    fn controller_poll_budget_is_fair_and_never_defers_edit_events() {
        use std::sync::atomic::Ordering;
        let (mut app,key)=eq_app();
        let desc=app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        app.plugins.hosted.clear();
        let mut probes=Vec::new();
        for n in 0..3 {
            let events=Arc::new(Mutex::new(Vec::new()));
            let concrete=Arc::new(Mutex::new(CapturePlugin{delay:std::time::Duration::from_millis(3),bank:873,desc:desc.clone(),events:events.clone(),value:0.2,snapshot:None,reads:Default::default()}));
            let plugin:Arc<Mutex<dyn os_host::Plugin>>=concrete.clone();
            concrete.lock().unwrap().snapshot=Some(Arc::downgrade(&plugin));
            let reads=concrete.lock().unwrap().reads.clone();
            app.plugins.hosted.insert(key+n,crate::plugins::Hosted::new(plugin));
            probes.push((events,reads));
        }
        app.params_tick();
        for (_,reads) in &probes { reads.store(0,Ordering::Relaxed); }
        for tick in 0..9 {
            for (events,_) in &probes { events.lock().unwrap().push(os_host::ParamEvent::Value(879,0.5+tick as f64/100.)); }
            let before:usize=probes.iter().map(|(_,r)|r.load(Ordering::Relaxed)).sum();
            app.params_tick();
            let after:usize=probes.iter().map(|(_,r)|r.load(Ordering::Relaxed)).sum();
            assert_eq!(after-before,POLL_BATCH,"one slow batch exhausts the shared budget");
            for n in 0..3 { assert_eq!(app.state.params.lists[&(key+n)].values.borrow()[&879],0.5+tick as f64/100.); }
        }
        for (_,reads) in &probes { assert_eq!(reads.load(Ordering::Relaxed),3*POLL_BATCH,"no plugin starved"); }
    }

    #[test]
    fn editor_input_defers_vst3_polling_but_keeps_live_edits_and_undo() {
        use os_host::ParamEvent::{Begin, End, Value};
        use std::sync::atomic::Ordering::Relaxed;

        let (mut app, key) = eq_app();
        let mut desc = app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        desc.format = os_host::Format::Vst3;
        let events = Arc::new(Mutex::new(Vec::new()));
        let reads = Arc::new(std::sync::atomic::AtomicUsize::default());
        let concrete = Arc::new(Mutex::new(CapturePlugin {
            delay: std::time::Duration::ZERO, bank: 873, desc,
            events: events.clone(), value: 0.2, snapshot: None, reads: reads.clone(),
        }));
        let plugin: Arc<Mutex<dyn os_host::Plugin>> = concrete.clone();
        concrete.lock().unwrap().snapshot = Some(Arc::downgrade(&plugin));
        app.plugins.hosted.insert(key, crate::plugins::Hosted::new(plugin));
        app.params_tick();
        app.state.history.reset();
        reads.store(0, Relaxed);

        let id = 879;
        events.lock().unwrap().extend([Begin(id), Value(id, 0.8), End(id)]);
        app.update_params(true, true);
        assert_eq!(reads.load(Relaxed), 0);
        assert_eq!(app.state.params.lists[&key].values.borrow()[&id], 0.8);
        assert_eq!(app.state.history.len(), 1);
        assert_eq!(app.state.params.last[0], Tweak::Plugin { key, index: 872 });

        app.update_params(true, false);
        assert_eq!(reads.load(Relaxed), POLL_BATCH);
        app.key(&winit::keyboard::Key::Character("z".into()), true, false);
        assert_eq!(concrete.lock().unwrap().value, 0.2);
    }

    #[test]
    fn frame_spreads_slow_vst3_parameter_discovery_across_instances() {
        let (mut app, first) = eq_app();
        let mut desc = app.plugins.hosted[&first].plugin.lock().unwrap().desc().clone();
        desc.format = os_host::Format::Vst3;
        app.plugins.hosted.clear();
        app.state.params = ParamUi::default();
        for key in first..first + 3 {
            let concrete = Arc::new(Mutex::new(CapturePlugin {
                delay: std::time::Duration::from_millis(3), bank: 873, desc: desc.clone(),
                events: Default::default(), value: 0.2, snapshot: None, reads: Default::default(),
            }));
            let plugin: Arc<Mutex<dyn os_host::Plugin>> = concrete.clone();
            concrete.lock().unwrap().snapshot = Some(Arc::downgrade(&plugin));
            app.plugins.hosted.insert(key, crate::plugins::Hosted::new(plugin));
        }
        for initialized in 1..=3 {
            app.update_params(true, false);
            assert_eq!(app.state.params.lists.len(), initialized);
            let list = &app.state.params.lists[&(first + initialized - 1)];
            assert_eq!(list.values.borrow().len(), 873, "Undo's full baseline is retained");
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn host_fader_drag_defers_strip_controller_reads_and_preserves_plugin_events() {
        use std::sync::atomic::Ordering::Relaxed;
        let (mut app, key) = eq_app();
        let desc = app.plugins.hosted[&key].plugin.lock().unwrap().desc().clone();
        let events = Arc::new(Mutex::new(Vec::new()));
        let reads = Arc::new(std::sync::atomic::AtomicUsize::default());
        let controller = Arc::new(Mutex::new(CapturePlugin {
            delay: std::time::Duration::ZERO, bank: 873, desc,
            events: events.clone(), value: 0.2, snapshot: None, reads: reads.clone(),
        }));
        let plugin: Arc<Mutex<dyn os_host::Plugin>> = controller.clone();
        controller.lock().unwrap().snapshot = Some(Arc::downgrade(&plugin));
        app.plugins.hosted.insert(key, crate::plugins::Hosted::new(plugin));
        crate::mixer::set_regular_layout(&mut app.state, crate::rack_mixer::VIEW);
        app.state.vintage_2005 = false;
        app.state.project.mixer[2].rack_strip = Some(os_model::RackStrip {
            mapping: None, slot: 1, native_bypassed: false, eq_on: true,
        });

        app.params_tick();
        let before = reads.load(Relaxed);
        assert!(before > 0);
        app.drag = Some(crate::app::Drag::Fader { track: 2, y0: 100., v0: 0.8, delta: 0.,
            group: vec![(2, 0.8)], per_px: 0.01 });
        events.lock().unwrap().push(os_host::ParamEvent::Value(879, 0.7));
        app.params_tick();
        assert_eq!(reads.load(Relaxed), before);
        assert_eq!(app.state.params.lists[&key].values.borrow()[&879], 0.7);

        app.drag = None;
        app.params_tick();
        assert!(reads.load(Relaxed) > before);
    }

    struct CapturePlugin { delay:std::time::Duration, bank:usize, desc: os_host::Descriptor, events: Arc<Mutex<Vec<os_host::ParamEvent>>>, value:f64, snapshot:Option<Weak<Mutex<dyn os_host::Plugin>>>, reads:Arc<std::sync::atomic::AtomicUsize> }

    /// Opaque state and parameter events deliberately use separate queues, as
    /// native editors do. The host cannot infer normalized bases from state keys.
    struct OpaqueCapturePlugin {inner:CapturePlugin,state:serde_json::Value,edits:Vec<String>,loads:usize}
    impl os_engine::Instrument for OpaqueCapturePlugin {
        fn note_on(&mut self,_:u32,_:u8,_:f32){} fn note_off(&mut self,_:u32,_:u8){}
        fn process(&mut self,_:u32,_:&mut[f32],_:&mut[f32]){}
    }
    impl os_engine::HostedEffect for OpaqueCapturePlugin {fn process_fx(&mut self,_:u32,_:&mut[f32],_:&mut[f32]){}}
    impl os_host::Plugin for OpaqueCapturePlugin {
        fn desc(&self)->&os_host::Descriptor{&self.inner.desc}
        fn param_count(&self)->usize{self.inner.bank}
        fn param_info(&self,index:usize)->Option<os_host::ParamInfo>{os_host::Plugin::param_info(&self.inner,index)}
        fn param_value(&self,id:u32)->Option<f64>{os_host::Plugin::param_value(&self.inner,id)}
        fn set_param(&mut self,id:u32,v:f64)->bool{os_host::Plugin::set_param(&mut self.inner,id,v)}
        fn take_param_events(&mut self)->Vec<os_host::ParamEvent>{os_host::Plugin::take_param_events(&mut self.inner)}
        fn state_undo_supported(&self)->bool{true}
        fn take_state_edits(&mut self)->Vec<String>{std::mem::take(&mut self.edits)}
        fn activate(&mut self,_:u32)->bool{true} fn idle(&mut self){}
        fn has_editor(&self)->bool{false} fn editor_open(&self)->bool{false}
        fn open_editor(&mut self,_:*mut std::ffi::c_void,_:f32)->Result<(u32,u32),String>{Err(String::new())}
        fn editor_size(&self)->Option<(u32,u32)>{None} fn close_editor(&mut self){}
        fn save_state(&self)->Option<Vec<u8>>{
            let mut state=self.state.clone();state["params"]["value"]=serde_json::json!(self.inner.value);
            serde_json::to_vec(&state).ok()
        }
        fn load_state(&mut self,bytes:&[u8])->bool{
            let bytes=if bytes.first()==Some(&b'{'){bytes}else{let Some(bytes)=bytes.get(8..)else{return false};bytes};
            let Ok(state)=serde_json::from_slice::<serde_json::Value>(bytes)else{return false};
            let Some(value)=state["params"]["value"].as_f64()else{return false};
            self.inner.value=value;self.state=state;self.loads+=1;true
        }
    }
>>>>>>> ml-new
    impl os_engine::Instrument for CapturePlugin {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    impl os_engine::HostedEffect for CapturePlugin {
        fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    impl os_host::Plugin for CapturePlugin {
<<<<<<< HEAD
||||||| 1e1823b5
        fn param_values_job(&self)->Option<os_host::ParamValuesJob> {
            self.param_values_job_range(0..self.bank)
        }
        fn param_values_job_range(&self, range: std::ops::Range<usize>)->Option<os_host::ParamValuesJob> {
            let weak=self.snapshot.clone()?;
            let value=self.value;
            let reads=self.reads.clone();
            let large=self.bank>64;
            let delay=self.delay;
            Some(Box::new(move || {
                let plugin=weak.upgrade().unwrap();
                assert!(plugin.try_lock().is_ok(),"controller snapshot must not own the audio lock");
                if large { reads.fetch_add(range.len(), std::sync::atomic::Ordering::Relaxed); }
                if range.len() <= POLL_BATCH && !delay.is_zero() { std::thread::sleep(delay); }
                range.map(|index| (7+index as u32,value)).collect()
            }))
        }
=======
        fn param_values_job(&self)->Option<os_host::ParamValuesJob> {
            self.param_values_job_range(0..self.bank)
        }
        fn param_values_job_range(&self, range: std::ops::Range<usize>)->Option<os_host::ParamValuesJob> {
            let weak=self.snapshot.clone()?;
            let value=self.value;
            let reads=self.reads.clone();
            let large=self.bank>64;
            let delay=self.delay;
            Some(Box::new(move || {
                let plugin=weak.upgrade().unwrap();
                assert!(plugin.try_lock().is_ok(),"controller snapshot must not own the audio lock");
                if large { reads.fetch_add(range.len(), std::sync::atomic::Ordering::Relaxed); }
                if !delay.is_zero() { std::thread::sleep(delay); }
                range.map(|index| (7+index as u32,value)).collect()
            }))
        }
>>>>>>> ml-new
        fn programs(&self) -> Vec<(u32, u32, String)> {
            vec![(0, 0, "Soft".into()), (0, 1, "Bright".into())]
        }
        fn select_program(&mut self,selector:u32,index:u32)->bool{
            self.value = match (selector, index) {
                (0, 0) => 0.2,
                (0, 1) => 0.8,
                _ => return false,
            };
            true
        }
        fn desc(&self) -> &os_host::Descriptor {
            &self.desc
        }
        fn param_count(&self)->usize {1}
        fn param_info(&self,_:usize)->Option<os_host::ParamInfo> {
            Some(os_host::ParamInfo {id:7,name:"Peak Reduction".into(),unit:String::new(),group:String::new(),min:0.,max:1.,default:0.5,steps:0,automatable:true,read_only:false,hidden:false,bypass:false,enumerated:false})
        }
        fn param_value(&self,_:u32)->Option<f64> {Some(self.value)}
        fn set_param(&mut self,_:u32,v:f64)->bool {self.value=v;true}
        fn take_param_events(&mut self)->Vec<os_host::ParamEvent> {let events=std::mem::take(&mut *self.events.lock().unwrap());for e in &events{if let os_host::ParamEvent::Value(_,v)=e{self.value=*v;}}events}
        fn activate(&mut self, _: u32) -> bool {
            true
        }
        fn idle(&mut self) {}
        fn has_editor(&self) -> bool {
            false
        }
        fn editor_open(&self) -> bool {
            false
        }
        fn open_editor(&mut self, _: *mut std::ffi::c_void, _: f32) -> Result<(u32, u32), String> {
            Err(String::new())
        }
        fn editor_size(&self) -> Option<(u32, u32)> {
            None
        }
        fn close_editor(&mut self) {}
        fn save_state(&self) -> Option<Vec<u8>> {
            None
        }
        fn load_state(&mut self, _: &[u8]) -> bool {
            false
        }
    }
    /// A stand-in instance for typing `Weak` (never upgraded).
    struct Dummy;
    impl os_engine::Instrument for Dummy {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    impl os_engine::HostedEffect for Dummy {
        fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    impl os_host::Plugin for Dummy {
        fn desc(&self) -> &os_host::Descriptor {
            unimplemented!()
        }
        fn activate(&mut self, _: u32) -> bool {
            true
        }
        fn idle(&mut self) {}
        fn has_editor(&self) -> bool {
            false
        }
        fn editor_open(&self) -> bool {
            false
        }
        fn open_editor(&mut self, _: *mut std::ffi::c_void, _: f32) -> Result<(u32, u32), String> {
            Err(String::new())
        }
        fn editor_size(&self) -> Option<(u32, u32)> {
            None
        }
        fn close_editor(&mut self) {}
        fn save_state(&self) -> Option<Vec<u8>> {
            None
        }
        fn load_state(&mut self, _: &[u8]) -> bool {
            false
        }
    }
}
