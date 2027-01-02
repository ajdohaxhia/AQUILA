// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Reusable, ordered mixer effect recipes for the visual plugin picker.
use super::{Hit, fallback};
use crate::{app::{Action, App, State, Ui}, mixer, plugin_menu::Target, plugins::{self, Plugins}};
use os_ui::{Color, Font, Rect};
use serde::{Deserialize, Serialize};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::path::Path;
#[path = "plugin_picker_vocals.rs"]
pub(crate) mod vocals;
#[cfg(test)]
#[path = "plugin_picker_chain_bench.rs"]
mod bench;

pub const FILTER: u8 = 6;
pub const BATCH_VISIBILITY: &str = "visible_effect-chain-batch";
/// Saved chains hold their group's place here: a new group goes to the end, and `ORDER` says where it is shown.
const GROUPS: [&str; 10] = ["All Chains", "Vocals", "Drums", "Bass", "Guitar", "Mix Bus", "Mastering", "My Chains", "Instruments", "Creative"];
const ORDER: [usize; GROUPS.len()] = [0, 1, 2, 3, 4, 8, 9, 5, 6, 7];
const MINE: usize = 7;
const MAX_CHAIN_BYTES: usize = 32 * 1024 * 1024;

fn wet() -> f64 { 1. }
fn enabled() -> bool { true }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    #[serde(default,skip_serializing_if="Option::is_none")]
    modulation: Option<os_model::modulation::Plugin>,
    name: String,
    uid: Option<String>,
    preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state: Option<String>,
    /// Knobs by name, in the plugin's own values, as a parameter-list preset holds them; the others keep their defaults.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    knobs: Vec<(String, f64)>,
    /// Knobs by name, set to what the effect writes beside them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    texts: Vec<(String, String)>,
    #[serde(flatten)]
    appearance: mixer::SlotAppearance,
    #[serde(default = "enabled")]
    on: bool,
    #[serde(default = "wet")]
    mix: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chain {
    name: String,
    group: usize,
    stages: Vec<Stage>,
    #[serde(default)]
    favorite: bool,
    /// More words the search finds it by.
    #[serde(skip)]
    words: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    chains: Vec<Chain>,
    factory_count: usize,
    pub group: usize,
    pub selected: usize,
    selection: Option<Vec<usize>>,
    anchor: Option<usize>,
    pub first: usize,
    draft: Option<(Option<usize>, Chain)>,
    pub(super) draft_name: crate::dialog::Field,
    pub rect: Option<Rect>,
    pub focused: bool,
    pub drag_start: Option<Rect>,
}

impl View {
    pub fn load() -> Self {
        use plugins::{LEMON_EQ as EQ, PRESS};
        let factory = [
            ("Drum Bus – Punchy", 2, &[(EQ, "Instruments/Tight drum sizzle"), ("ML Transient Processor", "Subtle attack"), ("ML Limiter", "Drums/Drum compression")][..]),
            ("Bass Chain – Warm", 3, &[(EQ, "Clean-up/Cut below 20 Hz and above 18 kHz"), ("ML Fast Distortion", "Warmth")]),
            ("Guitar Chain – Clean", 4, &[("ML Chorus", "Fat clean"), ("ML Reverb", "Small studio")]),
            ("Mix Bus – Glue", 5, &[(PRESS, "Mastering/Slight warmness"), ("ML Soft Clipper", "Default")]),
            ("Mastering Chain – Balanced", 6, &[(EQ, "Clean-up/Cut below 20 Hz and above 18 kHz"), (PRESS, "Mastering/Clear master")]),
        ];
        let favorites: Vec<usize> = crate::prefs::text("effect_chain_favorites")
            .and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        // Keep starter vocal chains at indices 0 and 1 so saved favorites never shift.
        let mut chains: Vec<_> = [
            ("Vocal Chain – Modern", vocals::STARTER_MODERN.as_slice()),
            ("Vocal Chain – Clean", vocals::STARTER_CLEAN.as_slice()),
        ].into_iter().enumerate().map(|(i, (name, steps))| Chain {
            name: name.into(), group: 1, favorite: favorites.contains(&i), words: "",
            stages: steps.iter().map(vocals::set).map(Stage::from).collect(),
        }).collect();
        chains.extend(factory.iter().enumerate().map(|(i, (name, group, stages))| Chain {
            name: (*name).into(),
            group: *group,
            stages: stages.iter().map(|&(name, preset)| Stage {
                name: name.into(), uid: None, preset: (!preset.is_empty()).then(|| preset.into()),
                state: None, knobs: Vec::new(), texts: Vec::new(), modulation:None, appearance: Default::default(), on: true, mix: 1.,
            }).collect(),
            favorite: favorites.contains(&(i + 2)),
            words: "",
        }));
        // After the others: a favorite is remembered by its place in the list.
        for (group, recipes) in vocals::BOOKS {
            for recipe in recipes {
                chains.push(Chain {
                    name: recipe.name.into(), group, favorite: favorites.contains(&chains.len()), words: recipe.words,
                    stages: recipe.sets().into_iter().map(Stage::from).collect(),
                });
            }
        }
        let factory_count = chains.len();
        let personal: Vec<Chain> = crate::plugin_db::read_json("effect_chains.json").unwrap_or_default();
        chains.extend(personal.into_iter().filter(valid));
        let rect = crate::prefs::text("effect_chain_panel")
            .and_then(|text| serde_json::from_str::<[f32; 4]>(&text).ok())
            .map(|[x, y, w, h]| Rect::new(x, y, w, h));
        Self { chains, factory_count, rect, ..Self::default() }
    }

    fn save(&self) {
        let favorites: Vec<_> = self.chains[..self.factory_count].iter().enumerate()
            .filter_map(|(i, c)| c.favorite.then_some(i)).collect();
        crate::prefs::set_text("effect_chain_favorites", &serde_json::to_string(&favorites).unwrap());
        crate::plugin_db::write_json("effect_chains.json", &self.chains[self.factory_count..]);
    }

    pub fn matches(&self, query: &str, sort: u8) -> Vec<usize> {
        let query = query.to_lowercase();
        let language = crate::prefs::language::Language::current();
        let shown = |c: &Chain| format!("{} {} {} {}", c.name, GROUPS[c.group], language.text(GROUPS[c.group]),
            c.stages.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(" ")).to_lowercase();
        let has = |text: &str| query.split_whitespace().all(|q| text.contains(q));
        let mut rows: Vec<_> = self.chains.iter().enumerate()
            .filter(|&(i, c)| self.in_group(i, self.group) && has(&format!("{} {}", shown(c), c.words))).map(|(i, _)| i).collect();
        rows.sort_by_cached_key(|&i| {
            let c = &self.chains[i];
            // Exact name match first, then visible matches ahead of hidden-word matches: "pop" is a style before it is part of a name.
            (c.name.to_lowercase() != query, !has(&shown(c)), match sort { 1 => usize::from(!c.favorite), 2 => c.group, _ => 0 }, c.name.to_lowercase())
        });
        rows
    }

    pub fn reset_selection(&mut self) {
        self.selected = 0;
        self.selection = None;
        self.anchor = None;
    }

    fn picked(&self, matches: &[usize]) -> Vec<usize> {
        match &self.selection {
            Some(selection) if crate::workspace_visibility::shown(BATCH_VISIBILITY) =>
                matches.iter().copied().filter(|id| selection.contains(id)).collect(),
            _ => matches.get(self.selected).copied().into_iter().collect(),
        }
    }

    fn select(&mut self, matches: &[usize], row: usize, ctrl: bool, shift: bool) {
        let Some(&id) = matches.get(row) else { return };
        let enabled = crate::workspace_visibility::shown(BATCH_VISIBILITY);
        if shift && enabled {
            let anchor = self.anchor.unwrap_or(self.selected).min(matches.len() - 1);
            self.anchor = Some(anchor);
            let range = &matches[anchor.min(row)..=anchor.max(row)];
            let mut selected = if ctrl { self.picked(matches) } else { Vec::new() };
            for &id in range { if !selected.contains(&id) { selected.push(id); } }
            self.selection = Some(selected);
        } else if ctrl && enabled {
            let mut selected = self.picked(matches);
            if let Some(i) = selected.iter().position(|&i| i == id) { selected.remove(i); }
            else { selected.push(id); }
            self.selection = Some(selected);
            self.anchor = Some(row);
        } else {
            self.selection = None;
            self.anchor = Some(row);
        }
        self.selected = row;
    }

    fn in_group(&self, i: usize, group: usize) -> bool {
        match group {
            0 => true,
            MINE => i >= self.factory_count,
            _ => self.chains[i].group == group,
        }
    }
}

impl From<vocals::Set> for Stage {
    fn from(set: vocals::Set) -> Self {
        Self {
            name: set.effect.into(), uid: None, preset: set.preset.map(str::to_owned), state: None,
            knobs: set.knobs.into_iter().map(|(name, value)| (name.into(), value)).collect(),
            texts: set.texts.iter().map(|&(name, text)| (name.into(), text.into())).collect(),
            modulation: None, appearance: Default::default(), on: true, mix: set.mix,
        }
    }
}

fn valid(chain: &Chain) -> bool {
    (1..GROUPS.len()).contains(&chain.group) && !chain.name.trim().is_empty() && chain.name.chars().count() <= 80
        && (1..=63).contains(&chain.stages.len())
        && chain.stages.iter().all(|s| !s.name.trim().is_empty() && s.name.len() <= 512
            && s.uid.as_ref().is_none_or(|id| !id.is_empty() && id.len() <= 1024)
            && s.preset.as_ref().is_none_or(|name| name.len() <= 256)
            && s.knobs.len() <= 4096 && s.knobs.iter().all(|(name, value)| name.len() <= 256 && value.is_finite())
            && s.texts.len() <= 4096 && s.texts.iter().all(|(name, text)| name.len() <= 256 && text.len() <= 256)
            && s.mix.is_finite() && (0. ..=1.).contains(&s.mix)
            && s.appearance.label.as_ref().is_none_or(|name| name.len() <= 512))
        && chain.stages.iter().filter_map(|s| s.state.as_ref()).map(String::len).sum::<usize>() <= MAX_CHAIN_BYTES - 128 * 1024
}

pub fn import(app: &mut App, path: &Path) -> String {
    let load = || -> Result<Chain, String> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path).map_err(|e| e.to_string())?.take(MAX_CHAIN_BYTES as u64 + 1)
            .read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_CHAIN_BYTES { return Err("The chain file is too large".into()); }
        let mut chain: Chain = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        chain.favorite = false;
        if !valid(&chain) || chain.stages.iter().filter_map(|s| s.state.as_ref()).any(|s| STANDARD.decode(s).is_err()) {
            return Err("The chain has an invalid name, effect list, or plugin state".into());
        }
        Ok(chain)
    };
    match load() {
        Ok(chain) => {
            let name = chain.name.clone();
            let v = &mut app.state.plugin_picker;
            let index = v.chains.chains.len();
            v.chains.chains.push(chain);
            v.chains.save();
            v.chains.group = MINE;
            v.query.clear();
            v.chains.reset_selection();
            v.chains.selected = v.chains.matches("", v.sort).iter().position(|&i| i == index).unwrap_or(0);
            v.chains.first = 0;
            format!("Imported {name}")
        }
        Err(e) => format!("Could not import effect chain: {e}"),
    }
}

pub fn export(app: &App, index: usize, path: &Path) -> String {
    let Some(chain) = app.state.plugin_picker.chains.chains.get(index) else { return "Select an effect chain".into() };
    let bytes = serde_json::to_vec_pretty(chain).unwrap();
    match std::fs::write(path, bytes) {
        Ok(()) => format!("Exported {}", chain.name),
        Err(e) => format!("Could not export effect chain: {e}"),
    }
}

pub fn delete(app: &mut App, index: usize) {
    let chains = &mut app.state.plugin_picker.chains;
    if (chains.factory_count..chains.chains.len()).contains(&index) {
        chains.chains.remove(index);
        chains.save();
        chains.reset_selection();
        chains.first = 0;
    }
}

pub fn allowed(target: Target) -> bool {
    matches!(target, Target::All | Target::Fx(_))
}

fn resolve(app: &App, stage: &Stage) -> Option<usize> {
    let index = match &stage.uid {
        Some(uid) => app.plugins.effect_index_of_uid(uid),
        None => app.plugins.effect_index(&stage.name),
    }?;
    (!app.state.plugdb.prefs.is_hidden(&app.plugins.effects[index].desc.uid())).then_some(index)
}

fn slot_identity(effect: &os_model::SlotPlugin) -> String {
    crate::project_plugins::wrapped_slot(effect)
        .map(|w| format!("w:{}:{}", w.name, w.id))
        .unwrap_or_else(|| format!("n:{}", effect.name))
}

fn previous_chain_slots(state: &State, track: u16) -> Vec<u8> {
    let Some(mixer_track) = mixer::track(state, track) else { return Vec::new() };
    let Some(prev) = state.loaded_chains.get(&track) else { return Vec::new() };
    prev.iter().filter_map(|(slot, id)| {
        mixer_track.slots.get(usize::from(*slot)).and_then(Option::as_ref)
            .filter(|effect| slot_identity(effect) == *id)
            .map(|_| *slot)
    }).collect()
}

fn insert(app: &mut App, chains: &[Chain], track: u16, requested: Option<u8>) -> Result<(), String> {
    insert_many(app, chains, &[(track, requested)], false, &[]).map(|_| ())
}

pub(crate) fn copy_slot_to(app: &mut App, from: u16, slot: u8, destinations: &[(u16, Option<u8>)]) -> Result<(), String> {
    if destinations.is_empty() { return Ok(()); }
    let chain = capture_slot(app, from, slot)?;
    insert_many(app, &[chain], destinations, true, &[]).map(|_| ())
}

fn insert_many(app: &mut App, chains: &[Chain], destinations: &[(u16, Option<u8>)], replace: bool, clear_chain: &[u8]) -> Result<Vec<(u8, String)>, String> {
    let stages: Vec<_> = chains.iter().flat_map(|chain| &chain.stages).collect();
    if stages.is_empty() { return Err("The chain is empty".into()); }
    app.mixer_tick();
    let mut prepared = Vec::new();
    let mut replacing = Vec::new();
    for &(track, requested) in destinations {
    if mixer::locked(&app.state, track) { return Err(mixer::LOCK_MESSAGE.into()); }
    let mixer_track = mixer::track(&app.state, track).ok_or("Select a mixer insert")?;
    // When replacing a previously loaded preset chain, clicking any slot inside it restarts at the chain's first slot.
    let start_slot = match (requested, clear_chain.iter().copied().min()) {
        (Some(req), Some(first)) if clear_chain.contains(&req) => first,
        (Some(req), _) => req,
        (None, _) => 0,
    };
    let order: Vec<_> = (0..mixer::user_slot_capacity(&app.state, track))
        .map(|i| mixer::visible_user_slot(&app.state, track, i))
        .filter(|&slot| slot >= start_slot)
        .collect();
    let slots = if replace && stages.len() == 1 && requested.is_some() {
        let slot = requested.unwrap();
        if !order.contains(&slot) { return Err("Choose an available user effect slot".into()); }
        if mixer_track.slots[usize::from(slot)].is_some() { replacing.push((track, slot)); }
        vec![slot]
    } else {
        let chosen = order.windows(stages.len())
            .find(|slots| slots.iter().all(|&slot| mixer_track.slots[usize::from(slot)].is_none() || clear_chain.contains(&slot)))
            .ok_or_else(|| format!("Need {} consecutive free effect slots at or after the selected slot", stages.len()))?.to_vec();
        for &slot in clear_chain {
            if !replacing.contains(&(track, slot)) { replacing.push((track, slot)); }
        }
        chosen
    };
    for (&slot, &stage) in slots.iter().zip(&stages) {
        let index = resolve(app, stage).ok_or_else(|| format!("{} is unavailable", stage.name))?;
        let desc = app.plugins.effects[index].desc.clone();
        let preset = stage.preset.as_ref().map(|name| {
            let file = crate::presets::factory(&stage.name).into_iter().find(|p| &p.name == name)
                .ok_or_else(|| format!("Preset {name} is unavailable for {}", stage.name))?;
            crate::presets::load(&file.path, &desc.uid()).map(|(_, body)| body)
        }).transpose()?;
        let saved = stage.state.as_ref().map(|state| STANDARD.decode(state)).transpose()
            .map_err(|_| format!("{} has invalid saved settings", stage.name))?;
        let state = saved.as_deref().or(match &preset {
            Some(crate::presets::Body::State(bytes)) => Some(bytes.as_slice()), _ => None,
        });
        let hosted = app.plugins.prepare_effect(index, state, true)?;
        let mut plugin = hosted.plugin.lock().map_err(|_| "Plugin busy")?;
        if let Some(crate::presets::Body::Params(params)) = preset {
            let missing = Plugins::apply_plugin_params(&mut *plugin, &params);
            if !missing.is_empty() {
                return Err(format!("{} is missing preset parameters: {}", stage.name, missing.join(", ")));
            }
        }
        if !stage.knobs.is_empty() {
            let mut knobs = stage.knobs.clone();
            if desc.id == TUNER && !knobs.iter().any(|(name, _)| name == "Key" || name == "Scale") {
                let (key, scale) = song_key(&app.state);
                knobs.extend([("Key".to_owned(), f64::from(key)), ("Scale".to_owned(), scale as f64)]);
            }
            let missing = Plugins::apply_plugin_params(&mut *plugin, &knobs);
            if !missing.is_empty() { return Err(format!("{} is missing these knobs: {}", stage.name, missing.join(", "))); }
        }
        if !stage.texts.is_empty() {
            let missing = Plugins::apply_plugin_texts(&mut *plugin, &stage.texts);
            if !missing.is_empty() { return Err(format!("{} is missing these knobs: {}", stage.name, missing.join(", "))); }
        }
        // Knob changes wait in a queue until the next block or tick: the project must not store the plugin without them.
        plugin.idle();
        let state = plugin.save_state().ok_or_else(|| format!("{} could not save its state", stage.name))?;
        drop(plugin);
        let effect = if desc.format == os_host::Format::Native {
            os_model::SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: desc.id, state }
        } else {
            let reference = crate::project_plugins::plugin_ref(&desc, state);
            os_model::SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: os_flp::wrapper::WRAPPER.into(), state: os_flp::wrapper::encode(None, &reference) }
        };
        prepared.push((track, slot, stage, hosted, effect));
    }
    }

    if !crate::plugin_modulation::replacements_fit(&app.state.project,prepared.iter().map(|(track,slot,stage,_,_)|(os_model::modulation::Owner::Effect(*track,*slot),stage.modulation.clone()))){return Err(crate::plugin_modulation::CAPACITY_MESSAGE.into());}
    app.store_builtin_states();
    crate::project_plugins::store_hosted(&mut app.state.session.project, &app.state.session.plugins)?;
    let tracks: std::collections::BTreeSet<_> = destinations.iter().map(|d| d.0).collect();
    let mut before = tracks.into_iter().map(|track| mixer::channel_copy(&app.state, track)
        .map(|c| crate::history::Snap::MixerChannel(Box::new(c))).ok_or("Mixer insert is unavailable"))
        .collect::<Result<Vec<_>, _>>()?;
    if !replacing.is_empty() {
        before.push(crate::history::Snap::ClipFxTargets(app.state.project.automations.clone(),
            app.state.project.init_controls.clone(), app.state.project.peak_links.clone()));
    }
    let action = if chains.len() == 1 { "Insert effect chain" } else { "Insert effect chains" };
    crate::history::record(&mut app.state, action, crate::history::Snap::Several(before));
    for (track, slot) in replacing { mixer::clear_slot(&mut app.state, track, slot); }
    // Retire replaced instances before installing the fully prepared copies.
    app.mixer_tick();
    let mut installed = Vec::with_capacity(prepared.len());
    for (track, slot, stage, hosted, effect) in prepared {
        let key = plugins::fx_key(track, slot);
        installed.push((slot, slot_identity(&effect)));
        app.plugins.hosted.insert(key, hosted);
        app.state.session.plugins.added(&app.state.session.settings, key);
        let target = mixer::track_mut(&mut app.state, track).unwrap();
        target.slots[usize::from(slot)] = Some(effect);
        target.slot_on[usize::from(slot)] = stage.on;
        target.slot_mix[usize::from(slot)] = stage.mix;
        target.slots_enabled = true;
        app.state.project.plugin_modulation.retain(|p|p.owner!=os_model::modulation::Owner::Effect(track,slot));
        if let Some(mut p)=stage.modulation.clone(){p.owner=os_model::modulation::Owner::Effect(track,slot);p.sanitize();app.state.project.plugin_modulation.push(p);}
        mixer::set_slot_appearance(&mut app.state, track, slot, stage.appearance.clone());
    }
    app.transport.set_effects(app.plugins.effects());
    app.sync_live();
    app.state.piano.dirty = true;
    Ok(installed)
}

/// Puts one built-in effect with these knobs in the next free slot of an insert, named `label`.
pub(crate) fn place_effect(app: &mut App, track: u16, effect: &str, label: &str, knobs: &[(&'static str, f64)]) -> Result<(), String> {
    let stage = Stage {
        modulation: None, name: effect.into(), uid: None, preset: None, state: None,
        knobs: knobs.iter().map(|&(name, value)| (name.to_owned(), value)).collect(), texts: Vec::new(),
        appearance: mixer::SlotAppearance { label: Some(label.to_owned()), ..Default::default() }, on: true, mix: 1.,
    };
    insert_many(app, &[Chain { name: label.into(), group: 0, stages: vec![stage], favorite: false, words: "" }], &[(track, None)], false, &[]).map(|_| ())
}

/// Use the same slot checks and single undo step as choosing a factory chain.
pub(crate) fn append_sets(app: &mut App, track: u16, name: &str, sets: Vec<vocals::Set>) -> Result<(), String> {
    let stages = sets.into_iter().map(Stage::from).collect();
    let chain = Chain { name: name.into(), group: 1, stages, favorite: false, words: "" };
    insert(app, &[chain], track, None)
}

/// Dresses an insert anew: what it has goes, and these steps come in its place, the tuner with `key` for its knobs.
pub(crate) fn wear(app: &mut App, insert: u16, name: &str, steps: &[vocals::Step], key: &[(&str, f64)]) -> Result<(), String> {
    let stages = steps.iter().map(|step| {
        let set = vocals::set(step);
        let own = if matches!(step, vocals::Step::Tune(_)) { key } else { &[] };
        Stage {
            modulation: None, name: set.effect.into(), uid: None, preset: None, state: None,
            knobs: set.knobs.iter().chain(own).map(|&(name, value)| (name.to_owned(), value)).collect(), texts: Vec::new(),
            appearance: Default::default(), on: true, mix: set.mix,
        }
    }).collect();
    let before = app.state.history.begin_sequence();
    if let Some(copy) = mixer::channel_copy(&app.state, insert) {
        crate::history::record(&mut app.state, "Insert effect chain", crate::history::Snap::MixerChannel(Box::new(copy)));
    }
    let full: Vec<u8> = mixer::track(&app.state, insert).map_or(Vec::new(), |track| (0u8..).zip(&track.slots).filter(|(_, slot)| slot.is_some()).map(|(k, _)| k).collect());
    for slot in full { mixer::clear_slot(&mut app.state, insert, slot); }
    app.mixer_tick();
    let done = insert_many(app, &[Chain { name: name.into(), group: 0, stages, favorite: false, words: "" }], &[(insert, None)], false, &[]).map(|_| ());
    crate::history::end_sequence(&mut app.state, before, "Insert effect chain");
    done
}

/// Puts a hall in the next free slot of an insert, its level in percent of the sound's own.
pub(crate) fn place_hall(app: &mut App, track: u16, label: &str, seconds: f64, gap: f64, level: f64) -> Result<(), String> {
    let hall = vocals::set(&vocals::Step::Space { kind: vocals::Room::Hall, seconds, gap, mix: level });
    place_effect(app, track, hall.effect, label, &hall.knobs)
}

/// ML Vocal Tune.
const TUNER: &str = "com.aquila.studio.vocaltune";
/// The steps of its scales, in the order it lists them (`os_dsp::snaptune::SCALES`), as bits over the key.
const TUNER_SCALES: [u16; 13] = [
    0b1111_1111_1111, 0b1010_1011_0101, 0b0101_1010_1101, 0b1001_1010_1101, 0b1010_1010_1101, 0b0010_1001_0101, 0b0100_1010_1001,
    0b0100_1110_1001, 0b0110_1010_1101, 0b0101_1010_1011, 0b1010_1101_0101, 0b0110_1011_0101, 0b0101_0110_1011,
];

/// The song's key and scale as the tuner numbers them: every note when the song has none, or a scale the tuner lacks.
/// A project also stores the untouched C major once a scale option of the piano roll is used, so C major reads as none.
pub(crate) fn song_key(s: &State) -> (u8, usize) {
    let Some((root, scale, _)) = s.project.harmony else { return (0, 0) };
    if (root, usize::from(scale)) == (0, os_model::chords::FIRST_SCALE) { return (0, 0); }
    let notes = os_model::chords::classes(scale.into(), root);
    let steps = (0..12).fold(0, |steps, step| steps | u16::from(notes[(usize::from(root) + step) % 12]) << step);
    TUNER_SCALES.iter().position(|&known| known == steps).map_or((0, 0), |scale| (root, scale))
}

pub fn load_into(app: &mut App, chains: &[Chain], track: u16, slot: Option<u8>) {
    app.state.message = Some(match insert(app, chains, track, slot) {
        Ok(()) if chains.len() == 1 => format!("Added {}", chains[0].name),
        Ok(()) => format!("Added {} effect chains", chains.len()),
        Err(error) => error,
    });
}

/// Loads a preset chain from the picker or browser; when a single preset chain is picked again on the same insert,
/// it replaces the previously loaded preset chain while leaving manual plugins and other inserts untouched.
pub fn load_preset_chain(app: &mut App, chains: &[Chain], track: u16, slot: Option<u8>) {
    if let [chain] = chains {
        let prev = previous_chain_slots(&app.state, track);
        let replaced = !prev.is_empty();
        app.state.message = Some(match insert_many(app, chains, &[(track, slot)], false, &prev) {
            Ok(installed) => {
                app.state.loaded_chains.insert(track, installed);
                if replaced { format!("Replaced chain with {}", chain.name) } else { format!("Added {}", chain.name) }
            }
            Err(error) => error,
        });
        return;
    }
    load_into(app, chains, track, slot);
}

pub(crate) fn insert_effect(app: &mut App, uid: &str, track: u16) -> Result<u8, String> {
    let index = app.plugins.effect_index_of_uid(uid).ok_or("The effect is unavailable")?;
    let desc = &app.plugins.effects[index].desc;
    if crate::plugins::legacy_only_effect(desc) {
        return Err("This effect is available only in saved projects.".into());
    }
    let name = desc.name.clone();
    let slots = &mixer::track(&app.state, track).ok_or("Select a Mixer insert")?.slots;
    let slot = (0..mixer::user_slot_capacity(&app.state, track))
        .map(|i| mixer::visible_user_slot(&app.state, track, i))
        .find(|&slot| slots[usize::from(slot)].is_none())
        .ok_or("Free a Mixer effect slot")?;
    let recipe = Chain {
        name: name.clone(),
        group: MINE,
        favorite: false,
        words: "",
        stages: vec![Stage { name, uid: Some(uid.into()), preset: None, state: None, knobs: Vec::new(), texts: Vec::new(), modulation:None, appearance: Default::default(), on: true, mix: 1. }],
    };
    insert(app, &[recipe], track, Some(slot))?;
    Ok(slot)
}

pub fn choose(app: &mut App) {
    let v = &app.state.plugin_picker;
    let matches = v.chains.matches(v.query.as_str(), v.sort);
    let chains: Vec<_> = v.chains.picked(&matches).into_iter().map(|i| v.chains.chains[i].clone()).collect();
    if chains.is_empty() { return; }
    let track = app.state.selected_mixer;
    let target = match v.target { Target::Fx(slot) => slot, Target::All => None, _ => return };
    load_preset_chain(app, &chains, track, target);
}

pub fn dragged(v: &super::View, row: usize) -> Vec<Chain> {
    let matches = v.chains.matches(v.query.as_str(), v.sort);
    let Some(&id) = matches.get(row) else { return Vec::new() };
    let picked = v.chains.picked(&matches);
    let ids = if picked.contains(&id) { picked } else { vec![id] };
    ids.into_iter().map(|i| v.chains.chains[i].clone()).collect()
}

pub fn drag_label(chains: &[Chain]) -> String {
    if let [chain] = chains { chain.name.clone() } else { format!("{} effect chains", chains.len()) }
}

pub fn select_all(v: &mut super::View) {
    if crate::workspace_visibility::shown(BATCH_VISIBILITY) {
        v.chains.selection = Some(v.chains.matches(v.query.as_str(), v.sort));
    }
}

pub fn create(app: &mut App, indices: Vec<usize>) {
    let stages: Vec<_> = indices.into_iter().filter_map(|i| app.plugins.effects.get(i)).map(|a| Stage {
        name: a.desc.name.clone(), uid: Some(a.desc.uid()), preset: None,
        state: None, knobs: Vec::new(), texts: Vec::new(), modulation:None, appearance: Default::default(), on: true, mix: 1.,
    }).collect();
    if stages.is_empty() {
        app.state.message = Some("Select one or more effects in the plugin list, then choose Save as chain".into());
        return;
    }
    let v = &mut app.state.plugin_picker;
    v.filter = FILTER;
    v.query.clear();
    v.chains.first = 0;
    v.chains.focused = true;
    v.chains.begin_edit(None, Chain { name: "New Chain".into(), group: MINE, stages, favorite: false, words: "" });
}

impl View {
    fn begin_edit(&mut self, index: Option<usize>, draft: Chain) {
        self.draft_name = crate::dialog::Field::selected(&draft.name);
        self.draft = Some((index, draft));
    }
}

pub fn capture(app: &mut App, track: u16) -> Option<String> {
    app.mixer_tick();
    app.sync_effects();
    let result = (|| -> Result<Chain, String> {
        let channel = mixer::track(&app.state, track).ok_or("Mixer channel is unavailable")?;
        let mut stages = Vec::new();
        for i in 0..mixer::user_slot_capacity(&app.state, track) {
            let slot = mixer::visible_user_slot(&app.state, track, i);
            let k = usize::from(slot);
            if channel.slots[k].is_some() { stages.push(capture_stage(app, track, slot)?); }
        }
        if stages.is_empty() { return Err("This channel has no effects in its plugin slots".into()); }
        let name = mixer::name(&app.state, track).chars().take(80).collect();
        let chain = Chain { name, group: MINE, stages, favorite: false, words: "" };
        if !valid(&chain) { return Err("The effect chain is too large or contains invalid settings".into()); }
        Ok(chain)
    })();
    match result {
        Ok(chain) => {
            if !app.state.plugin_picker.open || !allowed(app.state.plugin_picker.target) {
                super::open(app, Target::Fx(None));
            }
            let v = &mut app.state.plugin_picker;
            v.open = true;
            v.minimized = false;
            v.filter = FILTER;
            v.query.clear();
            v.chains.first = 0;
            v.chains.focused = true;
            v.chains.begin_edit(None, chain);
            app.invalidate();
            None
        }
        Err(e) => Some(e),
    }
}

fn capture_stage(app: &App, track: u16, slot: u8) -> Result<Stage, String> {
    let k = usize::from(slot);
    let channel = mixer::track(&app.state, track).ok_or("Mixer channel is unavailable")?;
    let effect = channel.slots.get(k).and_then(Option::as_ref).ok_or("No effect in this slot")?;
    let key = plugins::fx_key(track, slot);
    let (desc, bytes) = if let Some(desc) = app.plugins.descriptor(key) {
        let bytes = app.plugins.state(key).ok_or_else(|| format!("{} could not save its settings", desc.name))?;
        (desc, bytes)
    } else if let Some(saved) = crate::project_plugins::wrapped_slot(effect) {
        let plugin = app.plugins.effects.iter().find(|p| {
            p.desc.name == saved.name && p.desc.format.as_str() == saved.format
                && (saved.id.is_empty() || p.desc.id.eq_ignore_ascii_case(&saved.id))
        }).ok_or_else(|| format!("{} is unavailable", saved.name))?;
        (plugin.desc.clone(), saved.state)
    } else if let Some(index) = crate::project_plugins::find_native(&app.plugins.effects, &effect.name) {
        (app.plugins.effects[index].desc.clone(), effect.state.clone())
    } else {
        return Err(format!("{} must finish loading before its settings can be saved", effect.name));
    };
    Ok(Stage { modulation:app.state.project.plugin_modulation.iter().find(|p|p.owner==os_model::modulation::Owner::Effect(track,slot)).cloned(),uid: Some(desc.uid()), name: desc.name, preset: None, texts: Vec::new(), state: Some(STANDARD.encode(bytes)), knobs: Vec::new(),
        appearance: mixer::slot_appearance(&app.state, track, slot), on: channel.slot_on[k], mix: channel.slot_mix[k] })
}

pub(crate) fn capture_slot(app: &mut App, track: u16, slot: u8) -> Result<Chain, String> {
    app.mixer_tick();
    app.sync_effects();
    let stage = capture_stage(app, track, slot)?;
    let chain = Chain { name: stage.name.chars().take(80).collect(), group: MINE, stages: vec![stage], favorite: false, words: "" };
    if !valid(&chain) { return Err("The effect settings are too large to copy".into()); }
    Ok(chain)
}

pub fn act(app: &mut App, hit: Hit) {
    let v = &mut app.state.plugin_picker;
    let c = &mut v.chains;
    let matches = c.matches(v.query.as_str(), v.sort);
    let picked = c.picked(&matches);
    let current = (picked.len() == 1).then(|| picked[0]);
    match hit {
        Hit::ChainGroup(group) => { c.group = group; c.reset_selection(); c.first = 0; }
        Hit::ChainTile(row) => c.select(&matches, row, app.ctrl, app.shift),
        Hit::ChainStar(i) => {
            c.reset_selection();
            c.chains[i].favorite = !c.chains[i].favorite;
            c.save();
            c.selected = c.matches(v.query.as_str(), v.sort).iter().position(|&id| id == i).unwrap_or(0);
        }
        Hit::ChainNew => {
            v.filter = 0;
            v.query.clear();
            v.first = 0;
            v.selected = 0;
            app.state.message = Some("Select effects with Ctrl/Cmd-click, then choose Save as chain".into());
        }
        Hit::ChainEdit | Hit::ChainDuplicate => {
            let Some(i) = current else { return };
            let mut draft = c.chains[i].clone();
            let original = (hit == Hit::ChainEdit && i >= c.factory_count).then_some(i);
            if original.is_none() {
                draft.name = format!("{} Copy", draft.name).chars().take(80).collect();
                draft.favorite = false;
                draft.words = "";
            }
            c.begin_edit(original, draft);
            c.first = 0;
        }
        Hit::ChainCategory => {
            if let Some((_, draft)) = &mut c.draft {
                let at = ORDER.iter().position(|&group| group == draft.group).unwrap_or(0);
                draft.group = ORDER[at % (ORDER.len() - 1) + 1];
            }
        }
        Hit::ChainDelete => {
            if let Some(i) = current.filter(|&i| i >= c.factory_count) {
                use crate::dialog::{Answer, Kind, Msg, Then};
                let name = &c.chains[i].name;
                let msg = Msg::new(Kind::Question, "Delete effect chain", vec![(format!("Delete “{name}” from My Chains?"), false)],
                    &[Answer::Yes, Answer::No], Then::DeleteEffectChain(i));
                app.show_msg(msg);
            }
        }
        Hit::ChainImport | Hit::ChainExport => {
            use crate::{dialog::Then, filedlg::{FileDlg, Mode}};
            let dlg = if hit == Hit::ChainImport {
                FileDlg::new(Mode::Open, "Import effect chain", "effect chain import", Then::ImportEffectChain)
            } else {
                let Some(i) = current else { return };
                FileDlg::new(Mode::Save, "Export effect chain", "effect chain export", Then::ExportEffectChain(i))
                    .name("Effect Chain.lemonchain")
            };
            app.file_dialog(dlg.filter("AQUILA effect chain", &["lemonchain"]));
        }
        Hit::ChainCancel => { c.draft = None; }
        Hit::ChainSave => {
            let Some((index, mut chain)) = c.draft.take() else { return };
            chain.name.clone_from(&c.draft_name.text);
            if !valid(&chain) {
                c.draft = Some((index, chain));
                app.state.message = Some("Enter a chain name and keep at least one effect".into());
                return;
            }
            let i = index.unwrap_or(c.chains.len());
            if let Some(index) = index { c.chains[index] = chain; } else { c.chains.push(chain); }
            c.save();
            c.group = MINE;
            v.query.clear();
            c.reset_selection();
            c.selected = c.matches("", v.sort).iter().position(|&id| id == i).unwrap_or(0);
            c.first = 0;
        }
        Hit::ChainMove(i, direction) => {
            if let Some((_, draft)) = &mut c.draft {
                let to = i.saturating_add_signed(direction as isize);
                if i < draft.stages.len() && to < draft.stages.len() { draft.stages.swap(i, to); }
            }
        }
        Hit::ChainRemove(i) => {
            if let Some((_, draft)) = &mut c.draft && draft.stages.len() > 1 && i < draft.stages.len() {
                draft.stages.remove(i);
            }
        }
        _ => {}
    }
}

pub fn editing(v: &super::View) -> bool { v.chains.draft.is_some() }

pub fn scroll(v: &mut super::View, delta: isize, cols: usize, rows: usize) {
    let c = &mut v.chains;
    let limit = if let Some((_, draft)) = &c.draft {
        draft.stages.len().saturating_sub(1)
    } else {
        c.matches(v.query.as_str(), v.sort).len().div_ceil(cols).saturating_sub(rows)
    };
    c.first = c.first.saturating_add_signed(delta).min(limit);
}

pub fn navigate(v: &mut super::View, delta: isize, cols: usize, rows: usize) {
    let c = &mut v.chains;
    let matches = c.matches(v.query.as_str(), v.sort);
    c.select(&matches, c.selected.saturating_add_signed(delta).min(matches.len().saturating_sub(1)), false, false);
    let row = c.selected / cols;
    c.first = c.first.clamp(row.saturating_sub(rows - 1), row);
}

pub fn name_input(v: &mut super::View, text: Option<&str>) {
    if let Some((_, draft)) = &mut v.chains.draft {
        if let Some(text) = text {
            let room = 80usize.saturating_sub(draft.name.chars().count());
            draft.name.extend(text.chars().filter(|c| !c.is_control()).take(room));
        } else {
            draft.name.pop();
        }
    }
}

fn button(ui: &mut Ui, r: Rect, label: &str, hit: Hit, active: bool) {
    let hover = ui.hit(r, Action::PluginPicker(hit), label.to_owned());
    let background = if active { ui.t.main() } else if hover { Color::rgb(0x383a3e) } else { Color::rgb(0x292b2e) };
    ui.c.fill_rrect(r, r.h * 0.42, background);
    ui.c.text_center(Font::light(12, 0).natural(), r, if active { ui.t.on_main() } else { ui.t.text }, label);
}

pub fn layout(r: Rect) -> (f32, usize, usize) {
    let sidebar = if r.w >= 740. { 186. } else { 114. };
    let cols = if r.w >= 880. { 2 } else { 1 };
    let rows = ((r.h - 205.) / 138.).floor().max(1.) as usize;
    (sidebar, cols, rows)
}

pub fn panel_rect(s: &State, r: Rect) -> Rect {
    let (w, h) = s.screen;
    let w = w.max(1.);
    let h = h.max(1.);
    let width = r.w.clamp(680_f32.min(w), w);
    let height = r.h.clamp(540_f32.min(h), h);
    Rect::new(r.x.clamp(0., w - width), r.y.clamp(0., h - height), width, height)
}

pub fn paint(ui: &mut Ui, s: &State, r: Rect) {
    let v = &s.plugin_picker;
    let c = &v.chains;
    let (sidebar, cols, rows) = layout(r);
    let x = r.x + 30. + sidebar;
    let w = (r.right() - 18. - x).max(1.);
    let y = r.y + 105.;
    let bottom = r.bottom() - 83.;
    let matches = c.matches(v.query.as_str(), v.sort);
    let picked = c.picked(&matches);
    let selected = (picked.len() == 1).then(|| picked[0]);
    ui.c.push_clip(Rect::new(r.x + 16., y, r.w - 32., (bottom - y).max(0.)));
    for (line, group) in ORDER.into_iter().enumerate() {
        let label = GROUPS[group];
        if y + line as f32 * 32. + 28. > bottom { break; }
        let count = (0..c.chains.len()).filter(|&i| c.in_group(i, group)).count();
        let row = Rect::new(r.x + 18., y + line as f32 * 32., sidebar, 28.);
        let hover = ui.hit(row, Action::PluginPicker(Hit::ChainGroup(group)), label);
        if group == c.group || hover {
            ui.c.fill_rrect(row, 7., if group == c.group { Color::rgb(0x3a3520) } else { Color::rgb(0x28292c) });
        }
        if group == c.group { ui.c.stroke_rrect(row, 7., 1., ui.t.main().with_alpha(140)); }
        ui.c.text_clip(Font::light(13, 0).natural(), row.x + 10., row.y + 6., row.w - 35., ui.t.text, label);
        ui.c.text_center(Font::light(11, 0).natural(), Rect::new(row.right() - 28., row.y, 25., row.h),
            ui.t.text_dim, &count.to_string());
    }
    if let Some((_, draft)) = &c.draft {
        ui.c.text_clip(Font::new(13).bold(), x, y, w, ui.t.text_dim, "CHAIN NAME");
        let name = Rect::new(x, y + 23., (w - 125.).max(1.), 32.);
        ui.c.stroke_rrect(name, 6., 1., ui.t.main());
        use crate::dialog::text;
        let font = Font::new(15);
        let inner = Rect::new(name.x + 10.0, name.y, (name.w - 20.0).max(1.0), name.h);
        let origin = text::paint(ui, inner, &c.draft_name, c.focused, font, ui.t.text, ui.t.main().with_alpha(90), "Chain name");
        text::carets(ui, name, &c.draft_name, font, origin, |i| Action::TextCaret(text::Target::PickerName, i), "Chain name");
        button(ui, Rect::new(x + w - 119., y + 23., 119., 32.), GROUPS[draft.group], Hit::ChainCategory, false);
        for (i, stage) in draft.stages.iter().enumerate().skip(c.first) {
            let sy = y + 62. + (i - c.first) as f32 * 30.;
            if sy + 28. > bottom { break; }
            ui.c.text_clip(Font::new(13), x, sy + 6., (w - 107.).max(0.), ui.t.text, &stage.name);
            for (offset, label, hit) in [(102., "↑", Hit::ChainMove(i, -1)), (68., "↓", Hit::ChainMove(i, 1)), (34., "×", Hit::ChainRemove(i))] {
                button(ui, Rect::new(x + w - offset, sy, 29., 25.), label, hit, false);
            }
        }
    } else {
        ui.c.text_clip(Font::new(16).bold(), x, y, w, ui.t.text, &format!("Effect Chains  ·  {}", matches.len()));
        if matches.is_empty() { ui.c.text_clip(Font::new(13), x, y + 47., w, ui.t.text_dim, "No matching chains"); }
        let width = (w - (cols - 1) as f32 * 12.) / cols as f32;
        let first = c.first.min(matches.len().div_ceil(cols).saturating_sub(rows));
        for (n, &index) in matches.iter().skip(first * cols).take(rows * cols).enumerate() {
            let chain = &c.chains[index];
            let card = Rect::new(x + (n % cols) as f32 * (width + 12.), y + 29. + (n / cols) as f32 * 138., width, 126.);
            if card.bottom() > bottom { break; }
            let row = first * cols + n;
            let chosen = picked.contains(&index);
            let hover = ui.hit(card, Action::PluginPicker(Hit::ChainTile(row)),
                if crate::workspace_visibility::shown(BATCH_VISIBILITY) {
                    format!("{} · Ctrl/Cmd-click to toggle, Shift-click for a range, drag to Mixer", chain.name)
                } else { chain.name.clone() });
            ui.c.fill_rect_gradient(card, Color::rgb(0x252629), Color::rgb(0x1b1c1e), 9.);
            if hover || chosen { ui.c.stroke_rrect(card, 9., if chosen { 2. } else { 1. }, ui.t.main()); }
            ui.c.text_clip(Font::light(16, 0).natural().bold(), card.x + 12., card.y + 10., width - 58., ui.t.text, &chain.name);
            button(ui, Rect::new(card.right() - 38., card.y + 5., 28., 26.),
                if chain.favorite { "★" } else { "☆" }, Hit::ChainStar(index), chain.favorite);
            // Over four effects, the pictures shrink to show the whole chain and their names share one line.
            let long = chain.stages.len() > 4;
            let count = chain.stages.len().min(((width - 24.) / 36.).max(4.) as usize);
            let tile = (width - 24.) / count as f32;
            let gap = if long { 6. } else { 16. };
            for (i, stage) in chain.stages.iter().take(count).enumerate() {
                let px = card.x + 12. + i as f32 * tile;
                let preview = Rect::new(px, card.y + 34., tile - gap, 58.);
                let uid = stage.uid.as_deref().map(crate::plugins::canonical_uid);
                let entry = s.plugdb.lists.fx.iter().find(|e| match &uid {
                    Some(uid) => e.uid == *uid || Some(&e.uid) == stage.uid.as_ref(), None => e.name == stage.name,
                });
                ui.c.push_clip(preview);
                if let Some(image) = entry.and_then(|e| v.images.get(&e.uid)) {
                    crate::plugin_artwork::draw(ui, preview, image);
                } else { fallback(ui, preview, true); }
                ui.c.pop_clip();
                if long { continue; }
                if i + 1 < count {
                    ui.c.text_center(Font::new(15), Rect::new(preview.right(), preview.y, 16., preview.h), ui.t.text_dim, "›");
                }
                let pill = Rect::new(px + 2., card.y + 99., (tile - 20.).min(124.), 18.);
                ui.c.fill_rrect(pill, 9., Color::rgb(0x303135));
                ui.c.text_clip(Font::light(10, 0).natural(), pill.x + 7., pill.y + 3., pill.w - 12.,
                    ui.t.text, stage.name.trim_start_matches("Lemon "));
            }
            if long {
                let names: Vec<_> = chain.stages.iter().map(|s| s.name.trim_start_matches("Lemon ").trim_start_matches("ML ")).collect();
                ui.c.text_clip(Font::light(11, 0).natural(), card.x + 12., card.y + 101., width - 24., ui.t.text_dim, &names.join(" › "));
            }
        }
    }
    ui.c.pop_clip();
    let footer = Rect::new(x, bottom + 8., w, 60.);
    ui.c.fill_rrect(footer, 8., Color::rgb(0x1d1e20));
    if c.draft.is_some() {
        button(ui, Rect::new(footer.right() - 154., footer.y + 15., 70., 30.), "Save", Hit::ChainSave, true);
        button(ui, Rect::new(footer.right() - 77., footer.y + 15., 70., 30.), "Cancel", Hit::ChainCancel, false);
    } else {
        button(ui, Rect::new(r.x + 18., footer.y - 26., sidebar, 27.), "+ Create New Chain", Hit::ChainNew, true);
        button(ui, Rect::new(r.x + 18., footer.y + 5., sidebar, 27.), "Import Chain…", Hit::ChainImport, false);
        if selected.is_some() {
            button(ui, Rect::new(r.x + 18., footer.y + 36., sidebar, 27.), "Export Selected…", Hit::ChainExport, false);
        }
        if picked.len() > 1 {
            let effects: usize = picked.iter().map(|&i| c.chains[i].stages.len()).sum();
            ui.c.text_clip(Font::new(14).bold(), x + 10., footer.y + 8., (w - 100.).max(0.), ui.t.text,
                &format!("{} chains selected", picked.len()));
            ui.c.text_clip(Font::new(12), x + 10., footer.y + 31., (w - 100.).max(0.), ui.t.text_dim,
                &format!("{effects} effects · {}", mixer::name(s, s.selected_mixer)));
            button(ui, Rect::new(footer.right() - 80., footer.y + 15., 72., 30.), "Choose", Hit::Choose, true);
        }
        if let Some(index) = selected {
            let chain = &c.chains[index];
            let personal = index >= c.factory_count;
            let buttons = if personal { 311. } else { 235. };
            ui.c.text_clip(Font::light(14, 0).natural().bold(), x + 10., footer.y + 8., (w - buttons - 16.).max(0.), ui.t.text, &chain.name);
            ui.c.text_clip(Font::new(12), x + 10., footer.y + 31., (w - buttons - 16.).max(0.), ui.t.text_dim,
                &format!("{}  ·  {} effects  ·  {}", GROUPS[chain.group], chain.stages.len(), mixer::name(s, s.selected_mixer)));
            let right = footer.right();
            button(ui, Rect::new(right - 80., footer.y + 15., 72., 30.), "Choose", Hit::Choose, true);
            button(ui, Rect::new(right - 162., footer.y + 15., 74., 30.), "Duplicate", Hit::ChainDuplicate, false);
            button(ui, Rect::new(right - 235., footer.y + 15., 65., 30.), if personal {"Edit"} else {"Customize"}, Hit::ChainEdit, false);
            if personal {
                button(ui, Rect::new(right - 311., footer.y + 15., 68., 30.), "Delete", Hit::ChainDelete, false);
            }
        }
    }
}

/// The chains' groups in the order they are shown: name, number, how many are in it, and whether it is open.
pub(super) fn groups(v: &View) -> Vec<(&'static str, usize, usize, bool)> {
    ORDER.into_iter().map(|group| (GROUPS[group], group, (0..v.chains.len()).filter(|&i| v.in_group(i, group)).count(), group == v.group)).collect()
}

/// Whether exactly one chain is picked, and whether it is the user's own.
pub(super) fn picked_one(v: &super::View) -> Option<bool> {
    let c = &v.chains;
    match c.picked(&c.matches(v.query.as_str(), v.sort)).as_slice() {
        &[index] => Some(index >= c.factory_count),
        _ => None,
    }
}

/// The chains as cards in `b`, or the one that is being made, and what goes with the picked one in `foot`.
pub(super) fn paint_studio(ui: &mut Ui, s: &State, b: Rect, foot: Rect) {
    use crate::prefs::language::Language;
    use crate::views::{dialog::studio as sheet, glyphs, pane};
    use super::studio::{face, symbol};
    let v = &s.plugin_picker;
    let c = &v.chains;
    let t = ui.t;
    let language = Language::current();
    let (_, cols, rows) = super::geometry(s);
    let cy = foot.cy();
    let key = |ui: &mut Ui, right: f32, label: &'static str, act: Hit, main: bool| {
        let label = language.text(label);
        let w = pane::button_width(ui, label).max(76.0);
        pane::wide(ui, Rect::new(right - w, cy - 13.0, w, 26.0), label, Action::PluginPicker(act), "", main);
        right - w - 8.0
    };
    if let Some((_, draft)) = &c.draft {
        use crate::dialog::text;
        let name = Rect::new(b.x, b.y, b.w - 150.0, 26.0);
        sheet::well(ui, name, c.focused);
        let font = Font::new(15);
        let inner = Rect::new(name.x + 9.0, name.y, (name.w - 18.0).max(1.0), name.h);
        let hint = language.text("Chain name");
        let origin = text::paint(ui, inner, &c.draft_name, c.focused, font, t.text, t.main().with_alpha(120), hint);
        text::carets(ui, name, &c.draft_name, font, origin, |i| Action::TextCaret(text::Target::PickerName, i), hint);
        pane::field(ui, Rect::new(name.right() + 10.0, name.y, 140.0, name.h), None, None, language.text(GROUPS[draft.group]),
            Action::PluginPicker(Hit::ChainCategory), language.text("Category"));
        for (i, stage) in draft.stages.iter().enumerate().skip(c.first) {
            let row = Rect::new(b.x, b.y + 38.0 + (i - c.first) as f32 * 32.0, b.w, 30.0);
            if row.bottom() > b.bottom() { break; }
            sheet::card(ui, row);
            let y = row.cy() - ui.c.line_height(font) / 2.0;
            let small = row.cy() - ui.c.line_height(Font::new(13)) / 2.0;
            ui.c.text(Font::new(13), row.x + 12.0, small, t.text_dim, &(i + 1).to_string());
            ui.c.text_clip(font, row.x + 34.0, y, row.w - 140.0, t.text, &stage.name);
            let mut x = row.right() - 6.0;
            for (icon, act) in [(&glyphs::CLOSE, Hit::ChainRemove(i)), (&glyphs::DOWN, Hit::ChainMove(i, 1)), (&glyphs::UP, Hit::ChainMove(i, -1))] {
                let place = Rect::new(x - 24.0, row.cy() - 11.0, 24.0, 22.0);
                let hot = ui.hit(place, Action::PluginPicker(act), "");
                if hot { ui.c.fill_rrect(place, 5.0, t.button); }
                glyphs::draw(ui, icon, place, 12.0, if hot { t.glyph } else { t.text_dim });
                x = place.x - 2.0;
            }
        }
        let right = key(ui, foot.right(), "Save", Hit::ChainSave, true);
        key(ui, right, "Cancel", Hit::ChainCancel, false);
        return;
    }

    let matches = c.matches(v.query.as_str(), v.sort);
    let picked = c.picked(&matches);
    if matches.is_empty() { ui.c.text_clip(Font::new(14), b.x, b.y + 8.0, b.w, t.text_dim, language.text("No matching chains")); }
    let gap = 10.0;
    let width = (b.w - gap * (cols - 1) as f32) / cols as f32;
    let first = c.first.min(matches.len().div_ceil(cols).saturating_sub(rows));
    for (n, &index) in matches.iter().skip(first * cols).take(rows * cols).enumerate() {
        let chain = &c.chains[index];
        let card = Rect::new(b.x + (n % cols) as f32 * (width + gap), b.y + (n / cols) as f32 * 122.0, width, 112.0);
        let hot = ui.hit(card, Action::PluginPicker(Hit::ChainTile(first * cols + n)), "");
        face(ui, card, picked.contains(&index), hot);
        ui.c.text_clip(Font::new(15).bold(), card.x + 12.0, card.y + 10.0, width - 50.0, t.text, &chain.name);
        let star = Rect::new(card.right() - 32.0, card.y + 6.0, 24.0, 24.0);
        let over = ui.hit(star, Action::PluginPicker(Hit::ChainStar(index)), language.text("Favorites"));
        glyphs::draw(ui, &glyphs::STAR, star, 14.0, if chain.favorite { Color::rgb(0xf5c542) } else if over { t.glyph } else { t.text_faint });
        // The effects in their order, joined by the signal's line.
        let count = chain.stages.len().max(1);
        let pitch = ((width - 24.0) / count as f32).min(66.0);
        let side = (pitch - 12.0).clamp(18.0, 38.0);
        let y = card.y + 56.0;
        ui.c.fill_rect(Rect::new(card.x + 12.0 + side / 2.0, y - 0.75, pitch * (count - 1) as f32, 1.5), t.text_faint);
        for (i, stage) in chain.stages.iter().enumerate() {
            let tile = Rect::new(card.x + 12.0 + pitch * i as f32, y - side / 2.0, side, side);
            let kind = s.plugdb.lists.fx.iter().find(|e| e.name == stage.name).map_or("", |e| e.category);
            symbol(ui, tile, true, &stage.name, kind);
        }
        let names: Vec<_> = chain.stages.iter().map(|s| s.name.trim_start_matches("Lemon ").trim_start_matches("ML ")).collect();
        ui.c.text_clip(Font::new(12), card.x + 12.0, card.bottom() - 24.0, width - 24.0, t.text_dim, &names.join("  ›  "));
    }

    let mut right = foot.right();
    if !picked.is_empty() { right = key(ui, right, "Choose", Hit::Choose, true); }
    let name = match picked.as_slice() {
        &[index] => {
            right = key(ui, right, if index >= c.factory_count { "Edit" } else { "Customize" }, Hit::ChainEdit, false);
            c.chains[index].name.clone()
        }
        [] => String::new(),
        many => format!("{} chains selected", many.len()),
    };
    let more = Rect::new(right - 30.0, cy - 13.0, 30.0, 26.0);
    pane::sign(ui, more, &glyphs::MORE, Action::PluginPicker(Hit::More), language.text("More"), false);
    right = more.x - 14.0;
    let y = cy - ui.c.line_height(Font::new(15)) / 2.0;
    ui.c.text_clip(Font::new(15).bold(), foot.x, y, (right - foot.x).max(0.0), t.text, &name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_chains_picker_batch_choose_and_drop() {
        use super::super as picker;
        use crate::app::{Drag, Win};
        use crate::views::browser::Item;

        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.plugins = Plugins::builtins();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        app.state.z = vec![Win::Mixer];
        app.state.mixer.layout = mixer::WIDE;
        app.state.selected_mixer = 2;
        let mut canvas = os_ui::Canvas::new(1500, 910, 1.).unwrap();
        let hit = |app: &App, action| app.hits.iter().find(|h| h.action == action).unwrap().rect;
        let click = |app: &mut App, which| {
            let r = hit(app, Action::PluginPicker(which));
            app.mouse_move(r.cx(), r.cy());
            app.mouse_down();
            app.mouse_up();
        };
        let slot_names = |app: &App, track| {
            mixer::track(&app.state, track).unwrap().slots.iter().flatten()
                .filter_map(crate::project_plugins::wrapped_slot).map(|p| p.name).collect::<Vec<_>>()
        };

        picker::open(&mut app, Target::Fx(None));
        picker::act(&mut app, Hit::Filter(FILTER));
        app.paint(&mut canvas, None);
        click(&mut app, Hit::ChainTile(0));
        app.shift = true;
        click(&mut app, Hit::ChainTile(2));
        app.shift = false;
        app.ctrl = true;
        click(&mut app, Hit::ChainTile(1));
        app.ctrl = false;
        let v = &app.state.plugin_picker;
        let matches = v.chains.matches(v.query.as_str(), v.sort);
        assert_eq!(v.chains.picked(&matches), vec![matches[0], matches[2]]);
        let names: Vec<_> = [matches[0], matches[2]].into_iter()
            .flat_map(|i| v.chains.chains[i].stages.iter().map(|s| s.name.clone())).collect();
        app.paint(&mut canvas, None);
        click(&mut app, Hit::Choose);
        assert_eq!(slot_names(&app, 2), names);
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Insert effect chains"));

        // Grabbing either selected card carries the whole batch in the displayed order.
        let card = hit(&app, Action::PluginPicker(Hit::ChainTile(2)));
        app.mouse_move(card.cx(), card.cy());
        app.mouse_down();
        app.mouse_move(card.cx() + 12., card.cy());
        assert!(matches!(&app.drag, Some(Drag::Browser { item: Item::EffectChains(chains), .. }) if chains.len() == 2));
        app.paint(&mut canvas, None);
        let strip = hit(&app, Action::Mix(mixer::MHit::Strip(4)));
        app.mouse_move(strip.cx(), strip.cy());
        app.mouse_up();
        assert_eq!(slot_names(&app, 4), names);
        assert!(slot_names(&app, 2).is_empty());

        picker::open(&mut app, Target::All);
        picker::act(&mut app, Hit::Filter(FILTER));
        app.paint(&mut canvas, None);
        let card = hit(&app, Action::PluginPicker(Hit::ChainTile(1)));
        app.mouse_move(card.cx(), card.cy());
        app.mouse_down();
        app.mouse_move(card.cx() + 12., card.cy());
        assert!(matches!(&app.drag, Some(Drag::Browser { item: Item::EffectChains(chains), .. }) if chains.len() == 1));
        app.paint(&mut canvas, None);
        let strip = hit(&app, Action::Mix(mixer::MHit::Strip(3)));
        app.mouse_move(strip.cx(), strip.cy());
        app.mouse_up();
        assert!(!slot_names(&app, 3).is_empty());
    }

    #[test]
    fn effect_chains_picker_inserts_factory_recipes_and_undoes_the_whole_chain() {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.plugins = Plugins::builtins();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        app.state.selected_mixer = 2;
        let existing = plugins::new_slot("Keep this effect");
        app.state.project.mixer[2].slots[1] = Some(existing.clone());
        super::super::open(&mut app, Target::Fx(Some(0)));
        super::super::act(&mut app, Hit::Filter(FILTER));
        let mut canvas = os_ui::Canvas::new(1500, 910, 1.).unwrap();
        app.paint(&mut canvas, None);
        assert!(app.hits.iter().any(|h| h.action == Action::PluginPicker(Hit::ChainTile(0))));
        if let Some(path) = std::env::var_os("LEMON_CHAIN_SHOT") {
            canvas.pixmap.save_png(path).unwrap();
        }
        let chains = View::load();
        for chain in &chains.chains[..chains.factory_count] {
            insert(&mut app, std::slice::from_ref(chain), 2, Some(0)).unwrap_or_else(|e| panic!("{}: {e}", chain.name));
            let slots = &app.state.project.mixer[2].slots;
            assert_eq!(slots[1].as_ref(), Some(&existing));
            assert!(slots[0].is_none());
            let names: Vec<_> = slots.iter().enumerate().filter(|(i, _)| *i != 1)
                .filter_map(|(_, effect)| effect.as_ref().and_then(crate::project_plugins::wrapped_slot))
                .map(|effect| effect.name).collect();
            assert_eq!(names, chain.stages.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
            assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Insert effect chain"));
            app.mixer_tick();
            assert_eq!(app.state.project.mixer[2].slots.iter().flatten().count(), 1);
        }
        let mut unavailable = chains.chains[0].clone();
        unavailable.stages[1].name = "Missing effect".into();
        assert!(insert(&mut app, &[unavailable], 2, Some(0)).is_err());
        assert_eq!(app.state.project.mixer[2].slots.iter().flatten().count(), 1);
    }

    #[test]
    fn effect_chains_picker_captures_mixer_state_and_floats() {
        use super::super as picker;
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.plugins = Plugins::builtins();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        app.state.selected_mixer = 2;
        let factory = View::load();
        insert(&mut app, &factory.chains[..1], 2, None).unwrap();
        let source = plugins::fx_key(2, 0);
        let original = app.plugins.state(source).unwrap();
        app.state.project.mixer[2].slot_on[0] = false;
        app.state.project.mixer[2].slot_mix[0] = 0.37;
        let appearance = mixer::SlotAppearance {
            label: Some("Lead EQ".into()), color: Some(os_model::Rgb::new(40, 120, 180)), icon: Some("Wave".into()),
        };
        mixer::set_slot_appearance(&mut app.state, 2, 0, appearance.clone());
        assert_eq!(mixer::run(&mut app, mixer::MCmd::SaveEffectChain(2)), None);
        assert!(editing(&app.state.plugin_picker));
        assert!(app.state.plugin_picker.chains.draft_name.all);
        use winit::keyboard::{Key, NamedKey};
        app.key(&Key::Character("Lead".into()), false, false);
        app.key(&Key::Named(NamedKey::Space), false, false);
        app.key(&Key::Character("vocal".into()), false, false);
        picker::act(&mut app, Hit::ChainCategory);
        picker::act(&mut app, Hit::ChainSave);
        let c = &app.state.plugin_picker.chains;
        assert_eq!(c.chains.last().unwrap().group, 1);
        assert_eq!(c.matches("lead vocal", 0).len(), 1);
        let path = std::env::temp_dir().join(format!("lemon-effect-chain-{}.lemonchain", std::process::id()));
        assert_eq!(export(&app, c.chains.len() - 1, &path), "Exported Lead vocal");
        assert_eq!(import(&mut app, &path), "Imported Lead vocal");
        std::fs::remove_file(path).unwrap();
        app.state.selected_mixer = 3;
        picker::act(&mut app, Hit::Choose);
        assert!(app.state.plugin_picker.open);
        assert_eq!(app.plugins.state(plugins::fx_key(3, 0)), Some(original));
        assert!(!app.state.project.mixer[3].slot_on[0]);
        assert_eq!(app.state.project.mixer[3].slot_mix[0], 0.37);
        assert_eq!(mixer::slot_appearance(&app.state, 3, 0), appearance);

        let mut canvas = os_ui::Canvas::new(1200, 800, 1.).unwrap();
        app.state.plugin_picker.chains.rect = Some(Rect::new(70., 70., 810., 620.));
        app.paint(&mut canvas, None);
        let hit = |app: &App, which| app.hits.iter().find(|h| h.action == Action::PluginPicker(which)).unwrap().rect;
        let title = hit(&app, Hit::ChainMovePanel);
        app.mouse = (title.cx(), title.cy());
        assert!(picker::mouse_down(&mut app));
        assert!(picker::mouse_move(&mut app, title.cx() + 50., title.cy() + 20.));
        assert!(picker::mouse_up(&mut app));
        assert_eq!(app.state.plugin_picker.chains.rect.unwrap().x, 120.);
        app.paint(&mut canvas, None);
        let grip = hit(&app, Hit::ChainResizePanel);
        app.mouse = (grip.cx(), grip.cy());
        assert!(picker::mouse_down(&mut app));
        assert!(picker::mouse_move(&mut app, grip.cx() - 100., grip.cy() - 70.));
        assert!(picker::mouse_up(&mut app));
        assert_eq!(app.state.plugin_picker.chains.rect.unwrap().w, 710.);
        app.mouse = (20., 760.);
        assert!(!picker::mouse_down(&mut app));
        assert!(!picker::mouse_up(&mut app));
        assert!(!app.state.plugin_picker.chains.focused);
    }

    fn vocal_app() -> App {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.plugins = Plugins::builtins();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        app.state.selected_mixer = 2;
        app
    }

    /// The text of knob `name` of the effect in `slot` of insert 2.
    fn shown(app: &App, slot: u8, name: &str) -> String {
        let plugin = app.plugins.hosted[&plugins::fx_key(2, slot)].plugin.lock().unwrap();
        let knob = (0..plugin.param_count()).filter_map(|i| plugin.param_info(i)).find(|i| i.name == name).unwrap_or_else(|| panic!("no knob {name}"));
        plugin.param_text(knob.id, plugin.param_value(knob.id).unwrap()).unwrap()
    }

    /// Three sung notes, loud, quiet and loud, each after an "s" (48 kHz, peak at -6 dB).
    fn voice() -> Vec<f32> {
        let (rate, each) = (48000f64, 0.6);
        let (mut phase, mut seed, mut low) = (0f64, 0x1234_5678u32, 0f64);
        let out: Vec<f64> = (0..(3. * each * rate) as usize).map(|i| {
            let t = i as f64 / rate;
            let note = (t / each) as usize;
            let (u, hz, loud) = (t - note as f64 * each, [220., 261.63, 329.63][note], [0.8, 0.4, 1.][note]);
            phase += hz / rate;
            let body = ((u - 0.1) / 0.03).clamp(0., 1.) * ((0.52 - u) / 0.06).clamp(0., 1.);
            let sung = (1..=30).map(f64::from).map(|h| {
                let near = |formant: f64, gain: f64| gain / (1. + ((h * hz - formant) / 110.).powi(2));
                (near(700., 1.) + near(1200., 0.5) + near(2600., 0.25) + 0.02) * (std::f64::consts::TAU * phase * h).sin()
            }).sum::<f64>();
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = f64::from(seed) / f64::from(u32::MAX) * 2. - 1.;
            low += 0.5 * (noise - low);
            let hiss = ((u - 0.01) / 0.02).clamp(0., 1.) * ((0.11 - u) / 0.03).clamp(0., 1.);
            (sung * body + (noise - low) * hiss * 0.3) * loud
        }).collect();
        let peak = out.iter().fold(0f64, |a, x| a.max(x.abs()));
        out.iter().map(|x| (x / peak * 0.5) as f32).collect()
    }

    #[test]
    fn vocal_chains_answer_to_a_style_or_a_singer() {
        let chains = View::load();
        let factory = &chains.chains[..chains.factory_count];
        assert_eq!(factory.len(), 7 + vocals::BOOKS.iter().map(|(_, recipes)| recipes.len()).sum::<usize>());
        let names: std::collections::BTreeSet<_> = factory.iter().map(|c| c.name.to_lowercase()).collect();
        assert_eq!(names.len(), factory.len(), "two chains of one name");
        for (group, recipes) in vocals::BOOKS {
            for recipe in recipes { assert!(factory.iter().any(|c| c.name == recipe.name && c.group == group && valid(c)), "{}", recipe.name); }
        }
        assert_eq!(factory[6].name, "Mastering Chain – Balanced", "the chains that were there keep their places: favorites are saved by place");
        for recipe in &vocals::RECIPES {
            let found = chains.matches(recipe.words, 0);
            assert_eq!(found.iter().map(|&i| chains.chains[i].name.as_str()).collect::<Vec<_>>(), [recipe.name], "{}", recipe.words);
            assert_eq!(chains.matches(recipe.name, 0)[0], found[0], "a name typed out comes first");
            assert!(recipe.words.split(' ').all(|word| !recipe.name.to_lowercase().contains(word)), "a name says how it sounds: {}", recipe.name);
            let chain = &chains.chains[found[0]];
            assert!(valid(chain) && chain.group == 1, "{}", recipe.name);
        }
        assert!(chains.matches("trap", 0).len() >= 2 && chains.matches("r&b plate", 0).len() >= 2);
        // "pop" is a style before it is part of a singer's name: what only the hidden words found comes last.
        for sort in 0..3 {
            let pop: Vec<_> = chains.matches("pop", sort).into_iter().map(|i| chains.chains[i].name.as_str()).collect();
            let named = pop.iter().take_while(|name| name.contains("Pop")).count();
            assert!(named >= 5 && pop[named..].contains(&"Drill – Deep Tape") && pop[named..].iter().all(|name| !name.contains("Pop")), "{pop:?}");
        }
        // Whoever does not know a chain's name finds it by its group, in the interface's language too.
        for (words, group) in [("kick", 2), ("guitar", 4), ("piano", 8), ("mastering", 6)] {
            assert!(chains.matches(words, 0).iter().any(|&i| chains.chains[i].group == group), "{words}");
        }
    }

    #[test]
    fn a_voice_comes_out_of_every_vocal_chain() {
        let mut app = vocal_app();
        let dry = voice();
        let loudness = |x: &[f32]| 10. * (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).log10();
        for chain in View::load().chains.iter().skip(7).take(vocals::RECIPES.len()) {
            insert(&mut app, std::slice::from_ref(chain), 2, Some(0)).unwrap_or_else(|e| panic!("{}: {e}", chain.name));
            let mut sound = [dry.clone(), dry.clone()];
            for (i, stage) in chain.stages.iter().enumerate() {
                let slot = mixer::visible_user_slot(&app.state, 2, i);
                let mut plugin = app.plugins.hosted[&plugins::fx_key(2, slot)].plugin.lock().unwrap();
                assert!(plugin.activate(48000));
                let before = sound.clone();
                let [left, right] = &mut sound;
                for (left, right) in left.chunks_mut(512).zip(right.chunks_mut(512)) { plugin.process_fx(48000, left, right); }
                let late = plugin.latency() as usize;
                for (wet, dry) in sound.iter_mut().zip(&before) {
                    for (i, wet) in wet.iter_mut().enumerate() {
                        assert!(wet.is_finite(), "{}: {}", chain.name, stage.name);
                        let dry = i.checked_sub(late).map_or(0., |i| dry[i]);
                        *wet = dry + (*wet - dry) * stage.mix as f32;
                    }
                }
            }
            let peak = sound.iter().flatten().fold(0f32, |a, x| a.max(x.abs()));
            assert!(peak < 1., "{} clips: {peak}", chain.name);
            let change = loudness(&sound.concat()) - loudness(&dry);
            assert!(change.abs() < 5., "{}: {change:+.1} dB", chain.name);
            assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Insert effect chain"));
            app.mixer_tick();
        }
    }

    /// Every knob of the other chains is found and reads what the chain says, and something is heard at the end.
    fn play_the_others(part: usize) {
        use plugins::knob_text::{amount, same};
        let (dry, mut app) = (voice(), vocal_app());
        let chains: Vec<Chain> = View::load().chains.into_iter().skip(7 + vocals::RECIPES.len()).skip(part).step_by(4).collect();
        assert!(chains.len() > 20);
        for chain in &chains {
            let mut sound = [dry.clone(), dry.clone()];
            let said = bench::play(&mut app, chain, &mut sound).unwrap_or_else(|e| panic!("{}: {e}", chain.name));
            for (stage, said) in chain.stages.iter().zip(&said) {
                for (knob, text) in &stage.texts {
                    // A knob that stays where it comes is not listed.
                    let Some(shown) = said["knobs"][knob].as_str() else { continue };
                    let near = amount(text).zip(amount(shown)).is_some_and(|(a, b)| (a - b).abs() <= (a.abs() * 0.05).max(1.));
                    assert!(same(shown, text) || near, "{}: {} {knob} reads {shown}, not {text}", chain.name, stage.name);
                }
            }
            let peak = sound.iter().flatten().fold(0f32, |a, x| a.max(x.abs()));
            assert!((0.003..4.).contains(&peak), "{}: {peak}", chain.name);
        }
    }
    #[test]
    fn the_other_chains_play_one() { play_the_others(0); }
    #[test]
    fn the_other_chains_play_two() { play_the_others(1); }
    #[test]
    fn the_other_chains_play_three() { play_the_others(2); }
    #[test]
    fn the_other_chains_play_four() { play_the_others(3); }

    /// With the microphone off nothing is heard: no effect of a chain hisses by itself. Every chain, and every included
    /// effect as it opens. An effect sleeps until something reaches it, so a tick that nobody hears wakes each of them
    /// first, as the microphone does when it is switched off.
    fn silence_stays_silent(part: usize) {
        let mut app = vocal_app();
        let one = |name: &str| Chain { name: name.into(), group: 1, favorite: false, words: "", stages: vec![Stage {
            modulation: None, name: name.into(), uid: None, preset: None, state: None, knobs: Vec::new(), texts: Vec::new(),
            appearance: Default::default(), on: true, mix: 1.,
        }] };
        let all: Vec<Chain> = plugins::LINKED_EFFECTS.iter().map(|n| one(n)).chain(View::load().chains).skip(part).step_by(4).collect();
        assert!(all.len() > 40);
        let mut heard = Vec::new();
        for chain in &all {
            let tick: Vec<f32> = (0..48000).map(|i| if i < 32 { 2e-5 } else { 0. }).collect();
            let mut sound = [tick.clone(), tick];
            let said = bench::play(&mut app, chain, &mut sound).unwrap_or_else(|e| panic!("{}: {e}", chain.name));
            let tail = |v: &serde_json::Value| v["tail"].as_f64().unwrap();
            // The tick itself is at -94 dBFS and a long delay still repeats it.
            if let Some(first) = said.iter().find(|s| tail(s) > -90.) {
                heard.push(format!("{}: {} {:.1} dBFS, {:.1} at the end", chain.name, first["effect"], tail(first), tail(said.last().unwrap())));
            }
        }
        assert!(heard.is_empty(), "a sound out of nothing in {}:\n{}", heard.len(), heard.join("\n"));
    }
    #[test]
    fn silence_stays_silent_one() { silence_stays_silent(0); }
    #[test]
    fn silence_stays_silent_two() { silence_stays_silent(1); }
    #[test]
    fn silence_stays_silent_three() { silence_stays_silent(2); }
    #[test]
    fn silence_stays_silent_four() { silence_stays_silent(3); }

    #[test]
    fn pro_vocal_chains_play_cleanly_and_level_matched() {
        use plugins::knob_text::{amount, same};
        let (dry, mut app) = (voice(), vocal_app());
        let loudness = |x: &[f32]| 10. * (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).log10();
        let all = View::load().chains;
        for chain in all.iter().take(2).chain(vocals::PRO_VOCALS.iter().map(|r| all.iter().find(|c| c.name == r.name).expect("flagship chain"))) {
            let mut sound = [dry.clone(), dry.clone()];
            let said = bench::play(&mut app, chain, &mut sound).unwrap_or_else(|e| panic!("{}: {e}", chain.name));
            for (stage, said) in chain.stages.iter().zip(&said) {
                for (knob, text) in &stage.texts {
                    let Some(shown) = said["knobs"][knob].as_str() else { continue };
                    let near = amount(text).zip(amount(shown)).is_some_and(|(a, b)| (a - b).abs() <= (a.abs() * 0.05).max(1.));
                    assert!(same(shown, text) || near, "{}: {} {knob} reads {shown}, not {text}", chain.name, stage.name);
                }
            }
            let peak = sound.iter().flatten().fold(0f32, |a, x| a.max(x.abs()));
            let change = loudness(&sound.concat()) - loudness(&dry);
            assert!(peak < 1., "{} clips: {peak:.3}", chain.name);
            assert!(change.abs() < 5., "{}: {change:+.1} dB", chain.name);
        }
    }

    #[test]
    fn a_vocal_chain_takes_the_song_s_key() {
        let chains = View::load();
        let chain = chains.chains.iter().find(|c| c.words == "travis scott").unwrap();
        let mut app = vocal_app();
        insert(&mut app, std::slice::from_ref(chain), 2, Some(0)).unwrap();
        let tune = mixer::visible_user_slot(&app.state, 2, 3);
        assert_eq!([shown(&app, tune, "Amount"), shown(&app, tune, "Scale")], ["100.0%", "Chromatic"], "a song without a key");
        crate::history::undo(&mut app.state);
        app.mixer_tick();
        let named = |name: &str| (os_model::chords::FIRST_SCALE..=88).find(|&k| os_model::chords::label(k) == name).unwrap();
        // Only the project's own key counts: the piano roll's copy can lag behind it.
        for (scale, name) in [("Major", "Major"), ("Dorian", "Dorian"), ("Blues", "Blues"), ("Whole tone", "Chromatic")] {
            app.state.project.harmony = Some((9, named(scale) as u8, 0));
            insert(&mut app, std::slice::from_ref(chain), 2, Some(0)).unwrap();
            assert_eq!([shown(&app, tune, "Key"), shown(&app, tune, "Scale")], [if name == "Chromatic" { "C" } else { "A" }, name]);
            crate::history::undo(&mut app.state);
            app.mixer_tick();
        }
        // A scale option of the piano roll stores the C major nobody picked: it must not pull the voice there.
        app.state.project.harmony = None;
        crate::harmony::run(&mut app, crate::harmony::HCmd::ScaleOnly);
        assert!(app.state.project.harmony.is_some());
        insert(&mut app, std::slice::from_ref(chain), 2, Some(0)).unwrap();
        assert_eq!(shown(&app, tune, "Scale"), "Chromatic");
    }

    /// A chain is written in decibels, hertz and beats: this is what the effects' own displays make of it.
    #[test]
    fn a_vocal_chain_sets_the_knobs_it_names() {
        let mut app = vocal_app();
        let chains = View::load();
        insert(&mut app, std::slice::from_ref(chains.chains.iter().find(|c| c.words == "travis scott").unwrap()), 2, Some(0)).unwrap();
        let s = |i: usize| mixer::visible_user_slot(&app.state, 2, i);
        for (idx, name, text) in [
            (0, "Amount", "40%"),
            (1, "Threshold", "-30.0 dB"), (1, "Reduction", "9.0 dB"),
            (2, "Target", "-18.0 dB"), (2, "Max boost", "5.0 dB"), (2, "Max cut", "-5.0 dB"),
            (4, "Band 1 type", "High pass"), (4, "Band 1 freq", "85Hz"), (4, "Band 1 width", "55%"), (4, "Band 1 order", "2"), (4, "Band 2 type", "Peaking"), (4, "Band 2 freq", "300Hz"), (4, "Band 2 level", "-2.5dB"),
            (5, "Ratio", "8:1"), (5, "Attack", "20 µs"), (5, "Release", "50 ms"),
            (6, "Comp ratio", "4.0:1"), (6, "Comp threshold", "-19.0dB  0.11"), (6, "Comp attack time", "3.00ms"),
            (7, "Amount", "75.0%"),
            (8, "Air band", "16 kHz"), (8, "Air", "46%"),
            (9, "Voices", "4 voices"), (9, "Detune", "10.0 ct"), (9, "Mix", "26%"),
            (10, "Delay type", "Ping Pong"), (10, "Time", "1:16"), (10, "Feedback level", "30.0%"),
            (11, "Decay", "3.20 s"), (11, "Pre-delay", "20.0 ms"), (11, "Low cut", "200 Hz"),
        ] { assert_eq!(shown(&app, s(idx), name), text, "slot {idx} ({}): {name}", s(idx)); }
        // The project holds what the effects play, not what they were before their knobs moved.
        for idx in 0..12 {
            let slot = s(idx);
            let stored = app.state.project.mixer[2].slots[usize::from(slot)].as_ref().and_then(crate::project_plugins::wrapped_slot).unwrap();
            assert_eq!(Some(stored.state), app.plugins.state(plugins::fx_key(2, slot)), "{}", stored.name);
        }
        // Every slot plays whole (ML Doubler mixes dry/wet internally around the anchored lead).
        let mix = &app.state.project.mixer[2].slot_mix;
        assert!((0..12).all(|idx| mix[usize::from(s(idx))] == 1.));
    }

    #[test]
    fn the_steps_of_a_vocal_chain_do_what_they_say() {
        use vocals::Step;
        // The FET compressor is at unity with both knobs at -24 dB: 48 + input + output is what it gives back, for what
        // it held and for the room after it. 15 dB and more is a voice crushed by accident.
        for recipe in &vocals::RECIPES {
            for step in recipe.steps {
                if let Step::Fet { ratio, output, .. } = *step {
                    let back = 48. + vocals::fet_input(ratio) + output;
                    assert!((3. ..=13.).contains(&back), "{} gives back {back:.1} dB", recipe.name);
                }
            }
        }
        // The exciter makes harmonics: a 5 kHz tone comes out with some of its third, at 15 kHz.
        let mut app = vocal_app();
        let chains = View::load();
        let chain = chains.chains.iter().find(|c| c.words == "young thug").unwrap();
        insert(&mut app, std::slice::from_ref(chain), 2, Some(0)).unwrap();
        let slot = chain.stages.iter().position(|s| s.name == "ML Press").unwrap() as u8;
        let mut plugin = app.plugins.hosted[&plugins::fx_key(2, slot)].plugin.lock().unwrap();
        assert!(plugin.activate(48000));
        let wave = |hz: f64, i: usize| (std::f64::consts::TAU * hz * i as f64 / 48000.).sin_cos();
        let mut left: Vec<f32> = (0..24000).map(|i| (0.125 * wave(5000., i).0) as f32).collect();
        let mut right = left.clone();
        for (left, right) in left.chunks_mut(512).zip(right.chunks_mut(512)) { plugin.process_fx(48000, left, right); }
        let tone = |hz: f64| {
            let (s, c) = left.iter().enumerate().skip(4800).fold((0., 0.), |(s, c), (i, v)| (s + f64::from(*v) * wave(hz, i).0, c + f64::from(*v) * wave(hz, i).1));
            s.hypot(c)
        };
        let third = 20. * (tone(15000.) / tone(5000.)).log10();
        assert!((-45. ..-15.).contains(&third), "third harmonic at {third:.1} dB");
    }

    #[test]
    fn a_copy_of_a_vocal_chain_keeps_its_knobs() {
        let mut app = vocal_app();
        super::super::open(&mut app, Target::Fx(None));
        super::super::act(&mut app, Hit::Filter(FILTER));
        app.state.plugin_picker.query.set("daft punk");
        super::super::act(&mut app, Hit::ChainDuplicate);
        super::super::act(&mut app, Hit::ChainSave);
        let chains = &app.state.plugin_picker.chains.chains;
        let (copy, original) = (chains.last().unwrap(), chains.iter().find(|c| c.words == "daft punk").unwrap());
        assert_eq!((copy.name.as_str(), copy.group, copy.words), ("Electronic – Robot Copy", 1, ""));
        assert_eq!(copy.stages, original.stages);
        let saved: Chain = serde_json::from_str(&serde_json::to_string(copy).unwrap()).unwrap();
        assert_eq!(&saved, copy);
        let mut broken = saved;
        broken.stages[0].knobs[0].1 = f64::NAN;
        assert!(!valid(&broken));
    }

    #[test]
    fn picking_another_preset_chain_replaces_the_previous_one() {
        let mut app = vocal_app();
        let manual = plugins::new_slot("Keep this effect");
        app.state.project.mixer[2].slots[0] = Some(manual.clone());

        let all = View::load().chains;
        let modern = all.iter().find(|c| c.name == "Vocal Chain – Modern").unwrap().clone();
        let clean = all.iter().find(|c| c.name == "Vocal Chain – Clean").unwrap().clone();
        let slot_names = |app: &App, track: u16| {
            mixer::track(&app.state, track).unwrap().slots.iter().enumerate()
                .filter(|(i, _)| *i != 0)
                .filter_map(|(_, e)| e.as_ref().and_then(crate::project_plugins::wrapped_slot))
                .map(|p| p.name).collect::<Vec<_>>()
        };

        // Load first chain on track 2; manual plugin at slot 0 remains untouched.
        super::super::open(&mut app, Target::Fx(None));
        load_preset_chain(&mut app, std::slice::from_ref(&modern), 2, None);
        assert_eq!(app.state.message.as_deref(), Some("Added Vocal Chain – Modern"));
        assert_eq!(app.state.project.mixer[2].slots[0].as_ref(), Some(&manual));
        assert_eq!(slot_names(&app, 2), modern.stages.iter().map(|s| s.name.clone()).collect::<Vec<_>>());

        // Close and reopen the picker: tracking survives and switching replaces only the previous chain's slots.
        super::super::close(&mut app);
        super::super::open(&mut app, Target::Fx(None));
        load_preset_chain(&mut app, std::slice::from_ref(&clean), 2, None);
        assert_eq!(app.state.message.as_deref(), Some("Replaced chain with Vocal Chain – Clean"));
        assert_eq!(app.state.project.mixer[2].slots[0].as_ref(), Some(&manual));
        assert_eq!(slot_names(&app, 2), clean.stages.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
        assert_eq!(app.state.project.mixer[2].slots.iter().flatten().count(), 1 + clean.stages.len());

        // Picking a chain that fails to prepare leaves the current chain intact.
        let mut unavailable = modern.clone();
        unavailable.stages[0].name = "No Such Effect".into();
        load_preset_chain(&mut app, &[unavailable], 2, None);
        assert!(app.state.message.as_deref().unwrap_or("").contains("unavailable"));
        assert_eq!(slot_names(&app, 2), clean.stages.iter().map(|s| s.name.clone()).collect::<Vec<_>>());

        // Loading a chain on track 3 never touches track 2.
        load_preset_chain(&mut app, std::slice::from_ref(&modern), 3, None);
        assert_eq!(slot_names(&app, 2), clean.stages.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
        assert_eq!(mixer::track(&app.state, 3).unwrap().slots.iter().flatten().count(), modern.stages.len());

        // Clicking a slot inside the loaded chain still replaces the whole chain cleanly at its start.
        let mid_slot = mixer::visible_user_slot(&app.state, 2, 3);
        load_preset_chain(&mut app, std::slice::from_ref(&modern), 2, Some(mid_slot));
        assert_eq!(app.state.message.as_deref(), Some("Replaced chain with Vocal Chain – Modern"));
        assert_eq!(app.state.project.mixer[2].slots[0].as_ref(), Some(&manual));
        assert_eq!(slot_names(&app, 2), modern.stages.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
        assert!(app.state.project.mixer[2].slots[1].is_some());

        // Single Undo restores the previous chain cleanly.
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Insert effect chain"));
        app.mixer_tick();
        assert_eq!(slot_names(&app, 2), clean.stages.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
    }
}
