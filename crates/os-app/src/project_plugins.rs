// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Hosted plugins in project files: what a save writes for plugin channels and mixer slots played by third-party
//! plugins (CLAP, VST3, VST2), and which plugin an opened project's wrapped channels and slots get.
//!
//! A third-party plugin is stored the way the project format stores every such plugin: as the wrapper plugin, whose
//! state names the plugin (format, class id, name, vendor, file) and holds the plugin's own saved state. Plugins
//! compiled into Lemon Studio keep their own mapping (Lemon Sampler = sampler channels, Lemon Parametric EQ = the
//! file's parametric EQ). Native plugins keep their own state format: a hosted native instance writes its state into
//! its channel or slot as it is, and native plugins that are not hosted keep the bytes the file had.
//!
// spec: flp/events/plugins.md (§4 the wrapper state, §6 what Lemon Studio writes)

use os_flp::wrapper::{self, WRAPPER};
use os_host::{Descriptor, Format};
use os_model::{Channel, ChannelKind, PluginRef, Project, SlotPlugin};
use os_session::project_plugins::has_companion_clap;
pub use os_session::project_plugins::plugin_title;

use crate::plugins::{format_name, fx_of, Available, Plugins};

/// A plugin compiled into Lemon Studio (its library is this program).
pub fn is_builtin(d: &Descriptor) -> bool {
    ml_plasma::is_builtin(d) || std::env::current_exe().is_ok_and(|exe| exe == d.path)
}

#[cfg(test)]
thread_local! {
    /// Tests: the built-in Lemon plugins stand in for third-party plugins.
    pub static WRAP_BUILTINS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Tests: the "real native plugins instead of Lemon recreations" preference for this thread, without touching the
    /// process environment other tests read.
    pub static NATIVE_FIRST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Whether an opened project's native plugins are played by the installed plugins even where a built-in Open
/// recreation would take them (the hidden settings toggle; spec: plugins/fruity-abi.md "Opened projects").
pub fn native_first() -> bool {
    #[cfg(test)]
    if let Some(v) = NATIVE_FIRST.with(|n| n.get()) {
        return v;
    }
    os_native::prefer_native()
}

/// Whether a channel or slot holding file id `id` is one a built-in Lemon recreation plays (3x Osc, Sytrus, Ogun, Fruity Slicer, the
/// parametric EQ, Edison, Love Philter, Maximus, FPC, the SoundFont player, and the effects of `plugins::FL_RECREATIONS`).
pub fn has_recreation(id: &str) -> bool {
    [crate::osc3::FILE_NAME, crate::citrus::FILE_NAME, crate::smith::FILE_NAME, crate::slicer::FILE_NAME, crate::plugins::EQ_FILE_NAME, crate::plugins::EDISON_FILE_NAME, crate::plugins::LOVE_PHILTER_FILE_NAME, crate::plugins::MAXIMUS_FILE_NAME, crate::drums::FILE_NAME, crate::soundfont::FILE_NAME, crate::soundfont::FILE_NAME_64]
        .iter()
        .any(|n| id.eq_ignore_ascii_case(n))
        || crate::plugins::recreation_of(id).is_some()
}

/// Whether a hosted plugin is saved inside the wrapper: CLAP, VST3 and VST2 plugins from plugin files, and the built-in
/// ones that have no file plugin of their own to be saved as (`has_companion_clap`).
pub fn is_wrapped(d: &Descriptor) -> bool {
    #[cfg(test)]
    if WRAP_BUILTINS.with(|w| w.get()) {
        return matches!(d.format, Format::Clap | Format::Vst3 | Format::Vst2 | Format::AudioUnit);
    }
    matches!(d.format, Format::Clap | Format::Vst3 | Format::Vst2 | Format::AudioUnit)
        && (!is_builtin(d) || d.name == "TIME-12" || has_companion_clap(d))
}

/// The project-file identity of a hosted plugin with its saved state. A built-in one with no file plugin of its own
/// (`has_companion_clap`) names its CLAP bundle in the per-user CLAP folder, where `bundle-plugins --install` puts
/// it: the wrapper takes the format from the file's extension, and another host can find the bundle there.
pub fn plugin_ref(d: &Descriptor, state: Vec<u8>) -> PluginRef {
    let path = if is_builtin(d) && d.name == "TIME-12" {
        std::path::PathBuf::from("TIME-12.vst3")
    } else if is_builtin(d) && has_companion_clap(d) {
        let file = format!("{}.clap", d.name);
        os_clap::standard_dirs().into_iter().next().map_or_else(|| file.clone().into(), |dir| dir.join(&file))
    } else {
        d.path.clone()
    };
    PluginRef {
        format: d.format.as_str().into(),
        // A CLAP id has no place in the wrapper state (spec §4): such plugins are found by file and name.
        id: if d.is_vst2_x86() { format!("{}:x86", d.id) }
            else if matches!(d.format, Format::Clap | Format::Vst3 | Format::Vst2 | Format::AudioUnit) { d.id.clone() }
            else { String::new() },
        name: d.name.clone(),
        vendor: d.vendor.clone(),
        path: path.to_string_lossy().into_owned(),
        state,
    }
}

/// Writes every hosted third-party plugin into `proj` (the copy a save writes): its channel or slot becomes a wrapped
/// plugin holding the plugin's identity and current state. A channel or slot the file already held as a wrapped
/// plugin keeps the wrapper records Lemon Studio does not edit. A copy in another format that stands in for the plugin
/// the file names, and that the user has not edited, leaves the file's wrapper as it is ([`untouched_stand_in`]).
pub fn store_hosted(proj: &mut Project, plugins: &Plugins) -> Result<(), String> {
    let mut copy=proj.clone();
    store_hosted_inner(&mut copy,plugins,false, |_| true)?;
    *proj=copy;
    Ok(())
}
/// Project saves keep working even when a plugin declines state capture.
pub fn store_for_save(proj: &mut Project, plugins: &Plugins) -> Result<Vec<String>, String> {
    let mut copy = proj.clone();
    let warnings = store_hosted_inner(&mut copy, plugins, true, |_| true)?;
    *proj = copy;
    Ok(warnings)
}
/// Capture only the hosted Mixer slots that a caller is about to replace.
pub(crate) fn store_mixer_slots(proj: &mut Project, plugins: &Plugins, tracks: &[u16]) -> Result<(), String> {
    store_hosted_inner(proj, plugins, false, |key| fx_of(key).is_some_and(|(track, _)| tracks.contains(&track)))?;
    Ok(())
}

fn store_hosted_inner(proj: &mut Project, plugins: &Plugins, recover: bool, include: impl Fn(usize) -> bool) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    // Containers keep their effects' states in their own slot state.
    crate::container::store_members(proj, plugins);
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(24);
    // A healthy Carla chunk request includes a bridge poll. Bound all remote replies together.
    let remote_deadline = deadline + std::time::Duration::from_millis(160);
    let capture = |key| if recover { plugins.state_for_save(key, deadline, remote_deadline) } else { plugins.state(key) };
    for key in plugins.hosted.range(..crate::plugins::MEMBER_KEY).map(|(&k, _)| k).filter(|&key| include(key)) {
        if plugins.hosted.get(&key).is_some_and(|h|h.ara_saved.is_some()){continue;}
        let d = plugins.descriptor(key).ok_or_else(||format!("Plugin {key} is unavailable; previous saved settings preserved"))?;
        if d.format == Format::Native {
            // The plugin's own state stream is what the file stores for it (spec §1, event 213). An instance that
            // did not give the file's state back byte for byte leaves the file's bytes alone (`sync_native`).
            if plugins.hosted.get(&key).is_some_and(|h| h.keep_file_state) {
                continue;
            }
            let Some(state) = capture(key) else {
                if !recover { return Err(format!("{} could not save its settings", d.name)); }
                warnings.push(format!("{}: previous saved native settings retained", d.name));
                continue;
            };
            if plugins.hosted.get(&key).is_some_and(|h|h.native_import_edited){
                warnings.push(format!("{}: edited native settings saved; the plugin normalizes imported data. Verify its sound on reopening; retain the original imported project for recovery",d.name));
            }
            store_native(proj,key,state);
            continue;
        }
        let explicit_wrapper = fx_of(key).and_then(|(t,k)|proj.mixer.iter().find(|m|m.index==t)?.slots[k as usize].as_ref()).is_some_and(|slot|slot.name==WRAPPER);
        if (!is_wrapped(&d) && !explicit_wrapper) || plays_fl_slot(proj, key, &d) {
            continue;
        }
        if untouched_stand_in(proj, plugins, key, &d) {
            continue;
        }
        let r = if let Some(state) = capture(key) {
            plugin_ref(&d, state)
        } else {
            if !recover { return Err(format!("{} could not save its settings; previous saved settings preserved", d.name)); }
            let previous = match fx_of(key) {
                None => proj.channels.get(key).and_then(wrapped_channel),
                Some((t,k)) => proj.mixer.iter().find(|m|m.index==t)
                    .and_then(|m|m.slots[k as usize].as_ref()).and_then(wrapped_slot),
            };
            let identity = plugin_ref(&d, Vec::new());
            let previous = previous.filter(|r| {
                let same_plugin = if d.format == Format::Clap && !r.id.is_empty() {
                    r.id == identity.id || is_own(&d, r)
                } else if d.format == Format::Clap {
                    substitute_notice(&d, r).is_none()
                } else if d.format == Format::Vst3 {
                    matches_class(&d, r)
                } else {
                    r.name == identity.name && r.id.eq_ignore_ascii_case(&identity.id)
                };
                r.format == identity.format && same_plugin && !r.state.is_empty()
            });
            let location = fx_of(key).map_or_else(|| format!("channel {}",key+1), |(t,k)|format!("mixer insert {t}, slot {}",k+1));
            if let Some(previous) = previous {
                warnings.push(format!("{} ({location}): previous saved settings retained; current changes could not be captured", d.name));
                previous
            } else {
                warnings.push(format!("{} ({location}): current settings could not be captured; the plugin will reopen at its defaults", d.name));
                identity
            }
        };
        match fx_of(key) {
            None => {
                let Some(ch) = proj.channels.get_mut(key).filter(|c| c.kind == ChannelKind::Plugin) else { continue };
                let base = ch.plugin_state.as_deref().filter(|_| ch.plugin.as_deref() == Some(WRAPPER));
                ch.plugin_state = Some(wrapper::encode(base, &r));
                ch.plugin = Some(WRAPPER.into());
            }
            Some((t, k)) => {
                let Some(slot) = proj.mixer.iter_mut().find(|m| m.index == t).and_then(|m| m.slots[usize::from(k)].as_mut()) else { continue };
                let base = (slot.name == WRAPPER).then_some(slot.state.as_slice());
                slot.state = wrapper::encode(base, &r);
                wrapper::set_isolated(&mut slot.state, plugins.hosted[&key].isolated);
                slot.name = WRAPPER.into();
            }
        }
    }
    Ok(warnings)
}

/// Whether the built-in effect `d` hosted under `key` plays a slot that `proj` stores as the FL effect it recreates
/// (`plugins::FL_RECREATIONS`): the slot stays that effect, with the state `App::store_builtin_states` gave it.
fn plays_fl_slot(proj: &Project, key: usize, d: &Descriptor) -> bool {
    let Some((t, k)) = fx_of(key) else { return false };
    let slot = proj.mixer.iter().find(|m| m.index == t).and_then(|m| m.slots[usize::from(k)].as_ref());
    is_builtin(d) && slot.and_then(|s| crate::plugins::recreation_of(&s.name)) == Some(d.name.as_str())
}

/// Whether the instance under `key` (descriptor `d`) is a copy in another format standing in for the wrapped plugin its
/// channel or slot names in `proj`, not edited by the user (`Hosted::stand_in`). Its save would replace the named plugin
/// and its saved settings with the copy, so the wrapper keeps the file's bytes. Playback and automation clips moving the
/// copy's parameters do not count. Once the user edits it (in its window, with the parameter menu, by loading a preset),
/// or once a save has written it (the channel or slot then names the copy itself), it is saved as what is hosted.
fn untouched_stand_in(proj: &Project, plugins: &Plugins, key: usize, d: &Descriptor) -> bool {
    if !plugins.hosted.get(&key).is_some_and(|h| h.stand_in) {
        return false;
    }
    let named = match fx_of(key) {
        None => proj.channels.get(key).and_then(wrapped_channel),
        Some((t, k)) => proj.mixer.iter().find(|m| m.index == t).and_then(|m| m.slots[usize::from(k)].as_ref()).and_then(wrapped_slot),
    };
    named.is_some_and(|r| substitute_notice(d, &r).is_some())
}

/// The file id (event 201) of the plugin channel or filled mixer slot under hosting key `key`.
fn id_of_key(project: &Project, key: usize) -> Option<String> {
    match fx_of(key) {
        None => project.channels.get(key).filter(|c| c.kind == ChannelKind::Plugin).and_then(|c| c.plugin.clone()),
        Some((t, k)) => project.mixer.iter().find(|m| m.index == t)?.slots[usize::from(k)].as_ref().map(|s| s.name.clone()),
    }
}

/// A hosted native plugin's state into its channel (a plugin channel) or mixer slot.
fn store_native(proj: &mut Project, key: usize, state: Vec<u8>) {
    match fx_of(key) {
        None => {
            if let Some(ch) = proj.channels.get_mut(key).filter(|c| c.kind == ChannelKind::Plugin) {
                ch.plugin_state = Some(state);
            }
        }
        Some((t, k)) => {
            if let Some(slot) = proj.mixer.iter_mut().find(|m| m.index == t).and_then(|m| m.slots[usize::from(k)].as_mut()) {
                slot.state = state;
            }
        }
    }
}

/// After a save: the model takes the plugin names and states the file now holds (from the saved copy `saved`).
pub fn adopt_saved(model: &mut Project, saved: &Project) {
    for (c, s) in model.channels.iter_mut().zip(&saved.channels) {
        c.plugin.clone_from(&s.plugin);
        c.plugin_state.clone_from(&s.plugin_state);
    }
    for (m, s) in model.mixer.iter_mut().zip(&saved.mixer) {
        m.slots.clone_from(&s.slots);
    }
}

/// The wrapped plugin a channel holds (`None` for other channels).
pub fn wrapped_channel(ch: &Channel) -> Option<PluginRef> {
    if ch.kind != ChannelKind::Plugin || ch.plugin.as_deref() != Some(WRAPPER) {
        return None;
    }
    wrapper::decode(ch.plugin_state.as_deref()?)
}

/// The wrapped plugin a mixer slot holds.
pub fn wrapped_slot(s: &SlotPlugin) -> Option<PluginRef> {
    (s.name == WRAPPER).then(|| wrapper::decode(&s.state)).flatten()
}

pub(crate) fn slot_identity(slot: &SlotPlugin) -> Option<PluginRef> {
    (slot.name == WRAPPER).then(|| wrapper::identity(&slot.state)).flatten()
}

// A negative port in this linked plugin's wrapper opts back into automatic routing.
// Older projects without an auxiliary input record also use Automatic.
pub(crate) const AUTOMATIC_KEY_PORT: i32 = -1;

/// AQUILA's effects that another track can drive: name and CLAP id.
const KEYED: [(&str, &str); 3] = [(ml_spacer::NAME, ml_spacer::ID), ("ML Gate", "com.aquila.studio.ml-gate"), ("ML Bus Comp", "com.aquila.studio.ml-bus-comp")];

fn is_keyed_id_or_name(id: Option<&str>, name: Option<&str>) -> bool {
    KEYED.iter().any(|(wanted_name, wanted_id)| match id {
        Some(found) => found.strip_prefix("clap:").unwrap_or(found) == *wanted_id,
        None => name == Some(*wanted_name),
    })
}

pub(crate) fn finds_its_key(slot: &SlotPlugin) -> bool {
    if slot.name == crate::container::CONTAINER {
        return crate::container::decode(&slot.state)
            .and_then(|list| list.into_iter().find(|m| !m.instrument))
            .is_some_and(|m| is_keyed_id_or_name(Some(m.uid.as_str()).filter(|u| !u.is_empty()), Some(m.name.as_str())));
    }
    KEYED.iter().any(|(name, id)| slot.name == *name || slot.name == WRAPPER && match wrapper::clap_id(&slot.state) {
        Some(found) => found == *id,
        // Songs saved without a window held no id at first: the name inside says which effect it is.
        None => wrapper::plugin_name(&slot.state).as_deref() == Some(*name),
    })
}

pub(crate) fn key_is_automatic(slot: &SlotPlugin) -> bool {
    if slot.name == crate::container::CONTAINER {
        return finds_its_key(slot)
            && crate::container::sidechain_port(&slot.state).is_none_or(|port| port == AUTOMATIC_KEY_PORT);
    }
    finds_its_key(slot) && (slot.name != WRAPPER ||
        wrapper::input_ports(&slot.state).get(1).is_none_or(|&port| port == AUTOMATIC_KEY_PORT))
}

/// A sole sidechain-only send can be used without making a second Mixer selection.
/// Other sends still count in the bus numbering, but never become automatic keys.
pub(crate) fn automatic_key_input(project: &Project, track: u16) -> usize {
    let sources = crate::mixer::mixer_inputs(project, track);
    let mut keys = sources.iter().enumerate().filter(|&(_, &source)| {
        project.mixer.iter().find(|m| m.index == source).is_some_and(|m|
            m.send_levels.iter().any(|&(target, level)| target == track && level == 0.0))
    });
    match (keys.next(), keys.next()) {
        (Some((index, _)), None) => index + 1,
        _ => 0,
    }
}

pub(crate) fn hosted_input_ports(project: &Project, track: u16, slot: &SlotPlugin) -> Vec<usize> {
    let mut ports: Vec<_> = if slot.name == WRAPPER {
        wrapper::input_ports(&slot.state).into_iter().map(|p| p.max(0) as usize).collect()
    } else if slot.name == crate::container::CONTAINER {
        crate::container::sidechain_port(&slot.state).filter(|&p| p >= 0).map(|p| vec![0, p as usize]).unwrap_or_default()
    } else {
        Vec::new()
    };
    if key_is_automatic(slot) {
        ports.resize(ports.len().max(2), 0);
        ports[1] = automatic_key_input(project, track);
    }
    ports
}

/// Effective main and auxiliary input ports for the mixer slot, counted from 1. Zero uses the insert's own input. A Vocodex
/// slot (played by Lemon Vocoder) feeds its sidechain bus the input its carrier selector names, or else its modulator
/// selector's (spec: plugins/lemon-vocoder.md §1).
pub fn slot_ports(project: &Project, track: usize, slot: usize) -> (usize, usize) {
    let Some(s) = project.mixer.iter().find(|m| usize::from(m.index) == track).and_then(|m| m.slots.get(slot)?.as_ref()) else {
        return (0, 0);
    };
    if s.name.eq_ignore_ascii_case(crate::plugins::VOCODEX_FILE_NAME) {
        let routing = os_engine::effects::vocoder::Settings::from_state(&s.state).unwrap_or_default().routing();
        return (0, routing.key_input());
    }
    if s.name == crate::plugins::EQ_FILE_NAME {
        return (0, os_engine::effects::eq::routed::sidechain_port(&s.state));
    }
    let ports = hosted_input_ports(project, track as u16, s);
    (ports.first().copied().unwrap_or(0), ports.get(1).copied().unwrap_or(0))
}

/// Sets the sidechain port (the first auxiliary input bus) of the hosted plugin in mixer slot `slot` of track `track`:
/// the number of the track's input it listens to, 0 for none. A slot that does not hold a wrapped plugin yet becomes
/// one, as a save makes it. `false` when the slot holds no wrapped plugin (spec: audio/sidechain.md "Hosted plugins'
/// input buses").
pub fn set_slot_sidechain(proj: &mut Project, plugins: &Plugins, track: u16, slot: u8, port: usize) -> bool {
    set_sidechain_selection(proj, plugins, track, slot, Some(port))
}

pub(crate) fn set_sidechain_selection(proj: &mut Project, plugins: &Plugins, track: u16, slot: u8, port: Option<usize>) -> bool {
    let key = crate::plugins::fx_key(track, slot);
    let Some(s) = proj.mixer.iter_mut().find(|m| m.index == track).and_then(|m| m.slots.get_mut(usize::from(slot))?.as_mut()) else {
        return false;
    };
    let spacer = finds_its_key(s);
    if port.is_none() && !spacer {
        return false;
    }
    if s.name == crate::plugins::EQ_FILE_NAME {
        let Some(mut state) = plugins.eq_file_state(key) else { return false };
        os_engine::effects::eq::routed::set_sidechain_port(&mut state, port.unwrap_or_default());
        if !plugins.set_state(key, &lemon_parametric_eq_2::params::plugin_state_from_fl(&state)) {
            return false;
        }
        s.state = state;
        return true;
    }
    if s.name == crate::container::CONTAINER {
        let port = port.map_or(AUTOMATIC_KEY_PORT, |port| i32::try_from(port).unwrap_or(0));
        let Some(state) = crate::container::set_sidechain_port(&s.state, port) else { return false };
        s.state = state;
        return true;
    }
    let base = if s.name != WRAPPER {
        let Some(d) = plugins.descriptor(key).filter(is_wrapped) else { return false };
        let Some(state)=plugins.state(key) else{return false;};
        wrapper::encode(None, &plugin_ref(&d, state))
    } else { s.state.clone() };
    let port = port.map_or(AUTOMATIC_KEY_PORT, |port| i32::try_from(port).unwrap_or(0));
    let state = if spacer {
        wrapper::set_explicit_input_port(&base, 1, port)
    } else {
        wrapper::set_input_port(&base, 1, port)
    };
    let Some(mut state) = state else { return false };
    if let Some((mut plugin, _)) = wrapper::read_reference(&state)
        && crate::plugins::same_uid(&plugin.id, "org.openstudio.lemon-limiter")
    {
        use lemon_limiter::params as limiter;
        if !(0..=i32::from(limiter::SIDECHAIN_MAX)).contains(&port) { return false; }
        let Some(live) = plugins.state(key) else { return false };
        let Some(mut raw) = limiter::fl_from_plugin_state(&live) else { return false };
        let Some(field) = raw.get_mut(limiter::SIDECHAIN_BYTE..limiter::SIDECHAIN_BYTE + 4) else { return false };
        field.copy_from_slice(&port.to_le_bytes());
        plugin.state = limiter::plugin_state_from_fl(&raw);
        if !plugins.set_state(key, &plugin.state) { return false; }
        state = wrapper::encode(Some(&state), &plugin);
    }
    s.name = WRAPPER.into();
    s.state = state;
    true
}

/// Other DAWs see the compatible effect state. The live plugin and the
/// internal project continue to hold the ML-only options.
pub(crate) fn strip_ml_dsp_options(project: &mut Project, warnings: &mut Vec<String>) -> Vec<(u16, usize, SlotPlugin)> {
    let mut restore = Vec::new();
    use lemon_small_fx::{chorus, fast_distortion, soft_clipper, stereo_enhancer, transient_processor};
    for track in &mut project.mixer {
        for (index, slot) in track.slots.iter_mut().enumerate() {
            let Some(slot) = slot else { continue };
            if let Some(hall) = wrapped_slot(slot)
                .filter(|plugin| crate::plugins::same_uid(&plugin.id, "org.openstudio.lemon-reverb"))
                .and_then(|plugin| lemon_reverb::params::fl_from_plugin_state(&plugin.state))
                .filter(|bytes| os_engine::effects::concert_hall::state_base_len(bytes) < bytes.len())
            {
                restore.push((track.index, index, slot.clone()));
                slot.name = "Fruity Reeverb 2".into();
                slot.state = hall[..os_engine::effects::concert_hall::state_base_len(&hall)].to_vec();
                warnings.push(format!("Insert {}, slot {}: Concert Hall settings require an LMN project", track.index, index + 1));
                continue;
            }
            let spec = match slot.name.as_str() {
                "Fruity Chorus" => Some(chorus::SPEC),
                "Fruity Fast Dist" => Some(fast_distortion::SPEC),
                "Fruity Soft Clipper" => Some(soft_clipper::SPEC),
                "Fruity Stereo Enhancer" => Some(stereo_enhancer::SPEC),
                "Transient Processor" => Some(transient_processor::SPEC),
                _ => None,
            };
            let mut length = spec.map_or(slot.state.len(), |spec| lemon_small_fx::params::studio_base_len(spec, &slot.state));
            let tag = match slot.name.as_str() {
                "Fruity Delay 3" => Some(os_engine::effects::delay::CLEAN_ECHO_TAG),
                "Fruity Reeverb 2" => {
                    length = os_engine::effects::concert_hall::state_base_len(&slot.state);
                    None
                }
                "Fruity Limiter" => {length=os_engine::effects::clipper::base_len(&slot.state); None},
                _ => None,
            };
            if let Some(tag) = tag.filter(|tag| slot.state.ends_with(*tag)) {
                length -= tag.len();
            }
            let eq_key = slot.name == crate::plugins::EQ_FILE_NAME
                && os_engine::effects::eq::routed::sidechain_port(&slot.state) != 0;
            if length != slot.state.len() || eq_key {
                restore.push((track.index, index, slot.clone()));
                slot.state.truncate(length);
                if eq_key {
                    os_engine::effects::eq::routed::set_sidechain_port(&mut slot.state, 0);
                }
                warnings.push(format!("Insert {}, slot {}: advanced ML DSP settings require an LMN project", track.index, index + 1));
            }
        }
    }
    restore
}

/// Attaches hosted effects to `e`, each with the input ports its slot is saved with in `project`.
pub fn attach_effects(e: &mut os_engine::Engine, project: &Project, fx: impl IntoIterator<Item = (usize, usize, os_engine::SharedEffect)>) {
    let has_soundtrack = project.arrangement().is_some_and(|arr| arr.timeline.videos.iter().any(|clip| clip.audio));
    let mut video_track = None;
    for (t, s, f) in fx {
        if has_soundtrack && t != 0 && project.mixer.iter().find(|m| usize::from(m.index) == t)
            .filter(|m| m.slots_enabled && m.slot_on.get(s) == Some(&true))
            .and_then(|m| m.slots.get(s)?.as_ref())
            .is_some_and(|slot| {
                slot.name == ml_video_player::NAME
                    // Songs saved without a window held no id at first.
                    || wrapped_slot(slot).is_some_and(|plugin| plugin.id == ml_video_player::ID
                        || plugin.id.is_empty() && plugin.name == ml_video_player::NAME)
            })
        {
            video_track = Some(video_track.map_or(t, |prior: usize| prior.min(t)));
        }
        e.set_effect(t, s, f);
        let (main, aux) = slot_ports(project, t, s);
        e.set_effect_ports(t, s, main, aux);
    }
    e.set_video_audio_track(video_track.unwrap_or(0));
}

/// Route edits can update playback in place, without reattaching hosted effects.
pub(crate) fn refresh_automatic_keys(e: &mut os_engine::Engine, project: &Project) {
    for track in &project.mixer {
        let index = usize::from(track.index);
        for (slot, effect) in track.slots.iter().enumerate() {
            if effect.as_ref().is_some_and(key_is_automatic) {
                let (main, aux) = slot_ports(project, index, slot);
                e.set_effect_ports(index, slot, main, aux);
            }
        }
    }
}

fn same_file(a: &std::path::Path, b: &str) -> bool {
    let b = b.rsplit(['\\', '/']).next().unwrap_or(b);
    a.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(b))
}

/// The plugin of `list` a wrapped plugin names: the same format and class id, else the same file and name, else the
/// same format and name, else the same name (a copy in another format, which does not get the saved state:
/// [`switched_format`]).
pub fn find(list: &[Available], r: &PluginRef) -> Option<usize> {
    find_installed(list, r, &std::collections::HashSet::new())
}

fn load_failure(name: &str, detail: String) -> String {
    if detail.starts_with(&format!("{name} ")) { detail } else { format!("{name} ({detail})") }
}

fn app_requires_substitute_approval(report:&crate::import_report::Report,other:&Option<String>)->bool {report.source.is_some()&&!report.approved&&other.is_some()}

fn same_plugin_name(d: &Descriptor, saved: &str) -> bool {
    d.name == saved || crate::visualizer::matches_legacy_name(d, saved)
        || (is_builtin(d) && d.name == crate::plugins::canonical_name(saved))
}


fn find_installed(list: &[Available], r: &PluginRef, missing: &std::collections::HashSet<String>) -> Option<usize> {
    let format = Format::parse(&r.format);
    if format == Some(Format::AudioUnit) {
        return list.iter().position(|a| a.desc.format == Format::AudioUnit
            && !r.id.is_empty() && a.desc.id.eq_ignore_ascii_case(&r.id) && !missing.contains(&a.desc.uid()));
    }
    let architecture = if r.is_vst2_x86() {
        Some(true)
    } else if format == Some(Format::Vst2) {
        match os_vst2::pe_machine(std::path::Path::new(&r.path)) {
            Some("x86") => Some(true),
            Some("x86_64") => Some(false),
            _ => None,
        }
    } else {
        None
    };
    let available = |a: &Available| a.desc.format != Format::AudioUnit && !missing.contains(&a.desc.uid())
        && !(format == Some(Format::Clap) && a.desc.format == Format::Clap && !r.id.is_empty() &&
            r.id != a.desc.id && !(is_builtin(&a.desc) && crate::plugins::canonical_uid(&r.id) == a.desc.id))
        && architecture.is_none_or(|x86| a.desc.is_vst2_x86() == x86);
    if format == Some(Format::Vst2) && !r.path.is_empty() {
        let original = r.path.replace('\\', "/");
        if let Some(index) = list.iter().position(|a| available(a)
            && a.desc.format == Format::Vst2
            && a.desc.id.eq_ignore_ascii_case(r.class_id())
            && a.desc.path.to_string_lossy().replace('\\', "/").eq_ignore_ascii_case(&original)) {
            return Some(index);
        }
    }
    if let Some((index, _)) = list.iter().enumerate()
        .filter(|(_, a)| available(a) && !r.id.is_empty() && Some(a.desc.format) == format
            && (a.desc.id.eq_ignore_ascii_case(r.class_id()) ||
                (a.desc.format == Format::Clap && is_builtin(&a.desc) && a.desc.id == crate::plugins::canonical_uid(r.class_id()))))
        .min_by_key(|(_, a)| a.desc.is_vst2_x86()) {
        return Some(index);
    }
    if let Some(legacy) = (format == Some(Format::Vst3)).then(|| wrapper::legacy_vst3_id(r.class_id())).flatten() {
        if let Some(index) = list.iter().position(|a| available(a) && a.desc.format == Format::Vst3 && a.desc.id.eq_ignore_ascii_case(&legacy)) {
            return Some(index);
        }
    }
    if let Some(index) = list.iter().position(|a| available(a)
        && !r.path.is_empty() && same_file(&a.desc.path, &r.path) && same_plugin_name(&a.desc, &r.name)) {
        return Some(index);
    }
    for same_format in [true,false]{
        let candidates:Vec<_>=list.iter().enumerate().filter(|(_,a)|same_plugin_name(&a.desc, &r.name)&&available(a)&&(!same_format||Some(a.desc.format)==format)).collect();
        if candidates.len()==1{return Some(candidates[0].0);}
        if candidates.len()>1{return None;} // An ambiguous catalog entry is never an automatic identity match.
    }
    None
}

/// When `d`, found for wrapped plugin `r`, is its copy in another format: what the hint bar says about it ("Kars (VST2
/// as CLAP)"). The saved state is the other format's, which a copy may take without reading it the same way, so the
/// copy starts from its defaults instead. The very file the project names is that plugin, whatever format its
/// extension suggested (spec: flp/events/plugins.md §4).
pub fn switched_format(d: &Descriptor, r: &PluginRef) -> Option<String> {
    let saved = Format::parse(&r.format)?;
    let same = saved == d.format || (!r.path.is_empty() && same_file(&d.path, &r.path));
    (!same).then(|| format!("{} ({} as {})", r.name, format_name(saved), format_name(d.format)))
}

/// AQUILA's own plug-in `d`, under the identifier it had when the song was saved: the same plug-in, whose saved settings are
/// its own to read (HANDOFF §60).
fn is_own(d: &Descriptor, r: &PluginRef) -> bool {
    d.format == Format::Clap && Format::parse(&r.format) == Some(Format::Clap) && !r.id.is_empty() && is_builtin(d)
        && crate::plugins::same_uid(&d.id, r.class_id())
}

fn matches_class(d: &Descriptor, r: &PluginRef) -> bool {
    !r.id.is_empty() && (d.id.eq_ignore_ascii_case(r.class_id()) || is_own(d, r)
        || (d.format == Format::Vst3 && r.format == "vst3"
            && wrapper::legacy_vst3_id(r.class_id()).is_some_and(|id| d.id.eq_ignore_ascii_case(&id))))
}

fn substitute_notice(d:&Descriptor,r:&PluginRef)->Option<String>{
    switched_format(d,r).or_else(||{
        // Stable class IDs outrank vendor display strings, which can change between versions.
        let identity = matches_class(d, r);
        // Older wrappers omit CLAP IDs. Preserve portable file/name identity,
        // including linked Lemon plugins whose installed directory differs from their descriptor.
        let stored_file=r.path.rsplit(['\\','/']).next().unwrap_or("");
        let local=plugin_ref(d,Vec::new());
        let local_file=local.path.rsplit(['\\','/']).next().unwrap_or("");
        let portable_builtin=is_builtin(d)&&Format::parse(&r.format)==Some(d.format)&&same_plugin_name(d, &r.name);
        let file=r.id.is_empty()&&same_plugin_name(d, &r.name)&&(portable_builtin||(!stored_file.is_empty()
            &&(same_file(&d.path,&r.path)||stored_file.eq_ignore_ascii_case(local_file))));
        (!identity&&!file).then(||format!("{} (identity unverified; default preset)",r.name))
    })
}

/// The native plugin of `list` that a project names by its file id (event 201 = the plugin's folder name, which is
/// also the native descriptor's id; spec: plugins/fruity-abi.md "Opened projects"). Case does not count: files
/// store ids such as `Fruity slicer` for the `Fruity Slicer` folder.
pub fn find_native(list: &[Available], file_id: &str) -> Option<usize> {
    list.iter().position(|a| a.desc.format == Format::Native && a.desc.id.eq_ignore_ascii_case(file_id))
}

/// A hint-bar list of plugin names: sorted, each once, at most `max` named.
fn name_list(mut names: Vec<String>, max: usize) -> String {
    names.sort();
    names.dedup();
    let more = names.len().saturating_sub(max);
    let mut s = names.iter().take(max).cloned().collect::<Vec<_>>().join(", ");
    if more > 0 {
        s.push_str(&format!(" and {more} more"));
    }
    s
}

/// What a mixer slot shows: a wrapped plugin's own name, else the slot's label (spec: ui/mixer.md §7).
pub fn slot_title(s: &SlotPlugin) -> String {
    if let Some(title) = crate::ara::link_title(s) { return title; }
    let identity = slot_identity(s);
    if identity.as_ref().is_some_and(crate::visualizer::matches_saved) { return crate::visualizer::LABEL.to_owned(); }
    match identity.map(|r| crate::plugins::canonical_name(&r.name).to_string()).filter(|n| !n.is_empty()) {
        Some(n) => n,
        None => crate::plugins::slot_label(&s.name).to_string(),
    }
}

impl crate::app::App {
    /// Reconsider missing project slots once after the refreshed catalog contains a match.
    pub(crate) fn retry_scanned_wrappers(&mut self) {
        let project = &self.state.session.project;
        self.wrap_failed.retain(|&key| {
            let reference = match fx_of(key) {
                Some((track, slot)) => project.mixer.iter().find(|m| m.index == track)
                    .and_then(|m| m.slots.get(slot as usize)?.as_ref()).and_then(wrapped_slot)
                    .map(|r| (&self.state.session.plugins.effects, r)),
                None => project.channels.get(key).and_then(wrapped_channel).map(|r| (&self.state.session.plugins.available, r)),
            };
            let retry = reference.is_some_and(|(list, r)| find_installed(list, &r, &self.state.session.plugins.missing).is_some());
            if retry { self.missing.wrapped.remove(&key); }
            !retry
        });
    }

    /// Hosts the wrapped plugins of an opened project (spec: flp/events/plugins.md §4): each wrapped channel and slot
    /// whose plugin is found starts from the state the file holds, or from its defaults when only a copy in another
    /// format is found (the hint bar names those; a save keeps the file's wrapper for them until they are changed,
    /// `Hosted::stand_in`). A plugin that is not found keeps its saved data (written back unchanged) until the next scan finds it.
    pub(crate) fn sync_wrapped(&mut self) {
        use crate::plugins::fx_key;
        let mut added = (false, false);
        let (mut missing, mut switched) = (Vec::new(), Vec::new());
        for row in 0..self.state.project.channels.len() {
            if self.state.hosted_rows.contains(&row) || self.wrap_failed.contains(&row)
                || self.state.pending_plugin.is_some_and(|(pending, _)| pending == row)
            {
                continue;
            }
            // A wrapped kit can contain tens of megabytes of samples. Check the
            // budget before parsing it and lend the saved bytes to the host.
            let ch = &self.state.project.channels[row];
            if ch.kind != ChannelKind::Plugin || ch.plugin.as_deref() != Some(WRAPPER) { continue; }
            if self.past_deadline() { break; }
            let session = &mut self.state.session;
            let plugins = &mut session.plugins;
            let Some((r, saved)) = session.project.channels[row].plugin_state.as_deref()
                .and_then(wrapper::read_reference) else { continue };
            let made = find_installed(&plugins.available, &r, &plugins.missing).and_then(|i| {
                let other = substitute_notice(&plugins.available[i].desc, &r);
                if app_requires_substitute_approval(&self.import_report,&other){
                    self.import_report.substitutes.insert(row,other.clone().unwrap());return None;
                }
                let state = other.is_none().then_some(saved);
                Some((other, plugins.create_with(row, i, state)))
            });
            match made {
                Some((other, Ok(_))) => {
                    self.state.hosted_rows.push(row);
                    added.0 = true;
                    // Glides reach a plugin without note tuning as pitch bend over the wrapper's range.
                    if let Some(n) = self.state.project.channels[row].plugin_state.as_deref().and_then(wrapper::bend_range) {
                        self.plugins.set_bend_range(row, n);
                    }
                    if other.is_some() {
                        self.plugins.mark_stand_in(row);
                    }
                    switched.extend(other);
                }
                Some((_, Err(e))) => {
                    self.wrap_failed.push(row);
                    missing.push((row, load_failure(&r.name, e)));
                }
                None => {
                    self.wrap_failed.push(row);
                    missing.push((row, r.name));
                }
            }
        }
        // Keep only locations in the pending list. Creating a hosted effect
        // changes the plugin registry, not the project's mixer or slot order.
        let slots: Vec<_> = self.state.project.mixer.iter().enumerate()
            .flat_map(|(row, m)| m.slots.iter().enumerate().filter_map(move |(k, slot)| {
                let slot = slot.as_ref()?;
                (slot.name == WRAPPER).then_some((row, m.index, k as u8))
            }))
            .filter(|&(_, t, k)| !self.plugins.hosted.contains_key(&fx_key(t, k)) && !self.wrap_failed.contains(&fx_key(t, k)))
            .collect();
        for (row, t, k) in slots {
            if self.past_deadline() { break; }
            let session = &mut self.state.session;
            let plugins = &mut session.plugins;
            let Some(slot) = &session.project.mixer[row].slots[usize::from(k)] else { continue };
            let Some((r, saved)) = wrapper::read_reference(&slot.state) else { continue };
            let made = find_installed(&plugins.effects, &r, &plugins.missing).and_then(|i| {
                let other = substitute_notice(&plugins.effects[i].desc, &r);
                if app_requires_substitute_approval(&self.import_report,&other){self.import_report.substitutes.insert(fx_key(t,k),other.clone().unwrap());return None;}
                let state = other.is_none().then_some(saved);
                let isolated = wrapper::isolated(&slot.state);
                let made=if isolated {
                    plugins.prepare_effect_mode(i,state.filter(|s|!s.is_empty()),true,true).map(|h|{
                        let name=h.name.clone(); plugins.hosted.insert(fx_key(t,k),h); name
                    })
                } else { plugins.create_effect(t,k,i,state) };
                Some((other,made))
            });
            match made {
                Some((other, Ok(_))) => {
                    added.1 = true;
                    if other.is_some() {
                        self.plugins.mark_stand_in(fx_key(t, k));
                    }
                    switched.extend(other);
                }
                Some((_, Err(e))) => {
                    self.wrap_failed.push(fx_key(t, k));
                    missing.push((fx_key(t, k), load_failure(&r.name, e)));
                }
                None => {
                    self.wrap_failed.push(fx_key(t, k));
                    missing.push((fx_key(t, k), r.name));
                }
            }
        }
        if added.0 {
            self.transport.set_instruments(self.plugins.instruments());
        }
        if added.1 {
            self.transport.set_effects(self.plugins.effects());
        }
        let mut parts = Vec::new();
        if !missing.is_empty() {
            self.missing.wrapped.extend(missing.iter().cloned());
            parts.push(format!("Plug-ins that could not load (kept in the project): {}", name_list(self.missing.plugin_names(), 6)));
        }
        if !switched.is_empty() {
            let names = name_list(switched, 4);
            parts.push(format!("Played by an approved substitute, from its default settings (saved as the original until edited): {names}"));
        }
        if !parts.is_empty() {
            self.state.message = Some(parts.join("; "));
        }
        if added.0 || added.1 || !missing.is_empty() {
            self.state.piano.dirty = true;
            self.invalidate();
        }
    }

    /// With the experimental native host on (Settings > Plugins), the native plugins an opened project names are
    /// hosted by the installed plugins themselves (spec: plugins/fruity-abi.md "Opened projects"): see `host_native`.
    pub(crate) fn sync_native(&mut self) {
        crate::arcade::sync(self);
        if os_native::enabled() {
            self.host_native();
        } else if self.state.project.channels.iter().enumerate().any(|(r,c)|
            crate::midi_out_instrument::is(c) && !self.state.hosted_rows.contains(&r) && !self.native_failed.contains(&r)) {
            // ML MIDI Out is bundled in this executable. It shares the native state
            // format, but must reopen even when external native hosting is off.
            self.host_native_inner(true);
        }
    }

    /// Hosts every plugin channel and filled mixer slot that names a native plugin (its file id, event 201) and has
    /// no instance yet, started from the state the file holds (event 213). Channels and slots the built-in Open
    /// plugins play (3x Osc, the parametric EQ, wrapped plugins) are theirs already, so they are left alone. A plugin
    /// still waiting for its first-load check is tried again on a later tick; one that is not installed is reported
    /// once the scan is over and kept in the project; one that does not start is reported and kept too. An instance
    /// that does not give the file's state back byte for byte keeps the file's bytes on a save (`Hosted::keep_file_state`).
    pub(crate) fn host_native(&mut self) {
        self.host_native_inner(false);
    }

    fn host_native_inner(&mut self, midi_only:bool) {
        use crate::plugins::fx_key;
        let scanning = self.sweep.is_some();
        let pending = self.state.pending_plugin.map(|(r, _)| r);
        let mut added = (false, false);
        let (mut hosted, mut kept, mut missing, mut failed) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let rows: Vec<(usize, String)> = (0..self.state.project.channels.len())
            .filter(|&r| !self.state.hosted_rows.contains(&r) && !self.wrap_failed.contains(&r) && !self.native_failed.contains(&r) && Some(r) != pending)
            .filter_map(|r| {
                let ch = &self.state.project.channels[r];
                // Lemon MIDI Out plays MIDI Out channels (`lemon_midi_out`), a container's chain a container's
                // (`container`).
                if crate::lemon_midi_out::is_midi_out(ch) || crate::container::is_container_channel(ch) {
                    return None;
                }
                if midi_only && !crate::midi_out_instrument::is(ch) { return None; }
                let name = ch.plugin.as_deref().filter(|n| ch.kind == ChannelKind::Plugin && !n.is_empty() && *n != WRAPPER && *n != crate::hardware_synth::NAME && *n != ml_arcade::NAME)?;
                Some((r, name.to_string()))
            })
            .collect();
        for (row, name) in rows {
            if self.past_deadline() {
                break;
            }
            let index = if name==crate::midi_out_instrument::NAME {
                self.plugins.available.iter().position(|a| a.desc.format==Format::Native && a.desc.id==name && is_builtin(&a.desc))
            } else {find_native(&self.plugins.available,&name)};
            let Some(i) = index else {
                if !scanning {
                    self.native_failed.push(row);
                    missing.push(name);
                }
                continue;
            };
            if !self.plugins.instrument_ready(i) {
                self.host_more = true;
                continue;
            }
            let state = self.state.project.channels[row].plugin_state.clone();
            match self.plugins.create_with(row, i, state.as_deref().filter(|s| !s.is_empty())) {
                Ok(_) => {
                    self.state.hosted_rows.push(row);
                    added.0 = true;
                    if !self.native_round_trips(row, state.as_deref()) {
                        kept.push(name.clone());
                    }
                    hosted.push(name);
                }
                Err(e) => {
                    self.native_failed.push(row);
                    failed.push(format!("{name} ({e})"));
                }
            }
        }
        let slots: Vec<(u16, u8, String)> = self
            .state
            .project
            .mixer
            .iter()
            .flat_map(|m| m.slots.iter().enumerate().filter_map(move |(k, s)| s.as_ref().map(|s| (m.index, k as u8, s))))
            .filter(|_| !midi_only)
            // Plan only identities: saved states can be tens of megabytes and are copied
            // only when the budget admits this slot and its implementation is ready.
            .filter(|&(t, k, s)| {
                let key = fx_key(t, k);
                !s.name.is_empty() && s.name != WRAPPER && s.name != crate::container::CONTAINER && s.name != crate::ara::MIXER_LINK && !self.plugins.hosted.contains_key(&key) && !self.native_failed.contains(&key)
            })
            .map(|(t, k, s)| (t, k, s.name.clone()))
            .collect();
        for (t, k, name) in slots {
            if self.past_deadline() {
                break;
            }
            let key = fx_key(t, k);
            let Some(i) = find_native(&self.plugins.effects, &name) else {
                if !scanning {
                    self.native_failed.push(key);
                    missing.push(name);
                }
                continue;
            };
            if !self.plugins.effect_ready(i) {
                self.host_more = true;
                continue;
            }
            let Some(state) = self.state.project.mixer.iter().find(|m|m.index==t)
                .and_then(|m|m.slots[usize::from(k)].as_ref()).map(|slot|slot.state.clone()) else { continue };
            match self.plugins.create_effect(t, k, i, (!state.is_empty()).then_some(state.as_slice())) {
                Ok(_) => {
                    added.1 = true;
                    if !self.native_round_trips(key, Some(&state)) {
                        kept.push(name.clone());
                    }
                    hosted.push(name);
                }
                Err(e) => {
                    self.native_failed.push(key);
                    failed.push(format!("{name} ({e})"));
                }
            }
        }
        if added.0 {
            self.transport.set_instruments(self.plugins.instruments());
        }
        if added.1 {
            self.transport.set_effects(self.plugins.effects());
        }
        let mut parts = Vec::new();
        if !hosted.is_empty() {
            parts.push(format!("Hosted {} of the project's native plugins: {}", hosted.len(), name_list(hosted, 6)));
        }
        if !kept.is_empty() {
            parts.push(format!("saving keeps the file's settings for {}", name_list(kept, 6)));
        }
        let formatted_missing: Vec<String> = missing.iter().map(|name| {
            match crate::plugins::included::missing_for_system(name) {
                Some(req) => format!("{name} (requires macOS {req} or later)"),
                None => name.clone(),
            }
        }).collect();
        self.missing.add_plugins(&formatted_missing);
        self.missing.add_plugins(&failed);
        if !formatted_missing.is_empty() {
            parts.push(format!("native plugins not installed (kept in the project): {}", name_list(formatted_missing, 6)));
        }
        if !failed.is_empty() {
            parts.push(format!("native plugins that did not start (kept in the project): {}", name_list(failed, 4)));
        }
        if !parts.is_empty() {
            self.state.message = Some(parts.join("; "));
            self.state.piano.dirty = true;
            self.invalidate();
        }
    }

    /// The hidden preference changed (or the native host with it): the channels and slots a built-in recreation can
    /// play (3x Osc, the parametric EQ) move to the side that should play them now. Each one hosted by the other side
    /// writes its settings into the project as the file's own state, its instance is closed, and the next tick hosts
    /// it again from that state (`sync_osc3` / `sync_effects`, or `host_native`). A row the plugin menus are just
    /// creating is left alone. Returns how many channels and slots were switched.
    pub(crate) fn swap_builtin_overrides(&mut self) -> usize {
        let native = native_first();
        let pending = self.state.pending_plugin.map(|(r, _)| r);
        let swap: Vec<usize> = self
            .plugins
            .hosted
            .keys()
            .copied()
            .filter(|&key| Some(key) != pending && id_of_key(&self.state.project, key).is_some_and(|id| has_recreation(&id)))
            .filter(|&key| {
                let Some(d) = self.plugins.descriptor(key) else { return false };
                // Moving to the real plugins: the recreations go; moving back: the real plugins go.
                if native { is_builtin(&d) } else { d.format == Format::Native }
            })
            .collect();
        // Their settings, as the file stores them, stay in the project.
        self.store_builtin_states();
        for &key in &swap {
            if self.plugins.descriptor(key).is_some_and(|d| d.format == Format::Native) && !self.plugins.hosted[&key].keep_file_state {
                if let Some(state) = self.plugins.state(key) {
                    store_native(&mut self.state.project, key, state);
                }
            }
        }
        for &key in &swap {
            self.plugins.drop_key(key);
            self.state.hosted_rows.retain(|&r| r != key);
        }
        // Either side may try the moved channels and slots again (a recreation that failed before, or a missing
        // native plugin); so may any other channel or slot a recreation plays.
        let all: Vec<usize> = self.wrap_failed.iter().chain(&self.fx_failed).chain(&self.native_failed).copied().filter(|&k| id_of_key(&self.state.project, k).is_some_and(|id| has_recreation(&id))).collect();
        for list in [&mut self.wrap_failed, &mut self.fx_failed, &mut self.native_failed] {
            list.retain(|k| !all.contains(k));
        }
        if !swap.is_empty() {
            self.transport.set_instruments(self.plugins.instruments());
            self.transport.set_effects(self.plugins.effects());
            self.state.piano.dirty = true;
        }
        self.invalidate();
        swap.len()
    }

    /// Whether the native instance under `key`, just started from `file_state`, gives those bytes back as its own
    /// state. If not, the instance is marked so a save keeps the file's bytes (spec: plugins/fruity-abi.md "Saved
    /// state": the instance would lose the file's data otherwise). No file state = the plugin starts at its defaults
    /// and its own state is what the file gets.
    fn native_round_trips(&mut self, key: usize, file_state: Option<&[u8]>) -> bool {
        let Some(file) = file_state.filter(|s| !s.is_empty()) else { return true };
        let same = self.plugins.state(key).is_some_and(|s| s == file);
        if !same {
            if let Some(h) = self.plugins.hosted.get_mut(&key) {
                h.keep_file_state = true;
            }
        }
        same
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::plugins::{fx_key, LEMON_EQ, LEMON_SAMPLER};

    /// A song saved before AQUILA had identifiers of its own holds its plug-ins under an earlier one: each is that very plug-in,
    /// and takes its saved settings (HANDOFF §60).
    #[test]
    fn own_plugins_keep_the_settings_saved_under_their_earlier_ids() {
        let list: Vec<_> = crate::plugins::builtin().into_iter().chain(crate::plugins::builtin_effects()).collect();
        let mut tried = 0;
        for a in &list {
            for before in crate::plugins::uids_before(&a.desc.uid()) {
                assert_eq!(crate::plugins::canonical_uid(&before), a.desc.uid());
                let r = PluginRef { id: before["clap:".len()..].into(), ..plugin_ref(&a.desc, vec![1]) };
                let found = find_installed(&list, &r, &Default::default()).map(|i| &list[i].desc.id);
                assert_eq!(found, Some(&a.desc.id), "{before}");
                assert_eq!(substitute_notice(&a.desc, &r), None, "{before}");
                tried += 1;
            }
        }
        assert!(tried > 200, "{tried}");
    }

    /// ML Gate, ML Bus Comp and ML Spacer find their key by themselves in a song saved without a window too, also in one
    /// from before such songs held the effects' ids. Another maker's effect of the same name does not.
    #[test]
    fn a_song_saved_without_a_window_keeps_its_automatic_keys() {
        for (name, id) in KEYED {
            let effect = crate::plugins::builtin_effects().into_iter().find(|p| p.desc.id == id).unwrap();
            let slot = |r: &PluginRef| SlotPlugin {
                id: os_model::Id::NONE, midi: Default::default(), name: WRAPPER.into(), state: wrapper::encode(None, r),
            };
            let mut saved = os_session::project_plugins::plugin_ref(&effect.desc, Vec::new());
            assert_eq!((saved.name.as_str(), saved.id.as_str()), (name, id));
            assert!(key_is_automatic(&slot(&saved)), "{name}");
            saved.id.clear();
            assert!(key_is_automatic(&slot(&saved)), "{name} in an older song");
            saved.id = "com.example.same-name".into();
            assert!(!finds_its_key(&slot(&saved)), "another {name}");
        }
    }

    #[test]
    fn stock_catalog_brands_current_metadata_and_resolves_legacy_clap_projects() {
        let instruments = crate::plugins::builtin();
        let effects = crate::plugins::builtin_effects();
        // Identifiers are AQUILA's (`plugins::OWN`); the visible names and vendors do not say Lemon Studio.
        for plugin in instruments.iter().chain(&effects) {
            for field in [&plugin.desc.name, &plugin.desc.vendor] {
                let field = field.to_ascii_lowercase();
                assert!(!field.contains("lemon studio") && !field.contains("lemonstudio"), "{field}");
            }
        }

        let missing = std::collections::HashSet::new();
        for (old, current) in [
            ("org.lemonstudio.lemon-chop", "com.aquila.studio.ml-chop"),
            ("org.lemonstudio.lemon-wave", "com.aquila.studio.ml-wave"),
        ] {
            let reference = PluginRef { format: "clap".into(), id: old.into(), ..Default::default() };
            let index = find_installed(&instruments, &reference, &missing).expect(old);
            assert_eq!(instruments[index].desc.id, current);
        }
    }

    #[test]
    fn stock_eq_spectral_band_survives_native_and_flp_save_reopen() {
        use crate::plugins::{EQ_FILE_NAME, fx_key};

        let dir = std::env::temp_dir().join("spectral-eq-recall");
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.plugins.effects = crate::plugins::builtin_effects();
        let audio_path = dir.join("eq-input.wav");
        let input: Vec<f32> = (0..44100).flat_map(|i| {
            let time = f64::from(i) / 44100.;
            let tone = |hz: f64| (std::f64::consts::TAU * hz * time).sin() as f32;
            let sample = 0.35 * tone(4100.) + 0.08 * tone(330.);
            [sample, sample]
        }).collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&audio_path).unwrap(), 44100, &input).unwrap();
        crate::playlist::add_audio_clip_as(&mut app.state, audio_path.to_str().unwrap(), 0, 0, "Add EQ source").unwrap();
        app.state.project.channels.last_mut().unwrap().mixer_track = 1;
        app.state.project.mixer[1].slots_enabled = true;
        app.state.project.mixer[1].slot_on[0] = true;
        let mut state = lemon_parametric_eq_2::params::default_state();
        let mut dynamics = os_engine::effects::eq::dynamic::Config::default();
        dynamics.set(12, -9.);
        dynamics.set(13, -48.);
        dynamics.save(&mut state, false);
        let mut settings = lemon_parametric_eq_2::params::settings_at(&state, 1);
        settings.bands[3].freq = os_engine::effects::eq::freq_pos(4100.);
        app.state.project.mixer[1].slots[0] = Some(SlotPlugin { id: os_model::Id::NONE,
            midi: Default::default(),
            name: EQ_FILE_NAME.into(),
            state: lemon_parametric_eq_2::params::to_fl(&settings, &state),
        });
        app.sync_effects();
        let key = fx_key(1, 0);
        assert!(app.plugins.set_param_named(key, "Band 4 spectral", 1.));
        // The CLAP host flushes queued parameter changes on its next main-thread pass.
        app.plugins.hosted[&key].plugin.lock().unwrap().idle();
        let expected = app.plugins.eq_file_state(key).unwrap();
        let params = |bytes: &[u8]| {
            let state = lemon_parametric_eq_2::params::plugin_state_from_fl(bytes);
            serde_json::from_slice::<serde_json::Value>(&state[8..]).unwrap()["params"].clone()
        };
        let want = params(&expected);
        assert_eq!(want["dynamic43"]["f32"].as_f64(), Some(1.));
        assert!((want["dynamic12"]["f32"].as_f64().unwrap() + 9.).abs() < 0.01);
        assert!((want["dynamic13"]["f32"].as_f64().unwrap() + 48.).abs() < 0.01);
        for extension in ["lmn", "flp"] {
            let file = dir.join(format!("Spectral Band.{extension}"));
            app.save_to(file.clone());
            assert!(file.is_file(), "{:?}", app.state.message);
            let mut reopened = App::new(None);
            reopened.plugins.effects = crate::plugins::builtin_effects();
            reopened.open(file);
            reopened.sync_effects();
            let saved = reopened.state.project.mixer[1].slots[0].as_ref().unwrap();
            assert_eq!(params(&saved.state), want, "{extension}");
            assert_eq!(params(&reopened.plugins.eq_file_state(key).unwrap()), want, "{extension} hosted");
        }
        assert!(app.plugins.set_param_named(key, "Band 4 spectral", 0.));
        app.plugins.hosted[&key].plugin.lock().unwrap().idle();
        app.save_to(dir.join("Regular Band.lmn"));
        assert!(dir.join("Regular Band.lmn").is_file(), "{:?}", app.state.message);
    }

    #[test]
    fn stock_dsp_options_survive_project_save_and_reopen() {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.plugins.effects = crate::plugins::builtin_effects();
        let spec = lemon_small_fx::soft_clipper::SPEC;
        let base = lemon_small_fx::params::default_state(spec);
        let advanced = lemon_small_fx::params::to_fl(spec, &[64, 150, 2, 1, 1], &base);
        let mut delay = os_engine::effects::delay::Settings::default().to_state();
        delay.extend_from_slice(os_engine::effects::delay::CLEAN_ECHO_TAG);
        let mut limiter = lemon_limiter::params::default_state();
        limiter.extend_from_slice(os_engine::effects::dynamics::PEAK_GUARD_TAG);
        let clip_values=[24,-52,43,-14,-7,2];
        os_engine::effects::clipper::store(&mut limiter,true,clip_values);
        for (index, (name, state)) in [
            ("Fruity Soft Clipper", advanced), ("Fruity Delay 3", delay), ("Fruity Limiter", limiter),
            (crate::plugins::EQ_FILE_NAME, lemon_parametric_eq_2::params::default_state()),
        ].into_iter().enumerate() {
            app.state.project.mixer[3].slots[index] = Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: name.into(), state });
        }
        app.sync_effects();
        assert!(set_slot_sidechain(&mut app.state.session.project, &app.state.session.plugins, 3, 3, 2));
        let path = std::env::temp_dir().join(format!("ml-stock-dsp-{}.lmn", std::process::id()));
        app.save_to(path.clone());
        let saved = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap()).unwrap();
        let mut reopened = App::new(None);
        reopened.state.session.project = crate::locked::Locked::new(saved);
        reopened.plugins.effects = crate::plugins::builtin_effects();
        reopened.sync_effects();
        reopened.store_builtin_states();
        let mut project = reopened.state.project.clone();
        let state = |slot: usize| project.mixer[3].slots[slot].as_ref().unwrap().state.as_slice();
        assert_eq!(lemon_small_fx::params::values_of(spec, state(0)), [64, 150, 2, 1, 1]);
        assert!(state(1).ends_with(os_engine::effects::delay::CLEAN_ECHO_TAG));
        assert!(state(2).ends_with(os_engine::effects::dynamics::PEAK_GUARD_TAG));
        assert_eq!(os_engine::effects::clipper::settings(state(2)),Some((true,clip_values)));
        assert_eq!(slot_ports(&project, 3, 3), (0, 2));
        let mut warnings = Vec::new();
        assert_eq!(strip_ml_dsp_options(&mut project, &mut warnings).len(), 4);
        assert_eq!(warnings.len(), 4);
        assert_eq!(slot_ports(&project, 3, 3), (0, 0));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn concert_hall_defaults_for_new_inserts_and_reopens_without_changing_legacy_plate() {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.plugins.effects = crate::plugins::builtin_effects();
        app.plugins.set_rate(48000);
        let slot_index = 0;
        let insert = 1;
        let index = app.plugins.effect_index("ML Reverb").unwrap();
        app.plugins.create_effect(insert, slot_index, index, None).unwrap();
        let key = fx_key(insert, slot_index);
        let mode = |app: &App, key| {
            let param = app.plugins.param_infos(key).into_iter().find(|p| p.name == "Mode").unwrap();
            app.plugins.param_value(key, param.id).unwrap()
        };
        assert_eq!(mode(&app, key), 1.0);
        // The CLAP host exposes continuous controls in normalized units.
        for (name, value) in [("Color", 2.0), ("Mix", 0.35), ("Ducking", 2.0), ("Duck amount", 63.0)] {
            assert!(app.plugins.set_param_named(key, name, value));
        }
        let state = app.plugins.state(key).unwrap();
        let builtin = app.plugins.descriptor(key).unwrap();
        let track = app.state.project.mixer.iter_mut().find(|m| m.index == insert).unwrap();
        track.slots[0] = Some(SlotPlugin { id: os_model::Id::NONE,
            midi: Default::default(),
            name: WRAPPER.into(),
            state: wrapper::encode(None, &plugin_ref(&builtin, state)),
        });
        track.slots[1] = Some(SlotPlugin { id: os_model::Id::NONE,
            midi: Default::default(),
            name: "Fruity Reeverb 2".into(),
            state: lemon_reverb::params::default_state(),
        });
        let path = std::env::temp_dir().join(format!("ml-concert-hall-{}.lmn", std::process::id()));
        app.save_copy(path.clone()).expect("save request").expect("write project");
        let saved = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap()).unwrap();
        let mut reopened = App::new(None);
        *reopened.state.project = saved;
        reopened.plugins.effects = crate::plugins::builtin_effects();
        reopened.plugins.set_rate(48000);
        reopened.sync_wrapped();
        reopened.sync_effects();
        assert_eq!(mode(&reopened, key), 1.0);
        assert_eq!(mode(&reopened, fx_key(insert, 1)), 0.0);
        for (name, expected) in [("Color", 1.0), ("Mix", 0.35), ("Ducking", 1.0), ("Duck amount", 0.63)] {
            let info = reopened.plugins.param_infos(key).into_iter().find(|p| p.name == name).unwrap();
            assert!((reopened.plugins.param_value(key, info.id).unwrap() - expected).abs() < 1e-5, "{name}");
        }
        let mut compat = reopened.state.project.clone();
        let mut warnings = Vec::new();
        let restored = strip_ml_dsp_options(&mut compat, &mut warnings);
        assert_eq!(restored.len(), 1);
        let entry = compat.mixer.iter().find(|m| m.index == insert).unwrap().slots[0].as_ref().unwrap();
        assert_eq!(entry.name, "Fruity Reeverb 2");
        assert!(os_engine::effects::concert_hall::read_state(&entry.state).is_none());
        assert!(warnings[0].contains("Concert Hall"));
        let legacy = [("Decay time".to_string(), 8.0)];
        assert!(reopened.plugins.apply_params(key, &legacy).unwrap().is_empty());
        assert_eq!(mode(&reopened, key), 0.0);
        let _ = std::fs::remove_file(path);
    }

    /// A hosted plugin channel and a mixer slot plugin are saved as wrapped plugins holding their identity and state,
    /// and the reopened project hosts them again with that state; a second save keeps working on the saved file
    /// (spec: flp/events/plugins.md). The built-in Lemon plugins stand in for third-party plugins.
    #[test] fn community_rejected_plugin_state_stays_in_project(){
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());app.plugins.effects=crate::plugins::builtin_effects();
        let index=app.plugins.effect_index(LEMON_EQ).unwrap();let d=app.plugins.effects[index].desc.clone();
        let r=plugin_ref(&d,vec![0xff]);let stored=wrapper::encode(None,&r);
        app.state.project.mixer[1].slots[0]=Some(SlotPlugin{id:os_model::Id::NONE,midi: Default::default(),name:WRAPPER.into(),state:stored.clone()});
        app.sync_wrapped();assert!(!app.plugins.hosted.contains_key(&fx_key(1,0)));
        store_hosted(&mut app.state.session.project,&app.state.session.plugins).unwrap();
        assert_eq!(app.state.project.mixer[1].slots[0].as_ref().unwrap().state,stored);
        assert!(app.state.message.as_deref().is_some_and(|m|m.contains("rejected")),"{:?}",app.state.message);
    }

    /// Run against an installed synth in an isolated profile (headless audio).
    #[test]
    #[ignore]
    fn installed_synth_reopens_with_audio_and_native_editor() {
        crate::transport::headless();
        let path = std::path::PathBuf::from(std::env::var_os("ML_TEST_SYNTH").expect("plug-in path"));
        let format = Format::parse(path.extension().unwrap().to_str().unwrap()).unwrap();
        let found = crate::plugin_db::Found { path, format };
        let cache = crate::plugin_db::sweep(&[found], &Default::default(), crate::plugin_db::Mode::All,
            false, 1, &crate::plugin_scan::scan_here, &|_, _, _| {});
        let project = std::env::temp_dir().join("installed-synth-recall.flp");
        let mut a = App::new(None);
        a.plugins.merge(&cache);
        let desc = a.plugins.available[0].desc.clone();
        let row = crate::app::add_plugin_channel(&mut a.state.project, &desc.name);
        a.plugins.create(row, 0).unwrap();
        a.state.hosted_rows.push(row);
        a.state.project.patterns = vec![os_model::Pattern { number: 1, notes: vec![
            os_model::Note { length: 96, ..os_model::Note::step(row as u16, 0) },
        ], ..Default::default() }];
        a.state.project.arrangements = vec![os_model::Arrangement { number: 1, clips: vec![
            os_model::Clip::new(0, 384, 0, os_model::ClipSource::Pattern(1)),
        ], ..Default::default() }];
        a.save_to(project.clone());
        drop(a);

        let mut reopened = App::new(None);
        reopened.plugins.merge(&cache);
        reopened.open(project.clone());
        reopened.sync_wrapped();
        assert_eq!(reopened.plugins.descriptor(row).unwrap().id, desc.id);
        assert!(reopened.plugins.hosted[&row].plugin.lock().unwrap().has_editor());
        let (_, synth) = reopened.plugins.instruments().into_iter().find(|(r, _)| *r == row).unwrap();
        let mut synth = synth.lock().unwrap();
        synth.note_on(0, 60, 0.85);
        let mut peak = 0.0_f32;
        for _ in 0..32 {
            let (mut l, mut r) = ([0.; 512], [0.; 512]);
            synth.process(48000, &mut l, &mut r);
            peak = l.iter().chain(&r).fold(peak, |p, x| p.max(x.abs()));
        }
        assert!(peak > 0.001, "{} reopened silent", desc.name);
        eprintln!("{} reopened, native editor available, peak {peak}", desc.name);
        if let Some(exe) = std::env::var_os("ML_TEST_APP") {
            let profile = std::env::temp_dir().join(format!("synth-render-{}", std::process::id()));
            std::fs::create_dir_all(&profile).unwrap();
            std::fs::write(profile.join("plugin_cache.json"), serde_json::to_vec(&cache).unwrap()).unwrap();
            let wav = profile.join("reopened.wav");
            let run = std::process::Command::new(exe).arg("--render").arg(&project).arg(&wav)
                .args(["--rate", "48000", "--seconds", "1"]).env("OPENSTUDIO_USER_DIR", &profile)
                .env("GRIDLINE_CONFIG_HOME", &profile).output().unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            let data = std::fs::read(wav).unwrap();
            let start = data.windows(4).position(|w| w == b"data").unwrap() + 8;
            let peak = data[start..].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()).abs()).fold(0., f32::max);
            assert!(peak > 0.001, "cold render silent: {}", String::from_utf8_lossy(&run.stderr));
            eprintln!("Cold project render peak {peak}");
        }
        std::fs::remove_file(project).unwrap();
    }

    /// Optional real-world project recall: use only an isolated profile and a selected installed effect.
    #[test]
    #[ignore = "requires ML_TEST_EFFECT_PATH, ML_TEST_EFFECT_NAME and a disposable profile"]
    fn installed_effect_recalls_edited_parameter_from_project() {
        // The app drops its plug-ins before using the guarded shutdown for Windows
        // modules with broken detach handlers. libtest does not own that shutdown.
        const CHILD: &str = "ML_TEST_EFFECT_RECALL_CHILD";
        const DONE: &str = "Installed effect recall and teardown completed";
        if std::env::var_os(CHILD).is_some() {
            check_installed_effect_recall();
            crate::plugins::sweep_retired();
            assert!(!os_host::guard::tripped(), "plug-in crashed during recall or teardown");
            eprintln!("{DONE}");
            os_host::guard::exit(0);
        }
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "--nocapture",
                "project_plugins::tests::installed_effect_recalls_edited_parameter_from_project"])
            .env(CHILD, "1").output().unwrap();
        let log = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success() && log.contains(DONE), "{}: {log}", result.status);
        eprint!("{log}");
    }

    fn check_installed_effect_recall() {
        crate::transport::headless();
        let path = std::path::PathBuf::from(std::env::var_os("ML_TEST_EFFECT_PATH").unwrap());
        let name = std::env::var("ML_TEST_EFFECT_NAME").unwrap();
        let temp = std::env::temp_dir();
        let session = temp.join(format!("{name}-recall.lmn"));
        let wave = temp.join("recall-signal.wav");
        let audio: Vec<_> = (0..48000).flat_map(|i| {
            let value = (i as f32 * 0.036).sin() * 0.12;
            [value, value]
        }).collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wave).unwrap(), 48000, &audio).unwrap();
        let found = crate::plugin_db::Found { path, format: Format::Vst3 };
        let cache = crate::plugin_db::sweep(&[found], &Default::default(), crate::plugin_db::Mode::All,
            false, 1, &crate::plugin_scan::scan_here, &|_, _, _| {});
        // The unit harness excludes the personal scan database. Supply the actual scan
        // to both hosts, and optionally export it for a separate process to reopen.
        if let Some(dir) = std::env::var_os("ML_TEST_EFFECT_CACHE_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("plugin_cache.json"), serde_json::to_vec(&cache).unwrap()).unwrap();
        }
        let mut a = App::new(None);
        a.plugins.merge(&cache);
        if let Some(base) = std::env::var_os("ML_TEST_EFFECT_BASE_PROJECT") {
            a.open(base.into());
            while a.loading() { a.plugin_tick(); }
            assert!(a.state.path.is_some(), "open stress project");
        } else {
            *a.state.project = crate::app::test_project();
        }
        a.plugins.set_rate(48000);
        let index = a.plugins.effect_index(&name).unwrap();
        let desc = a.plugins.effects[index].desc.clone();
        crate::playlist::add_audio_clip(&mut a.state, wave.to_str().unwrap(), 0, 0).unwrap();
        a.state.project.song_mode = Some(true);
        let track = a.state.project.mixer.iter().find(|m| m.index > 0 && m.slots.iter().all(Option::is_none)).unwrap().index;
        a.state.project.channels.last_mut().unwrap().mixer_track = track;
        let slot = crate::plugin_picker::chains::insert_effect(&mut a, &desc.uid(), track).unwrap();
        let key = fx_key(track, slot);
        let (param, value) = {
            let mut effect = a.plugins.hosted[&key].plugin.lock().unwrap();
            let param = (0..effect.param_count()).filter_map(|i| effect.param_info(i))
                .find(|p| !p.read_only && !p.hidden && p.steps == 0 && !p.bypass).unwrap();
            let default = effect.param_value(param.id).unwrap();
            assert!(effect.set_param(param.id, if default > 0.5 { 0.24 } else { 0.76 }));
            effect.process_fx(48000, &mut [0.1; 512], &mut [0.1; 512]);
            let edited = effect.param_value(param.id).unwrap();
            assert!((edited-default).abs() > 0.1);
            (param, edited)
        };
        a.save_to(session.clone());
        let raw = std::fs::read(&session).unwrap();
        let file = os_flp::FlpFile::parse(&raw).unwrap();
        let project = os_flp::project::load(&file).unwrap();
        let saved = wrapped_slot(project.mixer.iter().find(|m| m.index == track).unwrap().slots[usize::from(slot)].as_ref().unwrap()).unwrap();
        assert_eq!(saved.id, desc.id);
        assert!(!saved.state.is_empty(), "{}", a.state.message.as_deref().unwrap_or(""));
        eprintln!("{} saved {} state bytes, {}={value}", desc.name, saved.state.len(), param.name);
        drop(a);
        let mut b = App::new(None);
        b.plugins.merge(&cache);
        b.open(session.clone());
        b.sync_wrapped();
        let hosted = b.plugins.hosted.get(&key).unwrap_or_else(|| panic!("{}: {:?}",name,b.missing.wrapped.get(&key)));
        let effect = hosted.plugin.lock().unwrap();
        assert_eq!(effect.desc().id, desc.id);
        let actual = effect.param_value(param.id).unwrap();
        assert!((actual-value).abs() < 0.001, "{}: expected {value}, got {actual}",param.name);
        assert_eq!(std::fs::read(session).unwrap(),raw);
    }

    #[test]
    fn hosted_plugins_save_and_reopen() {
        WRAP_BUILTINS.with(|w| w.set(true));
        let path = std::env::temp_dir().join(format!("openstudio-wrapped-{}.flp", std::process::id()));
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.state.file = None;
        a.state.path = None;
        a.plugins.available = crate::plugins::builtin();
        a.plugins.effects = crate::plugins::builtin_effects();
        let row = crate::app::add_plugin_channel(&mut a.state.project, LEMON_SAMPLER);
        let at = a.plugins.index_of(LEMON_SAMPLER).unwrap();
        a.plugins.create(row, at).unwrap();
        a.state.hosted_rows.push(row);
        assert!(a.plugins.load_sample(row, "C:/samples/one.wav"));
        let mut fl = lemon_parametric_eq_2::params::default_state();
        lemon_parametric_eq_2::params::set_field(&mut fl, 1, -600);
        let eq = lemon_parametric_eq_2::params::plugin_state_from_fl(&fl);
        a.state.project.mixer[3].slots[2] = Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: LEMON_EQ.into(), state: Vec::new() });
        let eq_at = a.plugins.effect_index(LEMON_EQ).unwrap();
        a.plugins.create_effect(3, 2, eq_at, Some(&eq)).unwrap();
        a.save_to(path.clone());
        assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved") && !m.contains("not stored")), "{:?}", a.state.message);

        // The file: a wrapped plugin channel and a wrapped slot.
        let file = os_flp::FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap();
        let saved = os_flp::project::load(&file).unwrap();
        let ch = &saved.channels[row];
        assert_eq!((ch.kind, ch.plugin.as_deref()), (ChannelKind::Plugin, Some(WRAPPER)));
        let r = wrapped_channel(ch).unwrap();
        // (A plugin file's extension gives the format: `.clap` / `.vst3`; the stand-in's file is this program.)
        assert_eq!(r.name, LEMON_SAMPLER);
        assert_eq!(std::path::PathBuf::from(&r.path), std::env::current_exe().unwrap());
        assert_eq!(Some(r.state.clone()), a.plugins.state(row));
        let s = wrapped_slot(saved.mixer[3].slots[2].as_ref().unwrap()).unwrap();
        assert_eq!(s.name, LEMON_EQ);
        assert_eq!(slot_title(saved.mixer[3].slots[2].as_ref().unwrap()), LEMON_EQ);
        // The model now holds what the file holds.
        assert_eq!(a.state.project.channels[row].plugin.as_deref(), Some(WRAPPER));

        // Reopened: both plugins are hosted again with their state.
        let mut b = App::new(None);
        b.open(path.clone());
        b.sync_wrapped();
        assert!(b.wrap_failed.contains(&row) && b.wrap_failed.contains(&fx_key(3, 2)));
        b.plugins.available = crate::plugins::builtin();
        b.plugins.effects = crate::plugins::builtin_effects();
        b.apply_scan(crate::plugin_db::Cache::default());
        b.sync_wrapped();
        assert!(b.missing.plugin_names().is_empty());
        assert!(b.state.hosted_rows.contains(&row), "{:?}", b.state.message);
        assert_eq!(b.plugins.sampler_path(row).as_deref(), Some("C:/samples/one.wav"));
        assert_eq!(b.plugins.eq_file_state(fx_key(3, 2)), Some(fl));
        assert_eq!(crate::mixer::slot_name(&b.state, 3, 2).as_deref(), Some(LEMON_EQ));

        // Saved again (onto the opened file): the new state is written into the same wrapper.
        assert!(b.plugins.load_sample(row, "C:/samples/two.wav"));
        b.save_to(path.clone());
        assert!(b.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", b.state.message);
        let again = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap()).unwrap();
        let _ = std::fs::remove_file(&path);
        let r2 = wrapped_channel(&again.channels[row]).unwrap();
        assert_eq!(Some(r2.state), b.plugins.state(row));
        assert_eq!(again.mixer[3].slots[2], saved.mixer[3].slots[2]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn audio_units_scan_host_and_reopen_project() {
        use crate::plugin_db::{Cache, FileScan, Prefs, Status};
        use os_host::audio_unit::REGISTRY_PATH;
        use std::path::Path;

        let folders = crate::plugin_db::search_dirs(&Prefs::default());
        let found = crate::plugin_db::discover(&folders.into_iter()
            .filter(|folder| folder.path == Path::new(REGISTRY_PATH)).collect::<Vec<_>>(), Vec::new());
        assert_eq!(found.len(), 1);
        let scanned = crate::plugin_scan::scan_here(&found[0].path, Format::AudioUnit);
        assert_eq!(scanned.status, Status::Ok);
        let cache = Cache { version: 1, files: vec![FileScan {
            path: REGISTRY_PATH.into(), format: "au".into(), size: 0, modified: 0,
            status: Status::Ok, error: String::new(), plugins: scanned.plugins,
        }] };

        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.file = None;
        app.state.path = None;
        app.plugins.merge(&cache);
        let synth_id = "61756D75646C73206170706C";
        let effect_id = "617566786C7061736170706C";
        let synth = app.plugins.available.iter().position(|a| a.desc.id == synth_id).unwrap();
        let name = app.plugins.available[synth].desc.name.clone();
        let row = crate::app::add_plugin_channel(&mut app.state.project, &name);
        app.plugins.create(row, synth).unwrap();
        app.state.hosted_rows.push(row);

        let effect = app.plugins.effects.iter().position(|a| a.desc.id == effect_id).unwrap();
        let title = app.plugins.effects[effect].desc.name.clone();
        app.state.project.mixer[1].slots[0] = Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: title, state: Vec::new() });
        app.plugins.create_effect(1, 0, effect, None).unwrap();
        let key = fx_key(1, 0);
        let cutoff = {
            let plugin = app.plugins.hosted[&key].plugin.lock().unwrap();
            (0..plugin.param_count()).find_map(|i| plugin.param_info(i)
                .filter(|p| p.automatable && p.name.to_ascii_lowercase().contains("cutoff"))).unwrap().id
        };
        assert!(app.plugins.hosted[&key].plugin.lock().unwrap().set_param(cutoff, 0.31));
        let path = std::env::temp_dir().join(format!("ml-au-roundtrip-{}.lmn", std::process::id()));
        app.save_to(path.clone());
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let saved = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
        assert_eq!(wrapped_channel(&saved.channels[row]).unwrap().id, synth_id);
        assert_eq!(wrapped_slot(saved.mixer[1].slots[0].as_ref().unwrap()).unwrap().id, effect_id);

        let mut reopened = App::new(None);
        reopened.state.session.project = crate::locked::Locked::new(saved);
        reopened.plugins.merge(&cache);
        reopened.sync_wrapped();
        assert_eq!(reopened.plugins.descriptor(row).unwrap().format, Format::AudioUnit);
        let value = reopened.plugins.hosted[&key].plugin.lock().unwrap().param_value(cutoff).unwrap();
        assert!((value - 0.31).abs() < 0.001);
    }

    /// Every Lemon effect is compiled in: `FILE_MAPPED`, then `LINKED_EFFECTS` in that order, each an effect from this program.
    #[test]
    fn every_lemon_effect_is_built_in() {
        let fx = crate::plugins::builtin_effects();
        let names: Vec<&str> = fx.iter().map(|a| a.desc.name.as_str()).collect();
        let want: Vec<&str> = crate::plugins::FILE_MAPPED.into_iter()
            .chain(crate::plugins::LINKED_EFFECTS)
            .chain(["TIME-12", crate::ml_patch::core::NAME])
            .collect();
        assert_eq!(names, want);
        for a in &fx {
            assert!(is_builtin(&a.desc), "{}", a.desc.name);
            assert_eq!(a.desc.kind, os_host::Kind::Effect, "{}", a.desc.name);
        }
    }

    /// Lemon Studio's other effects are compiled in like the EQ but have no file plugin of their own to be saved as: a
    /// slot hosting one is saved wrapped with its state, and the reopened project hosts the built-in copy again with
    /// that state (Tesla's is its sample: its parameters are only its transport; Lemon Drop's is its display state).
    #[test]
    fn linked_effects_hall_visibility_keeps_host_available(){
        let mut a=App::new(None);a.plugins.effects=crate::plugins::builtin_effects();
        let index=a.plugins.effect_index("ML Hall").expect("stock effect registered");
        crate::settings_file::set_flag("visible_plugin-hall",true);a.state.plugdb.rebuild(&a.state.session.plugins);
        assert!(a.state.plugdb.lists.fx.iter().any(|e|e.name=="ML Hall"));
        crate::settings_file::set_flag("visible_plugin-hall",false);a.state.plugdb.rebuild(&a.state.session.plugins);
        assert!(!a.state.plugdb.lists.fx.iter().any(|e|e.name=="ML Hall"));
        assert_eq!(a.plugins.effect_index("ML Hall"),Some(index));
        a.plugins.create_effect(1,0,index,None).unwrap();
        assert!(a.plugins.state(fx_key(1,0)).is_some());
        crate::settings_file::set_flag("visible_plugin-hall",true);a.state.plugdb.rebuild(&a.state.session.plugins);
        assert!(a.state.plugdb.lists.fx.iter().any(|e|e.name=="ML Hall"));
    }

    #[test]
    fn linked_effects_tape_visibility_keeps_host_available(){
        let mut a=App::new(None);a.plugins.effects=crate::plugins::builtin_effects();
        let index=a.plugins.effect_index("ML Tape").expect("stock effect registered");
        crate::settings_file::set_flag("visible_plugin-tape",true);a.state.plugdb.rebuild(&a.state.session.plugins);
        assert!(a.state.plugdb.lists.fx.iter().any(|e|e.name=="ML Tape"));
        crate::settings_file::set_flag("visible_plugin-tape",false);a.state.plugdb.rebuild(&a.state.session.plugins);
        assert!(!a.state.plugdb.lists.fx.iter().any(|e|e.name=="ML Tape"));
        assert_eq!(a.plugins.effect_index("ML Tape"),Some(index));
        a.plugins.create_effect(1,0,index,None).unwrap();
        assert!(a.plugins.state(fx_key(1,0)).is_some());
        crate::settings_file::set_flag("visible_plugin-tape",true);a.state.plugdb.rebuild(&a.state.session.plugins);
        assert!(a.state.plugdb.lists.fx.iter().any(|e|e.name=="ML Tape"));
    }

    #[test]
    fn ml_renames_restore_legacy_wrappers_without_substitution() {
        let mut plugins=Plugins::default();
        plugins.available=crate::plugins::builtin();
        plugins.effects=crate::plugins::builtin_effects();
        for (old,now) in crate::plugins::OLD_NAMES {
            for list in [&plugins.available,&plugins.effects] {
                let Some(index)=list.iter().position(|a|a.desc.name==now) else {continue};
                let d=&list[index].desc;
                assert_eq!(crate::plugins::canonical_name(old),now);
                let mut r=plugin_ref(d,vec![1,2,3]);
                r.id.clear();r.name=old.into();r.path=format!("C:/Old plugins/{old}.clap");
                assert_eq!(find(list,&r),Some(index),"{old}");
                assert!(substitute_notice(d,&r).is_none(),"{old}");
                assert_eq!(crate::plugins::slot_label(old),now);
            }
        }
        let index=plugins.effect_index("ML Reverb").unwrap();
        plugins.create_effect(3,0,index,None).unwrap();
        let key=fx_key(3,0);
        let p=plugins.param_infos(key).into_iter().find(|p|!p.read_only&&!p.bypass).unwrap();
        plugins.set_param_named(key,&p.name,p.min+0.37*(p.max-p.min));
        plugins.hosted[&key].plugin.lock().unwrap().idle();
        let value=plugins.param_value(key,p.id).unwrap();
        let mut r=plugin_ref(&plugins.descriptor(key).unwrap(),plugins.state(key).unwrap());
        r.id.clear();r.name="Lemon Reverb".into();r.path="C:/Previous/Lemon Reverb.clap".into();
        let mut restored=Plugins::default();restored.effects=crate::plugins::builtin_effects();
        let found=find(&restored.effects,&r).unwrap();
        assert!(substitute_notice(&restored.effects[found].desc,&r).is_none());
        restored.create_effect(3,0,found,Some(&r.state)).unwrap();
        assert!((restored.param_value(key,p.id).unwrap()-value).abs()<1e-5);
    }

    #[test]
    fn linked_effects_save_wrapped_and_reopen() {
        use crate::plugins::LINKED_EFFECTS;
        let path = std::env::temp_dir().join(format!("openstudio-linked-fx-{}.lmn", std::process::id()));
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.state.file = None;
        a.state.path = None;
        a.plugins.effects = crate::plugins::builtin_effects();
        // Ten slots a track: track 3, then 4.
        let at = |k: usize| (3 + (k / 10) as u16, (k % 10) as u8);
        let key = |k: usize| fx_key(at(k).0, at(k).1);
        let tesla_frames = 4410;
        let tesla_state = tesla::state::plugin_state(&tesla::state::Saved {
            sample: tesla::sample::Sample::from_channels(44100, vec![vec![0.5; tesla_frames]], tesla::sample::Format::Int16),
            ..Default::default()
        });
        let tesla_frames_of = |st: Option<Vec<u8>>| st.and_then(|b| tesla::state::from_plugin_state(&b)).map(|s| s.sample.frames());
        // Lemon Drop's settings are its saved state (its one parameter is the display's hold switch).
        let drop_state = lemon_drop::plugin_state_from_fl(&lemon_drop::state::State { gain: 42, ..Default::default() }.to_bytes());
        let drop_gain_of = |st: Option<Vec<u8>>| st.and_then(|b| lemon_drop::fl_from_plugin_state(&b)).map(|f| lemon_drop::state_of(&f).gain);
        let mut set = Vec::new();
        for (k, name) in LINKED_EFFECTS.iter().enumerate() {
            let (t, slot) = at(k);
            a.state.project.mixer[usize::from(t)].slots[usize::from(slot)] = Some(crate::plugins::new_slot(name));
            let tesla = *name == crate::plugins::TESLA;
            let drop = *name == crate::plugins::LEMON_DROP;
            let start = if tesla { Some(tesla_state.as_slice()) } else if drop { Some(drop_state.as_slice()) } else { None };
            let at = a.plugins.effect_index(name).unwrap();
            a.plugins.create_effect(t, slot, at, start).unwrap();
            if tesla {
                assert_eq!(tesla_frames_of(a.plugins.state(key(k))), Some(tesla_frames));
                set.push(None);
                continue;
            }
            if drop {
                assert_eq!(drop_gain_of(a.plugins.state(key(k))), Some(42));
                set.push(None);
                continue;
            }
            // One setting away from its default. A stepped one can round the value back to its default: then the next is
            // tried. An editor-only effect or a meter has none, but still has to reopen as the same hosted instance.
            let mut moved = None;
            for p in a.plugins.param_infos(key(k)).into_iter().filter(|p| !p.read_only && !p.bypass) {
                let n = if (p.default - 0.3).abs() > 0.1 { 0.3 } else { 0.8 };
                if !a.plugins.set_param_named(key(k), &p.name, p.min + n * (p.max - p.min)) {
                    continue;
                }
                // The edit reaches the plugin at its next idle (the app idles its plugins every tick).
                a.plugins.hosted[&key(k)].plugin.lock().unwrap().idle();
                let v = a.plugins.param_value(key(k), p.id).unwrap();
                if v != p.default {
                    moved = Some((p.id, v));
                    break;
                }
            }
            set.push(moved);
        }
        a.save_to(path.clone());
        assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved") && !m.contains("not stored")), "{:?}", a.state.message);

        let saved = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap()).unwrap();
        // Native projects retain every wrapper. FLP exports substitute the
        // compatible reverb state for the ML-only Concert Hall controls.
        let flp = path.with_extension("flp");
        a.save_to(flp.clone());
        let compat = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&flp).unwrap()).unwrap()).unwrap();
        std::fs::remove_file(flp).unwrap();
        for (k, name) in LINKED_EFFECTS.iter().enumerate() {
            let (t, slot) = at(k);
            let exported = compat.mixer[usize::from(t)].slots[usize::from(slot)].as_ref().unwrap();
            if *name == "ML Reverb" {
                assert_eq!(exported.name, "Fruity Reeverb 2");
                assert!(os_engine::effects::concert_hall::read_state(&exported.state).is_none());
            } else {
                assert_eq!(slot_identity(exported).unwrap().name, *name);
            }
            let r = wrapped_slot(saved.mixer[usize::from(t)].slots[usize::from(slot)].as_ref().unwrap()).unwrap_or_else(|| panic!("{name} wrapped"));
            assert_eq!((Format::parse(&r.format), r.name.as_str()), (Some(Format::Clap), *name));
            assert!(r.path.ends_with(&format!("{name}.clap")), "{}", r.path);
        }

        let mut b = App::new(None);
        b.plugins.available = crate::plugins::builtin();
        b.plugins.effects = crate::plugins::builtin_effects();
        b.open(path.clone());
        b.sync_wrapped();
        let _ = std::fs::remove_file(&path);
        for (k, name) in LINKED_EFFECTS.iter().enumerate() {
            assert_eq!(crate::mixer::slot_name(&b.state, at(k).0, at(k).1).as_deref(), Some(*name));
            assert!(b.plugins.descriptor(key(k)).is_some_and(|d| is_builtin(&d)), "{name} hosted, built in");
            if *name == crate::plugins::TESLA {
                assert_eq!(tesla_frames_of(b.plugins.state(key(k))), Some(tesla_frames), "Tesla kept its sample");
                continue;
            }
            if *name == crate::plugins::LEMON_DROP {
                assert_eq!(drop_gain_of(b.plugins.state(key(k))), Some(42), "Lemon Drop kept its state");
                continue;
            }
            if let Some((id, value)) = set[k] {
                assert_eq!(b.plugins.param_value(key(k), id), Some(value), "{name} kept its setting");
            }
        }
    }

    /// The built-in instruments a project has no FL plugin for, a new one too. (ML Plasma has tests of its own.)
    fn linked() -> Vec<String> {
        let apart = [LEMON_SAMPLER, crate::osc3::LEMON_TRIO, crate::citrus::CITRUS, crate::smith::SMITH, crate::slicer::LEMON_SLICER, crate::drums::LEMON_DRUMS, crate::soundfont::LEMON_SOUNDFONT, "ML Plasma"];
        let builtin = crate::plugins::builtin().into_iter().map(|a| a.desc);
        let names: Vec<String> = builtin.filter(|d| d.format == Format::Clap && !apart.contains(&d.name.as_str())).map(|d| d.name).collect();
        assert!(crate::plugins::LINKED_INSTRUMENTS.iter().all(|n| names.iter().any(|m| m == n)));
        names
    }

    /// A session without a window (`--serve`), as a client finds it.
    fn served() -> crate::session::Session {
        let transport = os_session::transport::Transport::new(None);
        let mut s = crate::session::Session::new(crate::app::test_project(), transport, crate::settings_file::store());
        s.plugins = Plugins::builtins();
        s
    }

    fn open_served(path: &std::path::Path) -> crate::session::Session {
        let mut s = served();
        crate::project_io::open_headless(&mut s, path).unwrap();
        serve(&mut s);
        s
    }

    /// Its ticks, until what it opened is loaded.
    fn serve(s: &mut crate::session::Session) {
        for _ in 0..2000 {
            crate::control::server::serve_tick(s);
            if s.loading.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the song is still loading");
    }

    /// What a client of the session is answered.
    fn ask(s: &mut crate::session::Session, method: &str, params: serde_json::Value) -> serde_json::Value {
        use crate::control::{rpc, Level};
        let mut client = rpc::Client { name: "Test".into(), level: Level::Edit, saves: true, token: None };
        let line = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let answer = rpc::rpc_line_in(s, &mut client, &line, 0, &mut rpc::Asks::default()).unwrap();
        let mut answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert!(answer.get("error").is_none(), "{method}: {answer}");
        answer["result"].take()
    }

    fn open_in_a_window(path: &std::path::Path) -> App {
        let mut a = App::new(None);
        a.plugins = Plugins::builtins();
        a.open(path.to_path_buf());
        a.sync_wrapped();
        a
    }

    /// Turns one knob of each instrument from `row` on to `v`: which, and where it then stands.
    fn turn_knobs(plugins: &Plugins, row: usize, v: f64) -> Vec<Option<(u32, f64)>> {
        let turn = |(k, name): (usize, String)| {
            let knob = plugins.param_infos(row + k).into_iter().filter(|p| !p.read_only && !p.bypass).find_map(|p| {
                let mut plugin = plugins.hosted[&(row + k)].plugin.lock().unwrap();
                let before = plugin.param_value(p.id)?;
                plugin.set_param(p.id, v);
                // The edit reaches the plugin at its next idle (the app idles its plugins every tick).
                plugin.idle();
                let now = plugin.param_value(p.id)?;
                (now != before && (now - v).abs() < 0.1).then_some((p.id, now))
            });
            assert!(knob.is_some() || !crate::plugins::LINKED_INSTRUMENTS.contains(&name.as_str()), "{name} has a knob to turn");
            knob
        };
        linked().into_iter().enumerate().map(turn).collect()
    }

    fn assert_kept(plugins: &Plugins, row: usize, knobs: &[Option<(u32, f64)>], how: &str) {
        for (k, (name, knob)) in linked().iter().zip(knobs).enumerate() {
            let d = plugins.descriptor(row + k).unwrap_or_else(|| panic!("{name} is hosted {how}"));
            assert_eq!(d.name, *name);
            if let Some((id, value)) = *knob {
                let now = plugins.param_value(row + k, id).unwrap();
                assert!((now - value).abs() < 1e-4, "{name} kept its knob {how}: {now}, not {value}");
            }
        }
    }

    /// The instruments a project has no FL plugin for come back hosted, with a knob as it was left, whoever saves and
    /// opens the song: the window or a session without one (`--serve`).
    #[test]
    fn linked_instruments_save_wrapped_and_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let by = crate::control::By::Client("Test".into());

        // Added over the socket and saved without a window: the file names each and holds its settings.
        let mut made = served();
        let row = made.project.channels.len();
        for name in linked() {
            let add = serde_json::from_value(serde_json::json!({"op": "add_channel", "plugin": name})).unwrap();
            crate::control::apply_in(&mut made, &by, None, vec![add]).unwrap();
        }
        serve(&mut made);
        let knobs = turn_knobs(&made.plugins, row, 0.3);
        let song = dir.path().join("Served.lmn");
        crate::project_io::save(&mut made, &song).0.unwrap();
        let (_, saved, _) = crate::project_io::read(&song).unwrap();
        for (ch, name) in saved.channels[row..].iter().zip(linked()) {
            let r = wrapped_channel(ch).unwrap_or_else(|| panic!("{name} is saved wrapped, not as {:?}", ch.plugin));
            assert_eq!((&r.name, r.state.is_empty()), (&name, false));
        }
        assert_kept(&open_served(&song).plugins, row, &knobs, "without a window");

        // Opened in the window, turned further and saved there.
        let mut window = open_in_a_window(&song);
        assert_kept(&window.plugins, row, &knobs, "in the window");
        let knobs = turn_knobs(&window.plugins, row, 0.8);
        let song = dir.path().join("Window.lmn");
        window.save_to(song.clone());
        assert!(window.state.message.as_deref().is_some_and(|m| m.starts_with("Saved") && !m.contains("not stored")), "{:?}", window.state.message);

        // And turned once more without one: the file takes what was changed, not what it held.
        let mut again = open_served(&song);
        assert_kept(&again.plugins, row, &knobs, "from the window's file");
        let knobs = turn_knobs(&again.plugins, row, 0.5);
        crate::project_io::save(&mut again, &song).0.unwrap();
        assert_kept(&open_served(&song).plugins, row, &knobs, "after another save");
    }

    /// A plugin that does not give its settings costs no other its own in a save without a window. The answer names it; it
    /// keeps what the file held for it, whoever wrote that file, or opens at its starting sound if that was nothing.
    #[test]
    fn a_plugin_that_refuses_its_settings_costs_no_other_its_own() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("Song.lmn");
        let save = |s: &mut crate::session::Session| ask(s, "save", json!({"path": song}))["message"].as_str().unwrap().to_string();
        let read = || crate::project_io::read(&song).unwrap().1;
        let only = |said: &str, what: &str, names: &[&str]| {
            let named: Vec<String> = linked().into_iter().chain(["ML Tape".to_string()]).filter(|n| said.contains(n.as_str())).collect();
            assert!(said.starts_with("Saved") && said.contains(what) && named == names, "{said}");
        };

        let mut made = served();
        let row = made.project.channels.len();
        for name in linked() {
            ask(&mut made, "apply", json!({"command": {"op": "add_channel", "plugin": name}}));
        }
        let track = made.project.mixer[1].id.0;
        ask(&mut made, "apply", json!({"command": {"op": "add_effect", "track": track, "plugin": "ML Tape"}}));
        serve(&mut made);
        let keys = linked().iter().position(|n| n == "ML Keys").unwrap();
        let tape = fx_key(made.project.mixer[1].index, 0);
        let saved_tape = |p: &Project| wrapped_slot(p.mixer[1].slots[0].as_ref().unwrap()).unwrap().state;

        // Refused by one never saved before: it opens at its starting sound, the others as they were left.
        let start = made.plugins.param_infos(row + keys).into_iter().map(|p| (p.id, made.plugins.param_value(row + keys, p.id).unwrap()));
        let start: std::collections::BTreeMap<u32, f64> = start.collect();
        let first = turn_knobs(&made.plugins, row, 0.3);
        made.plugins.state_fail.insert(row + keys);
        only(&save(&mut made), "defaults", &["ML Keys"]);
        let mut kept = first.clone();
        kept[keys] = first[keys].map(|(id, _)| (id, start[&id]));
        assert_kept(&open_served(&song).plugins, row, &kept, "beside one that refused");
        assert_eq!(Some(saved_tape(&read())), made.plugins.state(tape), "an effect's too");

        // Given again: saved whole.
        made.plugins.state_fail.clear();
        only(&save(&mut made), "Song.lmn", &[]);
        assert_kept(&open_served(&song).plugins, row, &first, "once it gave them again");

        // Refused again, by the effect too: both keep what the file held.
        let before = read();
        let second = turn_knobs(&made.plugins, row, 0.8);
        made.plugins.state_fail.extend([row + keys, tape]);
        only(&save(&mut made), "previous saved settings retained", &["ML Keys", "ML Tape"]);
        let mut kept = second.clone();
        kept[keys] = first[keys];
        assert_kept(&open_served(&song).plugins, row, &kept, "beside two that refused");
        assert_eq!(read().mixer[1].slots[0], before.mixer[1].slots[0]);

        // And what the window saved, which names each plugin by its id too.
        let mut window = open_in_a_window(&song);
        let third = turn_knobs(&window.plugins, row, 0.5);
        window.save_to(song.clone());
        let before = read();
        let mut again = open_served(&song);
        let fourth = turn_knobs(&again.plugins, row, 0.2);
        again.plugins.state_fail.extend([row + keys, tape]);
        only(&save(&mut again), "previous saved settings retained", &["ML Keys", "ML Tape"]);
        let mut kept = fourth.clone();
        kept[keys] = third[keys];
        assert_kept(&open_served(&song).plugins, row, &kept, "after the window's save");
        assert_eq!(read().channels[row + keys].plugin_state, before.channels[row + keys].plugin_state);
        assert_eq!(read().mixer[1].slots[0], before.mixer[1].slots[0]);
    }

    /// AQUILA's own plugins in FL's native format (ML MIDI Out, ML Arcade, ML Patch) play again as they were left when a
    /// song opens without a window, with FL Studio's native plugins switched off.
    #[test]
    fn own_native_plugins_play_again_without_a_window() {
        use serde_json::json;
        assert!(!os_native::enabled());
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("Song.lmn");

        // A stand-in for one of the synths ML Arcade plays, which come with a release.
        let synth = &ml_arcade::catalogue()[0];
        let mut stand_in = native_stand_in(&synth.upstream_name, os_host::Kind::Instrument, true);
        stand_in.desc = Descriptor { format: Format::Vst3, id: synth.vst3_component().unwrap().into(), vendor: "swtdr34mz".into(), ..stand_in.desc };
        stand_in.lib = std::sync::Arc::new(NativeStandInLib(stand_in.desc.clone(), true));
        let patch = ml_arcade::Patch { synth_id: synth.id.clone(), child_uid: stand_in.desc.uid(), state: vec![4, 2] }.write().unwrap();
        let playing = |plugins: &Plugins, row: usize| {
            let status = plugins.hosted[&row].plugin.lock().unwrap().host_extension().unwrap();
            status.downcast::<ml_arcade::instrument::Status>().unwrap().playing
        };

        let mut made = served();
        made.plugins.available.push(stand_in.clone());
        serve(&mut made);
        let row = made.project.channels.len();
        let track = made.project.mixer[1].id.0;
        let added = ask(&mut made, "apply", json!({"commands": [
            {"op": "add_channel", "plugin": "ML MIDI Out"},
            {"op": "add_channel", "plugin": "ML Arcade"},
            {"op": "add_effect", "track": track, "plugin": "ML Patch"},
        ]}));
        serve(&mut made);
        let (midi, arcade, rack) = (&added["results"][0]["channel"], &added["results"][1]["channel"], &added["results"][2]["slot"]);
        ask(&mut made, "apply", json!({"commands": [
            {"op": "set_param", "owner": midi, "param": 0, "value": 5.0 / 15.0},
            {"op": "set_plugin_state", "owner": arcade, "state": patch},
            {"op": "set_param", "owner": rack, "param": 0, "value": 0.3},
        ]}));
        serve(&mut made);
        ask(&mut made, "save", json!({"path": song}));

        let fx = fx_key(made.project.mixer[1].index, 0);
        let check = |plugins: &Plugins, channel: f64, how: &str| {
            for (key, name) in [(row, "ML MIDI Out"), (row + 1, "ML Arcade"), (fx, "ML Patch")] {
                assert_eq!(plugins.descriptor(key).map(|d| d.name).as_deref(), Some(name), "hosted {how}");
            }
            assert_eq!((plugins.param_value(row, 0), plugins.param_value(fx, 0)), (Some(channel / 15.0), Some(0.3)), "{how}");
            assert_eq!(plugins.state(row + 1).as_ref(), Some(&patch), "{how}");
            assert!(playing(plugins, row + 1), "ML Arcade's synth plays {how}");
        };
        let open = |s: &mut crate::session::Session| {
            s.plugins.available.push(stand_in.clone());
            crate::project_io::open_headless(s, &song).unwrap();
        };
        let mut again = served();
        open(&mut again);
        serve(&mut again);
        check(&again.plugins, 5.0, "without a window");
        assert!(!crate::project_io::unsaved(&again, &os_session::lemon_state::Looks::none()), "opening it is no change to save");
        let (channels, slot) = (&again.project.channels, again.project.mixer[1].slots[0].as_ref().unwrap());
        for (owner, name) in [(channels[row].id, "ML MIDI Out"), (channels[row + 1].id, "ML Arcade"), (slot.id, "ML Patch")] {
            assert_eq!(ask(&mut again, "params", json!({"owner": owner.0}))["plugin"], name);
        }

        // Changed there and saved again, it opens the same in the window.
        let midi = again.project.channels[row].id.0;
        ask(&mut again, "apply", json!({"command": {"op": "set_param", "owner": midi, "param": 0, "value": 9.0 / 15.0}}));
        serve(&mut again);
        ask(&mut again, "save", json!({"path": song}));
        let mut window = App::new(None);
        window.plugins = Plugins::builtins();
        window.plugins.available.push(stand_in.clone());
        window.open(song.clone());
        window.sync_effects();
        window.sync_native();
        check(&window.plugins, 9.0, "in the window");

        // With FL Studio's native plugins on they are hosted beside those, not looked for among them.
        let mut native = served();
        open(&mut native);
        os_session::project_plugins::host_native(&mut native, false, false);
        check(&native.plugins, 9.0, "with native plugins on");
        assert!(native.plugins.native_failed.is_empty());
    }

    /// `state` names every plugin as `plugins` lists it, so a client can give the name back to `add_channel` and
    /// `add_effect`: before a save, which puts most of them in the wrapper, after it, and in the song opened again, whoever
    /// saved it. (ML Sampler's channels are samplers, without a plugin.)
    #[test]
    fn state_names_every_plugin_as_commands_take_it_in_a_saved_song() {
        use serde_json::{json, Value};
        let dir = tempfile::tempdir().unwrap();
        let [by_session, by_window] = ["Session.lmn", "Window.lmn"].map(|name| dir.path().join(name));

        let mut made = served();
        serve(&mut made);
        let listed = ask(&mut made, "plugins", Value::Null);
        let names = |list: &str| serde_json::from_value::<Vec<String>>(listed[list].clone()).unwrap();
        let (mut instruments, effects) = (names("instruments"), names("effects"));
        instruments.retain(|name| name != LEMON_SAMPLER);
        let row = made.project.channels.len();
        // Ten slots a track.
        let tracks: Vec<u32> = made.project.mixer[1..].iter().map(|m| m.id.0).collect();
        let channels = instruments.iter().map(|name| json!({"op": "add_channel", "plugin": name}));
        let slots = effects.iter().enumerate().map(|(k, name)| json!({"op": "add_effect", "track": tracks[k / 10], "plugin": name}));
        ask(&mut made, "apply", json!({"commands": channels.chain(slots).collect::<Vec<_>>()}));
        serve(&mut made);

        let check = |state: Value, when: &str| {
            let name = |v: &Value| v["plugin"].as_str().unwrap_or("no plugin").to_string();
            let channels: Vec<String> = state["channels"].as_array().unwrap()[row..].iter().map(name).collect();
            assert_eq!(channels, instruments, "{when}");
            let slots: Vec<String> = state["mixer"].as_array().unwrap().iter().flat_map(|t| t["slots"].as_array().unwrap()).map(name).collect();
            assert_eq!(slots, effects, "{when}");
        };
        check(ask(&mut made, "state", Value::Null), "before a save");
        ask(&mut made, "save", json!({"path": by_session}));
        let wrapped = made.project.channels.iter().filter(|c| c.plugin.as_deref() == Some(WRAPPER)).count();
        let wrapped_fx = made.project.mixer.iter().flat_map(|m| m.slots.iter().flatten()).filter(|s| s.name == WRAPPER).count();
        assert!(wrapped >= linked().len() && wrapped_fx >= crate::plugins::LINKED_EFFECTS.len(), "{wrapped} and {wrapped_fx} in the wrapper");
        check(ask(&mut made, "state", Value::Null), "after a save");
        check(ask(&mut open_served(&by_session), "state", Value::Null), "opened again");

        let mut window = open_in_a_window(&by_session);
        window.save_to(by_window.clone());
        check(crate::control::query_ui::project(&window.state), "after the window's save");
        check(ask(&mut open_served(&by_window), "state", Value::Null), "opened from the window's file");
    }

    /// A song saved before a session without a window knew these instruments holds their names alone: it opens with them
    /// at their starting sound, and says so. A plugin AQUILA does not have stays as the file has it.
    #[test]
    fn instruments_saved_by_name_alone_play_again() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("Old.lmn");
        let mut p = crate::app::test_project();
        let row = p.channels.len();
        for name in linked().into_iter().chain(["Someone's Synth".to_string()]) {
            crate::app::add_plugin_channel(&mut p, &name);
        }
        std::fs::write(&song, os_flp::project::create(&p).unwrap().to_bytes().unwrap()).unwrap();
        let other = row + linked().len();
        let starts = vec![None; linked().len()];
        // The message names the first twelve in alphabetical order and counts the rest; the plug-in that AQUILA does not
        // have is never said to be recovered.
        let mut names = linked();
        names.sort_by_key(|n| n.to_lowercase());
        let rest = format!("and {} more", names.len() - 12);
        let told = |m: &str| {
            assert!(
                m.starts_with("Opened") && m.contains("without their settings") && names[..12].iter().all(|n| m.contains(n.as_str()))
                    && m.contains(&rest) && !m.contains("Someone"),
                "{m}"
            )
        };

        let window = open_in_a_window(&song);
        assert_kept(&window.plugins, row, &starts, "in the window");
        assert_eq!(window.state.project.channels[other].plugin.as_deref(), Some("Someone's Synth"));
        assert!(!window.unsaved(), "opening it is no change to save");

        let mut ses = served();
        told(&crate::project_io::open_headless(&mut ses, &song).unwrap());
        serve(&mut ses);
        assert_kept(&ses.plugins, row, &starts, "without a window");
        assert_eq!(ses.project.channels[other].plugin.as_deref(), Some("Someone's Synth"));

        // Opened as the program starts, before its plugins are listed.
        let mut a = App::new(None);
        assert!(a.plugins.available.is_empty());
        a.open(song);
        told(a.state.message.as_deref().unwrap());
        a.plugins = Plugins::builtins();
        a.sync_wrapped();
        assert_kept(&a.plugins, row, &starts, "at the program's start");
    }

    #[test]
    fn stock_effects_save_and_reopen_from_picker_even_when_hidden() {
        let dir = std::env::temp_dir().join("channel-mix-app-fixtures");
        std::fs::create_dir_all(&dir).unwrap();
        let sample = dir.join("mix-source.wav");
        let audio: Vec<_> = (0..96_000).flat_map(|frame| {
            let t = frame as f32 / 48_000.0;
            let env = (-(t % 0.25) * 12.0).exp();
            let mono = env * (0.32 * (t * 110.0 * std::f32::consts::TAU).sin()
                + 0.12 * (t * 741.0 * std::f32::consts::TAU).sin());
            [mono, mono * 0.7]
        }).collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&sample).unwrap(), 48_000, &audio).unwrap();
        for (name, visibility) in [
            ("Dry", ""),
            (ml_channel_mix::VOCALS, ml_channel_mix::VOCALS_VISIBILITY),
            (ml_channel_mix::GUITARS, ml_channel_mix::GUITARS_VISIBILITY),
            (ml_channel_mix::DRUM_MIX, ml_channel_mix::DRUM_MIX_VISIBILITY),
            (ml_utility_core::ott::NAME, ml_utility_core::ott::VISIBILITY),
        ] {
            let mut app = App::new(None);
            *app.state.project = crate::app::test_project();
            app.state.project.arrangements = vec![os_flp::project::default_arrangement()];
            app.state.project.current_arrangement = Some(0);
            app.state.selected_mixer = 0;
            app.plugins.effects = crate::plugins::builtin_effects();
            crate::playlist::add_audio_clip(&mut app.state, sample.to_str().unwrap(), 0, 0).unwrap();
            if name != "Dry" {
                let index = app.plugins.effect_index(name).unwrap();
                crate::settings_file::set_flag(visibility, true);
                app.state.plugdb.rebuild(&app.state.session.plugins);
                assert!(app.state.plugdb.lists.fx.iter().any(|e| e.name == name));
                crate::plugin_menu::add_effect(&mut app, index, Some(0));
                app.mixer_tick();
                assert!(app.plugins.descriptor(fx_key(0, 0)).is_some_and(|d| d.name == name));
                assert_eq!(crate::mixer::slot_name(&app.state, 0, 0).as_deref(), Some(name));
                crate::settings_file::set_flag(visibility, false);
                app.state.plugdb.rebuild(&app.state.session.plugins);
                assert!(!app.state.plugdb.lists.fx.iter().any(|e| e.name == name));
            }
            let key = fx_key(0, 0);
            let depth = if name == ml_utility_core::ott::NAME {
                let info = app.plugins.param_infos(key).into_iter()
                    .find(|info| info.name == "Depth" && info.automatable).unwrap();
                assert!(app.plugins.set_param_named(key, "Depth", 43.));
                app.plugins.hosted[&key].plugin.lock().unwrap().idle();
                Some(info.id)
            } else {
                None
            };
            let path = dir.join(format!("{name}.lmn"));
            app.save_to(path.clone());
            assert!(app.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", app.state.message);
            if name == "Dry" { continue; }
            let mut reopened = App::new(None);
            reopened.plugins.available = crate::plugins::builtin();
            reopened.plugins.effects = crate::plugins::builtin_effects();
            reopened.open(path);
            reopened.sync_wrapped();
            let key = fx_key(0, 0);
            assert!(reopened.plugins.descriptor(key).is_some_and(|d| d.name == name));
            if let Some(depth) = depth {
                let restored = reopened.plugins.param_value(key, depth).unwrap();
                assert!((restored - 0.43).abs() < 1e-6);
            }
            crate::settings_file::set_flag(visibility, true);
        }
    }

    #[test]
    fn ml_spacer_mixer_sidechain_and_saved_project() {
        use crate::mixer::{self, MCmd};
        let dir = std::env::var_os("ML_SPACER_FIXTURES").map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join(format!("ml-spacer-{}", std::process::id())));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.project.arrangements = vec![os_flp::project::default_arrangement()];
        app.state.project.current_arrangement = Some(0);
        app.plugins = crate::plugins::Plugins::builtins_for(crate::settings_file::store());
        app.plugins.set_rate(48_000);

        for (track, name) in [(1, "Trigger"), (2, "Program")] {
            let path = dir.join(format!("{name}.wav"));
            let frames: Vec<_> = (0..96_000).flat_map(|i| {
                let phase = std::f32::consts::TAU * i as f32 / 48_000.0;
                let main = 0.2 * (phase * 375.0).sin();
                if track == 1 {
                    let key = if i < 48_000 { main } else { 0.0 };
                    [key, -key]
                } else {
                    let input = main + 0.2 * (phase * 3000.0).sin();
                    [input, input * 0.5]
                }
            }).collect();
            os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &frames).unwrap();
            crate::playlist::add_audio_clip(&mut app.state, path.to_str().unwrap(), track - 1, 0).unwrap();
            app.state.project.channels.last_mut().unwrap().mixer_track = track;
            mixer::track_mut(&mut app.state, track).unwrap().name = Some(name.into());
        }

        mixer::select(&mut app.state, 1, false);
        assert!(mixer::run(&mut app, MCmd::Route { dst: 2, only: true, side: true }).is_none());
        mixer::select(&mut app.state, 2, false);
        let index = app.plugins.effect_index(ml_spacer::NAME).expect("linked factory");
        crate::settings_file::set_flag(ml_spacer::VISIBILITY, true);
        app.state.plugdb.rebuild(&app.state.session.plugins);
        assert!(app.state.plugdb.lists.fx.iter().any(|entry| entry.name == ml_spacer::NAME));
        crate::plugin_menu::add_effect(&mut app, index, Some(0));
        app.mixer_tick();
        let key = fx_key(2, 0);
        {
            let plugin = app.plugins.hosted[&key].plugin.lock().unwrap();
            assert!(plugin.has_editor());
            assert_eq!(plugin.latency(), 1024);
        }
        let save = |app: &mut App, path: std::path::PathBuf| {
            app.save_to(path);
            assert!(app.state.message.as_deref().is_some_and(|message| message.starts_with("Saved")), "{:?}", app.state.message);
        };
        assert_eq!(slot_ports(&app.state.project, 2, 0), (0, 1));
        assert!(mixer::sidechain_items(&app.state, 2, 0).iter().any(|item|
            item.label.starts_with("Automatic") && item.mark == crate::playlist::Mark::Radio(true)));
        save(&mut app, dir.join("Sidechain automatic default amount.lmn"));
        assert!(app.plugins.set_param_named(key, "Amount", 100.0));
        save(&mut app, dir.join("Sidechain automatic.lmn"));
        mixer::select(&mut app.state, 3, false);
        assert!(mixer::run(&mut app, MCmd::Route { dst: 2, only: false, side: false }).is_none());
        assert_eq!(slot_ports(&app.state.project, 2, 0), (0, 1), "ordinary sends do not become automatic keys");
        assert!(mixer::run(&mut app, MCmd::Route { dst: 2, only: false, side: true }).is_none());
        assert_eq!(slot_ports(&app.state.project, 2, 0), (0, 0), "ambiguous sidechains require a choice");
        assert!(mixer::run(&mut app, MCmd::UnrouteTo(2)).is_none());
        mixer::select(&mut app.state, 1, false);
        assert!(mixer::run(&mut app, MCmd::Route { dst: 2, only: true, side: true }).is_none());
        assert_eq!(slot_ports(&app.state.project, 2, 0), (0, 1));
        mixer::select(&mut app.state, 2, false);
        let amount_id = app.plugins.param_infos(key).iter()
            .find(|parameter| parameter.name == "Amount" && parameter.automatable).unwrap().id;
        assert!(mixer::sidechain_items(&app.state, 2, 0).iter().any(|item| item.label == "1. Trigger"));
        assert!(mixer::run(&mut app, MCmd::SlotSidechain(2, 0, 1)).is_none());
        assert_eq!(slot_ports(&app.state.project, 2, 0).1, 1);
        crate::settings_file::set_flag(ml_spacer::VISIBILITY, false);
        app.state.plugdb.rebuild(&app.state.session.plugins);
        assert!(!app.state.plugdb.lists.fx.iter().any(|entry| entry.name == ml_spacer::NAME));
        let keyed = dir.join("Sidechain enabled.lmn");
        save(&mut app, keyed.clone());
        assert!(mixer::run(&mut app, MCmd::SlotSidechain(2, 0, 0)).is_none());
        assert_eq!(slot_ports(&app.state.project, 2, 0), (0, 0));
        save(&mut app, dir.join("Sidechain unassigned.lmn"));
        assert!(mixer::run(&mut app, MCmd::SlotSidechainAuto(2, 0)).is_none());
        assert_eq!(slot_ports(&app.state.project, 2, 0), (0, 1));
        save(&mut app, dir.join("Sidechain restored automatic.lmn"));
        assert!(mixer::run(&mut app, MCmd::SlotSidechain(2, 0, 1)).is_none());
        assert!(app.plugins.set_param_named(key, "Amount", 0.0));
        save(&mut app, dir.join("Spacer zero amount.lmn"));
        assert!(app.plugins.set_param_named(key, "Amount", 100.0));
        assert!(app.plugins.set_param_named(key, "SC Audition", 1.0));
        save(&mut app, dir.join("Spacer audition.lmn"));
        assert!(app.plugins.set_param_named(key, "SC Audition", 0.0));
        mixer::hit(&mut app, mixer::MHit::SlotLed(0));
        assert!(!mixer::track(&app.state, 2).unwrap().slot_on[0]);
        save(&mut app, dir.join("Spacer bypassed.lmn"));
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Effect bypass"));
        assert!(mixer::track(&app.state, 2).unwrap().slot_on[0]);

        let generate = || std::array::from_fn::<_, 512, _>(|i| {
            (std::f32::consts::TAU * 375.0 * i as f32 / 48_000.0).sin() * 0.25
        });
        let tone = generate();
        {
            let mut effect = app.plugins.hosted[&key].plugin.lock().unwrap();
            for _ in 0..12 {
                let (mut l, mut r) = (tone, tone);
                effect.process_fx_keyed(48_000, &mut l, &mut r, (&tone, &tone));
            }
        }
        assert!(app.plugins.set_param_named(key, "Freeze", 1.0));
        {
            let mut effect = app.plugins.hosted[&key].plugin.lock().unwrap();
            let (mut l, mut r) = (tone, tone);
            effect.process_fx_keyed(48_000, &mut l, &mut r, (&[0.0; 512], &[0.0; 512]));
        }
        save(&mut app, dir.join("Spacer frozen.lmn"));

        let mut reopened = App::new(None);
        reopened.plugins = crate::plugins::Plugins::builtins();
        reopened.plugins.set_rate(48_000);
        reopened.open(keyed);
        reopened.sync_wrapped();
        assert_eq!(reopened.plugins.descriptor(key).unwrap().id, ml_spacer::ID);
        assert_eq!(reopened.plugins.param_value(key, amount_id), Some(1.0));
        assert_eq!(slot_ports(&reopened.state.project, 2, 0).1, 1);
        assert_eq!(mixer::inputs(&reopened.state, 2), vec![1]);
        crate::settings_file::set_flag(ml_spacer::VISIBILITY, true);
    }

    /// Mixer tracks added in the app are saved (before the hidden last track) and come back on reopening; deleting a
    /// track keeps the hidden track last (spec: flp/events/mixer.md "Adding tracks").
    /// A sampler plays as many cents off as its channel says, and a cut group or the swing leaves them alone, over the
    /// control plane and in the window. No cents used to arrive as -100: a semitone lower.
    #[test]
    fn a_samplers_fine_tuning_is_the_channels() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let [sample, song] = ["Tone.wav", "Song.lmn"].map(|name| dir.path().join(name));
        let data: Vec<u8> = (0..4800).flat_map(|i| (((f64::from(i) * 0.0576).sin() * 9000.0) as i16).to_le_bytes()).collect();
        let size = data.len() as u32;
        let mut wav = [&b"RIFF"[..], &(36 + size).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(),
            &48_000u32.to_le_bytes(), &96_000u32.to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &size.to_le_bytes()].concat();
        wav.extend(data);
        std::fs::write(&sample, wav).unwrap();
        let cents = |plugins: &Plugins, row: usize| {
            let id = plugins.param_infos(row).into_iter().find(|p| p.name == "Fine tuning").unwrap().id;
            (plugins.param_value(row, id).unwrap() * 200.0 - 100.0).round() as i32
        };

        let mut made = served();
        serve(&mut made);
        ask(&mut made, "apply", json!({"command": {"op": "add_channel", "name": "Tone", "sample": sample}}));
        let row = made.project.channels.len() - 1;
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !made.plugins.hosted.contains_key(&row) {
            serve(&mut made);
            assert!(std::time::Instant::now() < until, "the sampler never started");
        }
        let channel = made.project.channels[row].id.0;
        assert_eq!(cents(&made.plugins, row), 0, "a new channel");
        for (key, value) in [("cut", json!(1)), ("cut_by", json!(1)), ("swing", json!(0.5)), ("truncate_swing", json!(true))] {
            ask(&mut made, "apply", json!({"command": {"op": "set_channel", "channel": channel, key: value}}));
            serve(&mut made);
            assert_eq!(cents(&made.plugins, row), 0, "after {key}");
        }
        ask(&mut made, "save", json!({"path": song}));

        let mut window = open_in_a_window(&song);
        while !window.plugins.hosted.contains_key(&row) {
            window.tick();
            assert!(std::time::Instant::now() < until, "the sampler never started in the window");
        }
        assert_eq!(cents(&window.plugins, row), 0, "opened in the window");
        for fine in [30, -40, 100, -100, 0] {
            crate::misc::set(&mut window, row, crate::misc_page::M::Fine, fine as f32);
            assert_eq!((cents(&window.plugins, row), window.state.project.channels[row].misc.fine), (fine, fine), "set on the Misc page");
            crate::misc::follow(&mut window, row);
            assert_eq!(cents(&window.plugins, row), fine, "after an undo");
        }
    }

    /// ML Spacer, ML Gate and ML Bus Comp follow the one track that sends to theirs as a sidechain, without being told
    /// which. They still do when a song saved without a window is opened in one, and when the window has saved it.
    #[test]
    fn automatic_sidechains_survive_a_save_without_a_window() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let [by_session, by_window] = ["Session.lmn", "Window.lmn"].map(|name| dir.path().join(name));
        let mut made = served();
        serve(&mut made);
        let (from, to) = (made.project.mixer[1].id.0, made.project.mixer[2].id.0);
        let effects = KEYED.map(|(name, _)| json!({"op": "add_effect", "track": to, "plugin": name}));
        ask(&mut made, "apply", json!({"commands": effects}));
        ask(&mut made, "apply", json!({"command": {"op": "set_send", "from": from, "to": to, "level": 0.0}}));
        serve(&mut made);
        let track = usize::from(made.project.mixer[2].index);
        let keys = |p: &Project| [0, 1, 2].map(|slot| slot_ports(p, track, slot).1);
        assert_eq!(keys(&made.project), [1; 3], "before a save");
        ask(&mut made, "save", json!({"path": by_session}));
        let mut window = open_in_a_window(&by_session);
        assert_eq!(keys(&window.state.project), [1; 3], "opened in the window");
        window.save_to(by_window.clone());
        assert_eq!(keys(&open_in_a_window(&by_window).state.project), [1; 3], "saved there and opened again");
    }

    #[test]
    fn added_mixer_tracks_save_and_reopen() {
        let path = std::env::temp_dir().join(format!("openstudio-tracks-{}.flp", std::process::id()));
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.state.file = None;
        a.state.path = None;
        a.save_to(path.clone());
        let n = a.state.project.mixer.len();
        let hidden = a.state.project.mixer[n - 1].clone();
        assert!(hidden.routes.is_empty());
        let t = crate::mixer::add_track(&mut a.state, None);
        assert_eq!(usize::from(t), n - 1);
        crate::mixer::add_track(&mut a.state, Some(2));
        a.state.project.mixer[usize::from(t) + 1].name = Some("Added".into());
        a.state.project.mixer[usize::from(t) + 1].slot_mix[4] = 0.5;
        assert_eq!(a.state.project.mixer.len(), n + 2);
        assert_eq!(a.state.project.mixer[n + 1], os_model::MixerTrack { index: (n + 1) as u16, ..hidden.clone() });
        // Deleting an insert keeps the hidden track last.
        crate::mixer::run(&mut a, crate::mixer::MCmd::Delete(1));
        assert_eq!(a.state.project.mixer[n + 1], os_model::MixerTrack { index: (n + 1) as u16, ..hidden.clone() });
        a.save_to(path.clone());
        assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved") && !m.contains("not stored")), "{:?}", a.state.message);
        let mut b = App::new(None);
        b.open(path.clone());
        let _ = std::fs::remove_file(&path);
        assert_eq!(b.state.project.mixer, a.state.project.mixer);
        assert_eq!(crate::mixer::inserts(&b.state), crate::mixer::inserts(&a.state));
    }

    /// Trim unused tracks leaves fewer tracks than the file has; the save drops the rest (spec:
    /// ui/mixer-track-commands.md §4, flp/events/mixer.md "Removing tracks").
    #[test]
    fn trimmed_mixer_saves_and_reopens() {
        let path = std::env::temp_dir().join(format!("openstudio-trim-{}.flp", std::process::id()));
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.state.file = None;
        a.state.path = None;
        a.save_to(path.clone());
        a.state.project.channels[4].mixer_track = 9;
        a.state.project.mixer[9].name = Some("Nine".into());
        crate::mixer::run(&mut a, crate::mixer::MCmd::Trim { non_empty: false });
        assert_eq!(crate::mixer::inserts(&a.state), 5);
        a.save_to(path.clone());
        assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved") && !m.contains("not stored")), "{:?}", a.state.message);
        let mut b = App::new(None);
        b.open(path.clone());
        let _ = std::fs::remove_file(&path);
        assert_eq!(b.state.project.mixer, a.state.project.mixer);
        assert_eq!(b.state.project.channels[4].mixer_track, 5);
    }

    /// A stand-in native plugin: its state is a few bytes; `exact` false = it gives a loaded state back with one byte
    /// appended (a plugin whose state does not round-trip, spec plugins/fruity-abi.md "Saved state").
    struct NativeStandIn(Descriptor, Vec<u8>, bool);

    /// A library of one native stand-in whose descriptor id is its folder name (as `os_native` lists them).
    struct NativeStandInLib(Descriptor, bool);
    impl os_host::Library for NativeStandInLib {
        fn path(&self) -> &std::path::Path {
            &self.0.path
        }
        fn plugins(&self) -> &[Descriptor] {
            std::slice::from_ref(&self.0)
        }
        fn create(self: std::sync::Arc<Self>, _: &str) -> Result<os_host::SharedPlugin, String> {
            Ok(std::sync::Arc::new(std::sync::Mutex::new(NativeStandIn(self.0.clone(), vec![0, 0], self.1))))
        }
    }

    fn native_stand_in(name: &str, kind: os_host::Kind, exact: bool) -> crate::plugins::Available {
        let folder = if kind == os_host::Kind::Effect { "Effects" } else { "Generators" };
        let desc = Descriptor {
            format: Format::Native,
            id: name.into(),
            name: name.into(),
            vendor: String::new(),
            version: String::new(),
            features: vec![],
            kind,
            path: format!("C:/FL/Plugins/Fruity/{folder}/{name}/{name}_x64.dll").into(),
        };
        crate::plugins::Available { lib: std::sync::Arc::new(NativeStandInLib(desc.clone(), exact)), desc }
    }
    impl os_engine::Instrument for NativeStandIn {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    impl os_engine::HostedEffect for NativeStandIn {
        fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    impl os_host::Plugin for NativeStandIn {
        fn desc(&self) -> &Descriptor {
            &self.0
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
            Err("none".into())
        }
        fn editor_size(&self) -> Option<(u32, u32)> {
            None
        }
        fn close_editor(&mut self) {}
        fn save_state(&self) -> Option<Vec<u8>> {
            Some(self.1.clone())
        }
        fn load_state(&mut self, d: &[u8]) -> bool {
            self.1 = d.to_vec();
            if !self.2 {
                self.1.push(0xEE);
            }
            true
        }
    }

    #[test]
    fn project_saves_with_a_refusing_bus_effect_and_keeps_its_last_state() {
        use crate::plugins::{Hosted,fx_key};
        let file=std::env::temp_dir().join(format!("lemon-save-refusal-{}.lmn",std::process::id()));
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        app.plugins=Plugins::builtins();
        let mut desc=app.plugins.effects[0].desc.clone();
        desc.name="Save test effect".into();desc.format=Format::Vst3;desc.id="0123456789ABCDEF0123456789ABCDEF".into();
        desc.path="C:/Plugins/Save test effect.vst3".into();
        let key=fx_key(2,0);
        let plugin:os_host::SharedPlugin=std::sync::Arc::new(std::sync::Mutex::new(NativeStandIn(desc.clone(),vec![9,8,7],true)));
        app.plugins.hosted.insert(key,Hosted::new(plugin));
        app.state.project.mixer[2].slots[0]=Some(SlotPlugin{id:os_model::Id::NONE,midi: Default::default(),name:desc.name.clone(),state:vec![]});
        app.plugins.state_fail.insert(key);
        app.save_to(file.clone());
        assert!(file.exists(),"{:?}",app.state.message);
        assert!(app.state.message.as_ref().unwrap().contains("defaults"));
        let read=|| os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&file).unwrap()).unwrap()).unwrap();
        let first=read();let reference=wrapped_slot(first.mixer[2].slots[0].as_ref().unwrap()).unwrap();
        assert_eq!(reference.name,desc.name);assert!(reference.state.is_empty());
        app.plugins.state_fail.clear();app.state.dialogs.clear();
        app.save_to(file.clone());
        let previous=wrapped_slot(read().mixer[2].slots[0].as_ref().unwrap()).unwrap();
        assert_eq!(previous.state,vec![9,8,7]);
        app.plugins.state_fail.insert(key);app.state.tempo=151.;app.state.dialogs.clear();
        app.save_to(file.clone());
        let saved=read();
        assert_eq!(saved.tempo,Some(151.));
        assert_eq!(wrapped_slot(saved.mixer[2].slots[0].as_ref().unwrap()).unwrap(),previous);
        assert!(app.state.message.as_ref().unwrap().contains("previous saved settings retained"));
        assert!(!app.state.dialogs.is_empty(),"Manual saves warn visibly");
        std::fs::remove_file(file).unwrap();
    }

    /// A hosted native effect writes its own state into its slot (not wrapped); the file reads it back
    /// (spec: flp/events/plugins.md §1).
    #[test]
    fn hosted_native_effects_save_their_state() {
        let path = std::env::temp_dir().join(format!("openstudio-native-{}.flp", std::process::id()));
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.state.file = None;
        a.state.path = None;
        let desc = Descriptor {
            format: Format::Native,
            id: "native:Fruity Balance".into(),
            name: "Fruity Balance".into(),
            vendor: String::new(),
            version: String::new(),
            features: vec![],
            kind: os_host::Kind::Effect,
            path: "C:/FL/Plugins/Fruity/Effects/Balance/Fruity Balance.dll".into(),
        };
        let plugin: os_host::SharedPlugin = std::sync::Arc::new(std::sync::Mutex::new(NativeStandIn(desc, vec![9, 8, 7, 6], true)));
        a.state.project.mixer[2].slots[1] = Some(crate::plugins::new_slot("Fruity Balance"));
        a.plugins.hosted.insert(
            fx_key(2, 1),
            crate::plugins::Hosted::new(plugin),
        );
        a.save_to(path.clone());
        assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", a.state.message);
        let saved = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap()).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(saved.mixer[2].slots[1], Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: "Fruity Balance".into(), state: vec![9, 8, 7, 6] }));
        assert_eq!(a.state.project.mixer[2].slots[1], saved.mixer[2].slots[1]);
    }

    /// An opened project's plugin channels and mixer slots that name installed native plugins are hosted by them,
    /// started from the file's state; a plugin that is not installed is reported and kept; the states of hosted
    /// instances are saved, except for one that did not give the file's state back, whose file bytes are kept
    /// (spec: plugins/fruity-abi.md "Opened projects", "Saved state").
    #[test]
    fn opened_projects_host_their_native_plugins() {
        let path = std::env::temp_dir().join(format!("openstudio-native-open-{}.flp", std::process::id()));
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.state.file = None;
        a.state.path = None;
        a.plugins.available = vec![native_stand_in("Harmor", os_host::Kind::Instrument, true)];
        a.plugins.effects = vec![native_stand_in("Fruity Balance", os_host::Kind::Effect, true), native_stand_in("Gross Beat", os_host::Kind::Effect, false)];
        let harmor = crate::app::add_plugin_channel(&mut a.state.project, "Harmor");
        a.state.project.channels[harmor].plugin_state = Some(vec![1, 2, 3]);
        let sytrus = crate::app::add_plugin_channel(&mut a.state.project, "Sytrus");
        a.state.project.channels[sytrus].plugin_state = Some(vec![4]);
        a.state.project.mixer[2].slots[1] = Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: "Fruity Balance".into(), state: vec![5, 6] });
        a.state.project.mixer[3].slots[0] = Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: "Gross Beat".into(), state: vec![7, 8, 9] });
        // A file id in another case than the folder name (files store `Fruity slicer`).
        a.state.project.mixer[4].slots[0] = Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: "fruity balance".into(), state: vec![] });
        let (balance, gross, lower) = (fx_key(2, 1), fx_key(3, 0), fx_key(4, 0));

        a.host_native();
        assert!(a.state.hosted_rows.contains(&harmor));
        assert_eq!(a.plugins.state(harmor), Some(vec![1, 2, 3]));
        assert_eq!(a.plugins.state(balance), Some(vec![5, 6]));
        assert!(a.plugins.hosted.contains_key(&lower) && !a.plugins.hosted[&lower].keep_file_state);
        assert_eq!(a.plugins.state(gross), Some(vec![7, 8, 9, 0xEE]));
        assert!(!a.plugins.hosted[&harmor].keep_file_state && !a.plugins.hosted[&balance].keep_file_state);
        assert!(a.plugins.hosted[&gross].keep_file_state);
        assert!(!a.state.hosted_rows.contains(&sytrus) && a.native_failed.contains(&sytrus));
        let msg = a.state.message.clone().unwrap_or_default();
        assert!(msg.contains("Harmor") && msg.contains("Gross Beat") && msg.contains("not installed") && msg.contains("Sytrus"), "{msg}");
        // Another tick changes nothing.
        let n = a.plugins.hosted.len();
        a.host_native();
        assert_eq!((a.plugins.hosted.len(), a.state.hosted_rows.len()), (n, 1));

        // Saved: hosted instances write their state; the one that did not round-trip keeps the file's bytes.
        assert!(a.plugins.set_state(harmor, &[11, 12]) && a.plugins.set_state(balance, &[13]) && a.plugins.set_state(gross, &[14]));
        a.save_to(path.clone());
        assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", a.state.message);
        let saved = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap()).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!((saved.channels[harmor].plugin.as_deref(), saved.channels[harmor].plugin_state.as_deref()), (Some("Harmor"), Some(&[11, 12][..])));
        assert_eq!((saved.channels[sytrus].plugin.as_deref(), saved.channels[sytrus].plugin_state.as_deref()), (Some("Sytrus"), Some(&[4][..])));
        assert_eq!(saved.mixer[2].slots[1], Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: "Fruity Balance".into(), state: vec![13] }));
        assert_eq!(saved.mixer[3].slots[0], Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: "Gross Beat".into(), state: vec![7, 8, 9] }));
        // The file's own spelling of the id is kept; the instance's state (its defaults) is written.
        assert_eq!(saved.mixer[4].slots[0], Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: "fruity balance".into(), state: vec![0, 0] }));
    }

    #[test]
    fn import_native_user_edits_save_without_overwriting_untouched_original_state(){
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        app.plugins.effects=vec![native_stand_in("Gross Beat",os_host::Kind::Effect,false)];
        app.state.project.mixer[3].slots[0]=Some(SlotPlugin{id:os_model::Id::NONE,midi: Default::default(),name:"Gross Beat".into(),state:vec![7,8,9]});
        app.host_native();let key=fx_key(3,0);assert!(app.plugins.hosted[&key].keep_file_state);
        let mut untouched=app.state.project.clone();store_for_save(&mut untouched,&app.plugins).unwrap();assert_eq!(untouched.mixer[3].slots[0].as_ref().unwrap().state,vec![7,8,9]);
        assert!(app.plugins.set_state(key,&[14]));app.plugins.mark_edited(key);
        let mut edited=app.state.project.clone();let warnings=store_for_save(&mut edited,&app.plugins).unwrap();
        assert_eq!(edited.mixer[3].slots[0].as_ref().unwrap().state,vec![14,0xee]);assert_eq!(warnings.len(),1);
        assert_eq!(app.state.project.mixer[3].slots[0].as_ref().unwrap().state,vec![7,8,9]);
    }

    /// The hidden "real native plugins" toggle: a 3x Osc channel and a parametric EQ slot played by the Open
    /// recreations move to the installed plugins, started from the file's state, and back again; the settings stay
    /// in the project across each move (spec: plugins/fruity-abi.md "Opened projects").
    #[test]
    fn real_native_plugins_replace_the_open_recreations_and_back() {
        use crate::osc3::{FILE_NAME as OSC3_FILE, LEMON_TRIO};
        use crate::plugins::EQ_FILE_NAME;
        NATIVE_FIRST.with(|n| n.set(Some(false)));
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.plugins.available = crate::plugins::builtin();
        a.plugins.available.push(native_stand_in(OSC3_FILE, os_host::Kind::Instrument, true));
        a.plugins.effects = crate::plugins::builtin_effects();
        a.plugins.effects.push(native_stand_in(EQ_FILE_NAME, os_host::Kind::Effect, true));
        let row = crate::app::add_plugin_channel(&mut a.state.project, LEMON_TRIO);
        let osc_file = lemon_3x_osc::params::default_state();
        a.state.project.channels[row].plugin_state = Some(osc_file.clone());
        let mut eq_file = lemon_parametric_eq_2::params::default_state();
        lemon_parametric_eq_2::params::set_field(&mut eq_file, 1, -600);
        a.state.project.mixer[2].slots[1] = Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: EQ_FILE_NAME.into(), state: eq_file.clone() });
        let slot = fx_key(2, 1);
        let builtin_at = |a: &App, key| a.plugins.descriptor(key).is_some_and(|d| is_builtin(&d));
        let native_at = |a: &App, key| a.plugins.descriptor(key).is_some_and(|d| d.format == Format::Native);

        // Off: the recreations play them, and the native pass leaves them alone.
        a.sync_osc3();
        a.sync_effects();
        a.host_native();
        assert!(builtin_at(&a, row) && builtin_at(&a, slot));

        // On: switched to the installed plugins, started from the file's bytes.
        NATIVE_FIRST.with(|n| n.set(Some(true)));
        assert_eq!(a.swap_builtin_overrides(), 2);
        assert!(!a.plugins.hosted.contains_key(&row) && !a.plugins.hosted.contains_key(&slot) && !a.state.hosted_rows.contains(&row));
        a.sync_osc3();
        a.sync_effects();
        assert!(!a.plugins.hosted.contains_key(&row), "the recreation stays out");
        a.host_native();
        assert!(native_at(&a, row) && native_at(&a, slot) && a.state.hosted_rows.contains(&row));
        assert_eq!(a.plugins.state(row).as_deref(), a.state.project.channels[row].plugin_state.as_deref());
        assert_eq!(a.plugins.state(slot), Some(eq_file.clone()));

        // Off again: back to the recreations, the settings still in the project.
        NATIVE_FIRST.with(|n| n.set(Some(false)));
        assert_eq!(a.swap_builtin_overrides(), 2);
        assert_eq!(a.state.project.mixer[2].slots[1].as_ref().map(|s| s.state.clone()), Some(eq_file.clone()));
        a.sync_osc3();
        a.sync_effects();
        assert!(builtin_at(&a, row) && builtin_at(&a, slot));
        assert_eq!(a.plugins.eq_file_state(slot), Some(eq_file));
        assert_eq!(a.state.project.channels[row].plugin.as_deref(), Some(OSC3_FILE));
        let _ = osc_file;
        NATIVE_FIRST.with(|n| n.set(None));
    }

    /// While a plugin scan runs, a native plugin that is not listed yet is neither hosted nor given up on; after the
    /// scan it is looked for again.
    #[test]
    fn native_plugins_wait_for_the_scan() {
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.plugins.available = Vec::new();
        let row = crate::app::add_plugin_channel(&mut a.state.project, "Harmor");
        a.sweep = Some(crate::plugin_scan::Sweep::idle());
        a.host_native();
        assert!(!a.state.hosted_rows.contains(&row) && a.native_failed.is_empty());
        a.sweep = None;
        a.plugins.available = vec![native_stand_in("Harmor", os_host::Kind::Instrument, true)];
        a.host_native();
        assert!(a.state.hosted_rows.contains(&row));
    }

    /// A wrapped plugin found only as its copy in another format starts from its defaults (the saved state is the other
    /// format's) and the hint bar says so, next to the plugins that are not found; one found in its own format gets the
    /// saved state. Until the user edits it, the copy leaves the file's wrapper byte for byte, also when something else
    /// (playback, an automation clip) changed its state; once edited, it is saved as what it is, and from then on as any
    /// hosted plugin. The built-in Lemon Parametric EQ (a CLAP plugin) stands in.
    #[test]
    fn copies_in_another_format_start_from_their_defaults() {
        WRAP_BUILTINS.with(|w| w.set(true));
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.plugins.available = crate::plugins::builtin();
        a.plugins.effects = crate::plugins::builtin_effects();
        let mut fl = lemon_parametric_eq_2::params::default_state();
        lemon_parametric_eq_2::params::set_field(&mut fl, 1, -600);
        let eq = lemon_parametric_eq_2::params::plugin_state_from_fl(&fl);
        let saved_as = |format: &str, name: &str, file: &str| PluginRef {
            format: format.into(),
            id: if format == "vst2" { "4C455132".into() } else { String::new() },
            name: name.into(),
            vendor: String::new(),
            path: format!("C:/Plugins/{file}"),
            state: eq.clone(),
        };
        let slot = |r: &PluginRef| Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: WRAPPER.into(), state: wrapper::encode(None, r) });
        a.state.project.mixer[2].slots[0] = slot(&saved_as("vst2", LEMON_EQ, "Lemon EQ.dll"));
        a.state.project.mixer[3].slots[0] = slot(&saved_as("clap", LEMON_EQ, "Lemon EQ.clap"));
        let row = crate::app::add_plugin_channel(&mut a.state.project, WRAPPER);
        a.state.project.channels[row].plugin_state = Some(wrapper::encode(None, &saved_as("vst2", "Nowhere", "Nowhere.dll")));
        a.sync_wrapped();

        let fresh = fx_key(4, 0);
        let eq_at = a.plugins.effect_index(LEMON_EQ).unwrap();
        a.plugins.create_effect(4, 0, eq_at, None).unwrap();
        let defaults = a.plugins.eq_file_state(fresh);
        assert_ne!(defaults, Some(fl.clone()));
        assert_eq!(a.plugins.eq_file_state(fx_key(2, 0)), defaults, "the VST2 copy's state is not given to the CLAP plugin");
        assert_eq!(a.plugins.eq_file_state(fx_key(3, 0)), Some(fl), "the CLAP state is");
        assert!(a.wrap_failed.contains(&row));
        let told = format!(
            "Plug-ins that could not load (kept in the project): Nowhere; Played by an approved substitute, from its default settings \
             (saved as the original until edited): {LEMON_EQ} (VST2 as CLAP)"
        );
        assert_eq!(a.state.message.as_deref(), Some(told.as_str()));
        a.plugins.drop_key(fresh);
        a.state.project.mixer[4].slots[0] = None;

        // Saved untouched: the VST2 plugin's wrapper is written as the file had it; the CLAP plugin as itself.
        let path = std::env::temp_dir().join(format!("openstudio-stand-in-{}.flp", std::process::id()));
        let reload = |path: &std::path::Path| os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(path).unwrap()).unwrap()).unwrap();
        let named = a.state.project.mixer[2].slots[0].clone();
        a.save_to(path.clone());
        assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", a.state.message);
        let saved = reload(&path);
        assert_eq!(saved.mixer[2].slots[0], named, "byte for byte");
        assert_eq!(wrapped_slot(saved.mixer[3].slots[0].as_ref().unwrap()).unwrap().state, a.plugins.state(fx_key(3, 0)).unwrap());
        // Saved again, still untouched: the same.
        a.save_to(path.clone());
        assert_eq!(reload(&path).mixer[2].slots[0], named);

        // Its state changed by something other than the user (as an automation clip does): still the file's wrapper.
        let start = a.plugins.state(fx_key(2, 0)).unwrap();
        assert!(a.plugins.set_state(fx_key(2, 0), &eq));
        a.save_to(path.clone());
        assert_eq!(reload(&path).mixer[2].slots[0], named, "not the user's edit");

        // Edited by the user (Paste value in the parameter menu): saved as the copy that plays it, with its own state.
        // (The stand-in's file is this program, so the saved path names it; a plugin file's extension would give the
        // format.)
        let exe = std::env::current_exe().unwrap();
        assert_eq!(a.browse_params(fx_key(2, 0)), None);
        a.state.value_clip = Some(0.75);
        let paste = crate::playlist::Cmd::Param(crate::params::PCmd::Paste(fx_key(2, 0), 0));
        assert_eq!(crate::playlist::run(&mut a, paste), None);
        a.plugins.hosted[&fx_key(2, 0)].plugin.lock().unwrap().idle();
        a.save_to(path.clone());
        let r = wrapped_slot(reload(&path).mixer[2].slots[0].as_ref().unwrap()).unwrap();
        assert_eq!((std::path::PathBuf::from(&r.path), r.id.as_str()), (exe.clone(), a.plugins.descriptor(fx_key(2, 0)).unwrap().id.as_str()));
        assert_eq!(Some(r.state), a.plugins.state(fx_key(2, 0)));
        // From then on the project names the copy: back at its first state, it is saved as it is.
        assert!(a.plugins.set_state(fx_key(2, 0), &start));
        a.save_to(path.clone());
        let r = wrapped_slot(reload(&path).mixer[2].slots[0].as_ref().unwrap()).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!((std::path::PathBuf::from(&r.path), r.state), (exe, start));
    }

    #[test]
    fn imported_substitutes_require_approval_and_preserve_original_blob(){
        WRAP_BUILTINS.with(|w|w.set(true));
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());app.plugins.effects=crate::plugins::builtin_effects();
        app.import_report.source=Some("Imported.flp".into());
        let r=PluginRef{format:"vst2".into(),name:LEMON_EQ.into(),id:"4c455132".into(),vendor:String::new(),path:"C:/Plugins/Old.dll".into(),state:vec![1,2,3]};
        let wrapper=SlotPlugin{id:os_model::Id::NONE,midi: Default::default(),name:WRAPPER.into(),state:wrapper::encode(None,&r)};app.state.project.mixer[2].slots[0]=Some(wrapper.clone());let key=fx_key(2,0);
        app.sync_wrapped();assert!(!app.plugins.hosted.contains_key(&key));assert!(app.import_report.substitutes.contains_key(&key));
        crate::import_report::approve(&mut app);app.sync_wrapped();assert!(app.plugins.hosted[&key].stand_in);
        let mut saved=app.state.project.clone();store_for_save(&mut saved,&app.plugins).unwrap();assert_eq!(saved.mixer[2].slots[0],Some(wrapper));
        let descriptor=&app.plugins.effects[0].desc;let mut exact=plugin_ref(descriptor,vec![1]);exact.vendor="Old vendor label".into();assert!(substitute_notice(descriptor,&exact).is_none());
        exact.id.clear();exact.path="".into();let mut external=descriptor.clone();external.path="C:/External.clap".into();assert!(substitute_notice(&external,&exact).is_some());
        let mut list=crate::plugins::builtin_effects();let first=list.remove(0);let mut other=first.clone();other.desc.id="another-class".into();other.desc.path="C:/Other.clap".into();let mut query=plugin_ref(&first.desc,vec![]);query.id="unknown".into();query.path="missing".into();assert_eq!(find(&[first,other],&query),None);
    }

    #[test]
    fn fl_and_legacy_vst3_ids_restore_the_scanned_class_after_a_rename() {
        let mut list = crate::plugins::builtin_effects();
        let d = &mut list[0].desc;
        d.format = Format::Vst3;
        d.id = "56534558667350736572756D20320000".into();
        let mut r = plugin_ref(d, vec![1, 2, 3]);
        r.path = "moved.vst3".into();
        r.name = "old display name".into();
        for id in ["56534558667350736572756D20320000", "58455356736673506572756D20320000"] {
            r.id = id.into();
            assert_eq!(find(&list, &r), Some(0));
            assert!(substitute_notice(&list[0].desc, &r).is_none());
        }
        r.id = "00000000000000000000000000000000".into();
        assert_eq!(find(&list, &r), None);
    }

    /// A wrapped plugin is found by class id, else by file and name, else by name.
    #[test]
    fn wrapped_plugins_are_found_by_identity() {
        let list = crate::plugins::builtin_effects();
        let mut r = plugin_ref(&list[0].desc, vec![]);
        assert_eq!(find(&list, &r), Some(0));
        r.path = "D:/elsewhere/Other.clap".into();
        assert_eq!(find(&list, &r), Some(0), "same name, moved file");
        r.name = "Something else".into();
        let roundtrip = wrapper::decode(&wrapper::encode(None, &r)).unwrap();
        assert_eq!(find(&list, &roundtrip), Some(0), "CLAP ID survives both renames");
        assert!(substitute_notice(&list[0].desc, &roundtrip).is_none());
        r.id.clear();
        assert_eq!(find(&list, &r), None);
    }
    #[test]
    fn ml_ambient_stock_project_roundtrip() {
        use os_model::{Arrangement, Clip, ClipSource, Note, Pattern};
        crate::transport::headless();
        let mut app = App::new(None);
        app.plugins = Plugins::builtins_for(crate::settings_file::store());
        app.plugins.set_rate(48_000);
        *app.state.project = crate::app::test_project();
        app.state.project.channels.clear();
        crate::settings_file::set_flag(ml_ambient::VISIBILITY, true);
        app.state.plugdb.rebuild(&app.state.session.plugins);
        let list = |plugins: &Plugins| {
            let mut db = crate::plugin_db::Db::<String>::default();
            db.rebuild(plugins);
            db.lists
        };
        let visible = list(&app.plugins);
        let matching: Vec<_> = visible.gens.iter().filter(|item| item.name == ml_ambient::NAME).collect();
        assert_eq!(matching.len(), 1);
        assert!(matching[0].builtin);
        assert!(!visible.fx.iter().any(|item| item.name == ml_ambient::NAME));
        let plugin = app.plugins.index_of(ml_ambient::NAME).unwrap();
        crate::plugin_menu::run(&mut app, crate::plugin_menu::PlugCmd::Generator { index: plugin, after: None });
        let (row, queued) = app.state.pending_plugin.take().unwrap();
        assert_eq!(queued, plugin);
        app.plugins.create(row, queued).unwrap();
        app.state.hosted_rows = vec![row];
        assert_eq!(app.plugins.descriptor(row).unwrap().id, ml_ambient::ID);
        let info = app.plugins.param_infos(row);
        let volume_index = info.iter().position(|p| p.name == "MASTER VOLUME").unwrap();
        let volume = &info[volume_index];
        assert!(info.iter().any(|p| p.name == "PLATE 12 TUNE"));
        assert!(app.plugins.set_param_named(row, "MASTER VOLUME", 0.42));
        app.plugins.hosted[&row].plugin.lock().unwrap().idle();
        app.state.project.tempo = Some(120.0);
        app.state.project.ppq = 96;
        let channel = app.state.project.channels[row].index;
        app.state.project.patterns = vec![Pattern { number: 1, notes: vec![
            Note { key: 60, length: 60, ..Note::step(channel, 0) },
        ], ..Default::default() }];
        app.state.project.arrangements = vec![Arrangement { number: 1, clips: vec![
            Clip::new(0, 192, 0, ClipSource::Pattern(1)),
        ], ..Default::default() }];
        assert!(app.state.plugdb.lists.gens.iter().any(|item| item.name == ml_ambient::NAME));
        let dir = os_paths::user_dir().unwrap().join("ml-ambient-verification");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ambient.lmn");
        app.state.file = None;
        app.state.path = None;
        app.save_to(file.clone());
        assert!(file.is_file());

        crate::settings_file::set_flag(ml_ambient::VISIBILITY, false);
        app.state.plugdb.rebuild(&app.state.session.plugins);
        assert!(!list(&app.plugins).gens.iter().any(|item| item.name == ml_ambient::NAME));
        let mut reopened = App::new(None);
        reopened.plugins = Plugins::builtins_for(crate::settings_file::store());
        reopened.open(file.clone());
        reopened.sync_wrapped();
        crate::settings_file::set_flag(ml_ambient::VISIBILITY, true);
        assert_eq!(reopened.plugins.descriptor(row).unwrap().id, ml_ambient::ID);
        let recalled = reopened.plugins.param_value(row, volume.id).unwrap();
        assert!((recalled - 0.42).abs() < 1e-5, "restored output {recalled}");

        // The first normal frame populates automation targets for reopened instruments.
        reopened.tick();
        let muted_file = dir.join("ambient-muted.lmn");
        let (target, name, _) = crate::params::automation(&reopened.state, row, volume_index).unwrap();
        crate::playlist::run(&mut reopened, crate::playlist::Cmd::CreateAutomation(target, name, 0.0));
        let automation = reopened.state.project.automations.last().unwrap();
        assert_eq!(automation.targets, vec![target]);
        assert!(automation.points.iter().all(|point| point.value == 0.0));
        crate::init::delete(&mut reopened.state, target);
        reopened.save_to(muted_file.clone());

        let out = dir.join("ambient.wav");
        crate::render::render(&crate::render::Opts {
            project: file, out: out.clone(), rate: 48_000,
            hosted: crate::render::Hosted::Builtin, seconds: Some(0.7), from: 0,
        }).unwrap();
        let wav = std::fs::read(out).unwrap();
        let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        let audio: Vec<_> = wav[at..].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        assert!(audio.iter().all(|sample| sample.is_finite()));
        assert!(audio.iter().any(|sample| sample.abs() > 0.001), "Piano Roll note rendered");

        let muted_out = dir.join("ambient-muted.wav");
        crate::render::render(&crate::render::Opts {
            project: muted_file, out: muted_out.clone(), rate: 48_000,
            hosted: crate::render::Hosted::Builtin, seconds: Some(0.7), from: 0,
        }).unwrap();
        let wav = std::fs::read(muted_out).unwrap();
        let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        // The original engine ramps its master gain. The note is still audible in the control
        // render here, while the automated render has had time to reach zero.
        let settled = 7_200 * 2;
        assert!(audio[settled..].iter().any(|sample| sample.abs() > 0.01));
        assert!(wav[at + settled * 4..].chunks_exact(4).all(|b| {
            f32::from_le_bytes(b.try_into().unwrap()).abs() < 0.001
        }), "Playlist automation muted the rendered Piano Roll note");
    }

    #[test]
    fn ml_drums_project_reopens_and_renders_both_note_sources() {
        use base64::Engine as _;
        use os_model::{Arrangement, Clip, ClipSource, Note, Pattern};
        crate::transport::headless();
        let mut app = App::new(None);
        app.plugins = Plugins::builtins();
        app.plugins.set_rate(48000);
        let index = app.plugins.available.iter().position(|a| a.desc.id == ml_drums::ID).unwrap();
        *app.state.project = crate::app::test_project();
        app.state.project.channels.clear();
        let row = crate::app::add_plugin_channel(&mut app.state.project, ml_drums::NAME);
        app.plugins.create(row, index).unwrap();
        app.state.hosted_rows = vec![row];
        let blob = app.plugins.state(row).unwrap();
        let body = if blob.starts_with(b"{") { &blob[..] } else { &blob[8..] };
        let mut state: serde_json::Value = serde_json::from_slice(body).unwrap();
        let field = &mut state["fields"]["plugin-state"];
        let mut kit: serde_json::Value = serde_json::from_str(field.as_str().unwrap()).unwrap();
        kit["kit"]["patterns"]["patterns"][0]["lanes"][1]["steps"][4]["enabled"] = true.into();
        let sample: Vec<_> = (0..1024).flat_map(|n| ((n as f32 * 0.2).sin() * 0.45).to_le_bytes()).collect();
        let sample = base64::engine::general_purpose::STANDARD.encode(sample);
        for pad in [8, 24] {
            kit["kit"]["pads"][pad]["sample_path"] = "custom-test-sample.wav".into();
            kit["audio"][pad] = sample.clone().into();
        }
        *field = kit.to_string().into();
        let body = serde_json::to_vec(&state).unwrap();
        let mut wrapped = (body.len() as u64).to_le_bytes().to_vec();
        wrapped.extend(body);
        let prepared = app.plugins.prepare_preset(row, &wrapped).unwrap();
        app.plugins.install_preset(row, prepared);
        app.state.project.tempo = Some(120.0);
        app.state.tempo = 120.0;
        app.state.project.ppq = 96;
        app.state.project.patterns = vec![Pattern { number: 1, notes: vec![
            Note { length: 24, ..Note::step(0, 0) },
            Note { key: 44, length: 24, ..Note::step(0, 48) },
            Note { key: 68, length: 24, ..Note::step(0, 144) },
        ], ..Default::default() }];
        app.state.project.arrangements = vec![Arrangement { number: 1, clips: vec![
            Clip::new(0, 384, 0, ClipSource::Pattern(1)),
        ], ..Default::default() }];
        let dir = os_paths::user_dir().unwrap().join("ml-drums-verification");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("beat.lmn");
        app.state.file = None;
        app.state.path = None;
        app.save_to(file.clone());
        assert!(file.is_file());
        crate::settings_file::set_flag(ml_drums::VISIBILITY, false);
        let mut reopened = App::new(None);
        reopened.plugins = Plugins::builtins();
        reopened.open(file.clone());
        reopened.sync_wrapped();
        assert_eq!(reopened.plugins.descriptor(row).unwrap().id, ml_drums::ID);
        let out = dir.join("beat.wav");
        let result = crate::render::render(&crate::render::Opts {
            project: file, out: out.clone(), rate: 48000, hosted: crate::render::Hosted::Builtin,
            seconds: Some(1.0), from: 0,
        });
        crate::settings_file::set_flag(ml_drums::VISIBILITY, true);
        result.unwrap();
        let wav = std::fs::read(out).unwrap();
        let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        let peak = |from: usize, to: usize| wav[at+8*from..at+8*to].chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()).abs()).fold(0.0, f32::max);
        assert!(peak(0, 2400) > 0.01, "Piano Roll kick");
        assert!(peak(12000, 13200) > 0.05, "Piano Roll G#3 triggers custom Pad 9");
        assert!(peak(24000, 26400) > 0.01, "sequenced snare at beat two");
        assert!(peak(36000, 37200) > 0.05, "Piano Roll G#5 triggers custom Bank B pad");
        assert!(peak(21600, 23950) < peak(24000, 26400) * 0.15, "space before the snare");
    }

    /// Gate 3: an AQ Suite instrument and an AQ effect in a real `.lmn` project — added to the mixer, edited,
    /// saved, reopened, rendered through the same `render` the app's `--render` uses. The instrument's Power ring
    /// bypasses its notes in the render, and the effect's bypass removes its modulation.
    #[test]
    fn aq_suite_project_saves_reopens_and_renders_real_audio() {
        use os_model::{Arrangement, Clip, ClipSource, Note, Pattern};
        crate::transport::headless();
        let inst_name = "AQ Grand Piano";
        let fx_name = "AQ Tremolo";
        let mut app = App::new(None);
        app.plugins = Plugins::builtins();
        app.plugins.set_rate(48_000);
        *app.state.project = crate::app::test_project();
        app.state.project.channels.clear();
        let inst_index = app.plugins.available.iter().position(|a| a.desc.name == inst_name).expect("AQ Grand Piano built in");
        let row = crate::app::add_plugin_channel(&mut app.state.project, inst_name);
        app.plugins.create(row, inst_index).unwrap();
        app.state.hosted_rows = vec![row];
        assert_eq!(app.plugins.descriptor(row).unwrap().name, inst_name);
        assert!(app.plugins.state(row).is_some_and(|s| !s.is_empty()), "the hosted instrument saved its state");
        // The instrument's settings: two audible controls away from their defaults.
        for (name, value) in [("Felt", 80.0), ("Tone", -40.0), ("Output", -4.0)] {
            assert!(app.plugins.set_param_named(row, name, value), "instrument param {name}");
        }
        // AQ Tremolo on the insert the channel plays through, with a deep, fully wet modulation.
        let track = app.state.project.channels[row].mixer_track;
        let fx_index = app.plugins.effect_index(fx_name).expect("AQ Tremolo registered");
        app.state.project.mixer[usize::from(track)].slots_enabled = true;
        app.state.project.mixer[usize::from(track)].slot_on[0] = true;
        app.state.project.mixer[usize::from(track)].slots[0] = Some(crate::plugins::new_slot(fx_name));
        app.plugins.create_effect(track, 0, fx_index, None).unwrap();
        let key = fx_key(track, 0);
        // Host parameters hold AQ step indices: Rate step 79 of 0..399 is 0.05 + 79 × 19.95/399 = 4.00 Hz.
        for (name, value) in [("Depth", 100.0), ("Mix", 100.0), ("Rate", 79.0), ("Shape", 0.0), ("Stereo", 0.0)] {
            assert!(app.plugins.set_param_named(key, name, value), "tremolo param {name}");
        }
        app.plugins.hosted[&row].plugin.lock().unwrap().idle();
        app.plugins.hosted[&key].plugin.lock().unwrap().idle();

        app.state.project.tempo = Some(120.0);
        app.state.project.ppq = 96;
        let channel = app.state.project.channels[row].index;
        app.state.project.patterns = vec![Pattern {
            number: 1,
            notes: vec![
                Note { key: 60, length: 96, ..Note::step(channel, 0) },
                Note { key: 64, length: 96, ..Note::step(channel, 0) },
                Note { key: 67, length: 96, ..Note::step(channel, 0) },
            ],
            ..Default::default()
        }];
        app.state.project.arrangements = vec![Arrangement {
            number: 1,
            clips: vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))],
            ..Default::default()
        }];
        let dir = os_paths::user_dir().unwrap().join("aq-suite-verification");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("aq-gate3.lmn");
        app.state.file = None;
        app.state.path = None;
        app.save_to(file.clone());
        assert!(file.is_file());
        assert!(app.state.message.as_deref().is_some_and(|m| m.starts_with("Saved") && !m.contains("not stored")), "{:?}", app.state.message);

        // The file names both wrapped, with their state, not as a host plugin the machine happens to have scanned.
        let saved = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&file).unwrap()).unwrap()).unwrap();
        let r = wrapped_channel(&saved.channels[row]).expect("AQ instrument saved wrapped");
        assert_eq!((r.name.as_str(), r.state.is_empty()), (inst_name, false));
        let r = wrapped_slot(saved.mixer[usize::from(track)].slots[0].as_ref().unwrap()).expect("AQ effect saved wrapped");
        assert_eq!((Format::parse(&r.format), r.name.as_str()), (Some(Format::Clap), fx_name));
        assert!(r.path.ends_with("AQ Tremolo.clap"), "{}", r.path);

        // Reopen in a fresh window: the built-in copies come back with the settings they were saved with.
        let mut reopened = App::new(None);
        reopened.plugins = Plugins::builtins();
        reopened.open(file.clone());
        reopened.sync_wrapped();
        assert_eq!(reopened.plugins.descriptor(row).unwrap().name, inst_name);
        assert_eq!(reopened.plugins.descriptor(key).unwrap().name, fx_name);
        // `param_value` is normalized: Felt step 80 → 0.8, Depth step 100 → 1.0, Rate step 79 → 79/399.
        let normalized = |infos: &[os_host::ParamInfo], name: &str, plain: f64| {
            let p = infos.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("param {name}"));
            (plain - p.min) / (p.max - p.min)
        };
        let info = reopened.plugins.param_infos(row);
        let felt = info.iter().find(|p| p.name == "Felt").unwrap();
        assert!((reopened.plugins.param_value(row, felt.id).unwrap() - normalized(&info, "Felt", 80.0)).abs() < 0.005, "Felt kept: {:?}", reopened.plugins.param_value(row, felt.id));
        let info = reopened.plugins.param_infos(key);
        let depth = info.iter().find(|p| p.name == "Depth").unwrap();
        assert!((reopened.plugins.param_value(key, depth.id).unwrap() - normalized(&info, "Depth", 100.0)).abs() < 0.005, "Depth kept");
        let rate = info.iter().find(|p| p.name == "Rate").unwrap();
        assert!((reopened.plugins.param_value(key, rate.id).unwrap() - normalized(&info, "Rate", 79.0)).abs() < 0.005, "Rate kept: {:?}", reopened.plugins.param_value(key, rate.id));

        // The real render: notes sound (piano), and the wet tremolo modulates them to near silence at the trough.
        let render = |project: &std::path::Path, out: &std::path::Path, seconds: f64| {
            crate::render::render(&crate::render::Opts {
                project: project.to_path_buf(), out: out.to_path_buf(), rate: 48_000,
                hosted: crate::render::Hosted::Builtin, seconds: Some(seconds), from: 0,
            }).unwrap();
            let wav = std::fs::read(out).unwrap();
            let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
            wav[at..].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect::<Vec<f32>>()
        };
        let out = dir.join("aq-gate3.wav");
        let audio = render(&file, &out, 1.2);
        assert!(!audio.is_empty());
        assert!(audio.iter().all(|s| s.is_finite()), "render stays finite");
        let peak = audio.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.005 && peak < 4.0, "the piano sounds through the tremolo: peak {peak}");
        // 4 Hz full-depth sine tremolo (phase 0): the DSP's `mod = 1 - depth*(0.5 + 0.5*sin)` makes a null at
        // t = 62.5 ms (RMS window 50..75 ms) and a full crest at t = 187.5 ms (window 175..200 ms).
        let mono: Vec<f32> = audio.iter().step_by(2).copied().collect();
        let rms_window = |mono: &[f32], from: usize| (mono[from..from + 1_200].iter().map(|s| s * s).sum::<f32>() / 1_200.0).sqrt();
        let (trough, crest) = (rms_window(&mono, 2_400), rms_window(&mono, 8_400));
        assert!(trough < crest * 0.35, "the tremolo trough is audible in the real render: crest {crest:.4} trough {trough:.4}");

        // Bypass the instrument: the wrapped Power ring mutes every note in the render.
        let file_inst_bypass = dir.join("aq-gate3-inst-bypass.lmn");
        assert!(reopened.plugins.set_param_named(row, "Power", 1.0), "instrument bypass param");
        reopened.plugins.hosted[&row].plugin.lock().unwrap().idle();
        reopened.save_to(file_inst_bypass.clone());
        let audio = render(&file_inst_bypass, &dir.join("aq-gate3-inst-bypass.wav"), 1.2);
        // The wrapper's Power ring is a click-free 5 ms fade to exact zero: after the fade the project is silent.
        let loud = audio[480 * 2..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(loud < 1e-4, "bypassed AQ instrument is silent in the real render after its 5 ms fade: peak {loud}");

        // Restore the instrument and bypass the effect instead: notes sound, no modulation at the trough any more.
        assert!(reopened.plugins.set_param_named(row, "Power", 0.0));
        assert!(reopened.plugins.set_param_named(key, "Power", 1.0), "effect bypass param");
        reopened.plugins.hosted[&row].plugin.lock().unwrap().idle();
        reopened.plugins.hosted[&key].plugin.lock().unwrap().idle();
        let file_fx_bypass = dir.join("aq-gate3-fx-bypass.lmn");
        reopened.save_to(file_fx_bypass.clone());
        let audio = render(&file_fx_bypass, &dir.join("aq-gate3-fx-bypass.wav"), 1.2);
        let peak = audio.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.02, "the piano sounds again with the effect bypassed: peak {peak}");
        let mono: Vec<f32> = audio.iter().step_by(2).copied().collect();
        let (trough, crest) = (rms_window(&mono, 2_400), rms_window(&mono, 8_400));
        assert!(trough > crest * 0.5, "bypassed tremolo no longer modulates: crest {crest:.4} trough {trough:.4}");
        for f in ["aq-gate3.wav", "aq-gate3-inst-bypass.wav", "aq-gate3-fx-bypass.wav"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
    }

    /// Gate 3 for Wave 2: an AQ synth added to a real `.lmn` project, edited, saved, reopened and rendered; the
    /// wrapped state keeps its settings and the instrument's Power ring mutes it in the real render.
    #[test]
    fn aq_wave2_synth_project_saves_reopens_and_renders_real_audio() {
        use os_model::{Arrangement, Clip, ClipSource, Note, Pattern};
        crate::transport::headless();
        let name = "AQ Poly Analog";
        let edits = [("Resonance", 60.0), ("Drift", 55.0), ("Sub", 50.0), ("Cutoff", 420.0)];
        let mut app = App::new(None);
        app.plugins = Plugins::builtins();
        app.plugins.set_rate(48_000);
        *app.state.project = crate::app::test_project();
        app.state.project.channels.clear();
        let index = app.plugins.available.iter().position(|a| a.desc.name == name).expect("AQ Poly Analog built in");
        let row = crate::app::add_plugin_channel(&mut app.state.project, name);
        app.plugins.create(row, index).unwrap();
        app.state.hosted_rows = vec![row];
        assert_eq!(app.plugins.descriptor(row).unwrap().name, name);
        for (param, step) in edits {
            assert!(app.plugins.set_param_named(row, param, step), "AQ Poly Analog param {param}");
        }
        app.plugins.hosted[&row].plugin.lock().unwrap().idle();
        app.state.project.tempo = Some(120.0);
        app.state.project.ppq = 96;
        let channel = app.state.project.channels[row].index;
        app.state.project.patterns = vec![Pattern {
            number: 1,
            notes: vec![
                Note { key: 48, length: 96, ..Note::step(channel, 0) },
                Note { key: 60, length: 96, ..Note::step(channel, 0) },
                Note { key: 67, length: 96, ..Note::step(channel, 0) },
            ],
            ..Default::default()
        }];
        app.state.project.arrangements = vec![Arrangement {
            number: 1,
            clips: vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))],
            ..Default::default()
        }];
        let dir = os_paths::user_dir().unwrap().join("aq-wave2-verification");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("aq-wave2.lmn");
        app.state.file = None;
        app.state.path = None;
        app.save_to(file.clone());
        assert!(file.is_file());
        assert!(app.state.message.as_deref().is_some_and(|m| m.starts_with("Saved") && !m.contains("not stored")), "{:?}", app.state.message);

        let saved = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&file).unwrap()).unwrap()).unwrap();
        let wrapped = wrapped_channel(&saved.channels[row]).expect("AQ synth saved wrapped");
        assert_eq!((wrapped.name.as_str(), wrapped.state.is_empty()), (name, false));

        let mut reopened = App::new(None);
        reopened.plugins = Plugins::builtins();
        reopened.open(file.clone());
        reopened.sync_wrapped();
        assert_eq!(reopened.plugins.descriptor(row).unwrap().name, name);
        // `param_value` is normalized; host plain values of AQ parameters are step indices.
        let info = reopened.plugins.param_infos(row);
        for (param, step) in edits {
            let p = info.iter().find(|p| p.name == param).unwrap_or_else(|| panic!("param {param}"));
            let want = (step - p.min) / (p.max - p.min);
            let got = reopened.plugins.param_value(row, p.id).unwrap();
            assert!((got - want).abs() < 0.005, "AQ Poly Analog {param} kept: {got} vs {want}");
        }

        let render = |project: &std::path::Path, out: &std::path::Path, seconds: f64| {
            crate::render::render(&crate::render::Opts {
                project: project.to_path_buf(), out: out.to_path_buf(), rate: 48_000,
                hosted: crate::render::Hosted::Builtin, seconds: Some(seconds), from: 0,
            }).unwrap();
            let wav = std::fs::read(out).unwrap();
            let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
            wav[at..].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect::<Vec<f32>>()
        };
        let audio = render(&file, &dir.join("aq-wave2.wav"), 1.2);
        assert!(audio.iter().all(|s| s.is_finite()), "render stays finite");
        let peak = audio.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.005 && peak < 8.0, "the Wave 2 synth sounds in the real render: peak {peak}");

        assert!(reopened.plugins.set_param_named(row, "Power", 1.0), "AQ Poly Analog Power param");
        reopened.plugins.hosted[&row].plugin.lock().unwrap().idle();
        let bypass_file = dir.join("aq-wave2-bypass.lmn");
        reopened.save_to(bypass_file.clone());
        let audio = render(&bypass_file, &dir.join("aq-wave2-bypass.wav"), 1.2);
        // The wrapper's Power ring is a click-free 5 ms fade to exact zero: after the fade the project is silent.
        let loud = audio[480 * 2..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(loud < 1e-4, "bypassed Wave 2 synth is silent in the real render after its 5 ms fade: peak {loud}");
        for f in ["aq-wave2.wav", "aq-wave2-bypass.wav"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
    }

    #[test]
    fn ml_drums_legacy_state_folds_or_splits_selected_output() {
        let mut plugins = Plugins::builtins();
        plugins.set_rate(48_000);
        let index = plugins.index_of(ml_drums::NAME).unwrap();
        plugins.create(0, index).unwrap();
        let blob = plugins.state(0).unwrap();
        let body = if blob.starts_with(b"{") { &blob[..] } else { &blob[8..] };
        let mut state: serde_json::Value = serde_json::from_slice(body).unwrap();
        let field = &mut state["fields"]["plugin-state"];
        let mut saved: serde_json::Value = serde_json::from_str(field.as_str().unwrap()).unwrap();
        for field in ["right_audio", "layer_audio", "layer_right_audio"] {
            saved.as_object_mut().unwrap().remove(field);
        }
        let kit = &mut saved["kit"];
        kit["version"] = 2.into();
        let pads = kit["pads"].as_array_mut().unwrap();
        pads.truncate(8);
        for pad in pads.iter_mut() {
            for field in ["primary", "layers", "performance", "midi_note"] {
                pad.as_object_mut().unwrap().remove(field);
            }
        }
        pads[0]["performance"] = serde_json::json!({"output": 5});
        for pattern in kit["patterns"]["patterns"].as_array_mut().unwrap() {
            pattern["lanes"].as_array_mut().unwrap().truncate(8);
        }
        saved["audio"].as_array_mut().unwrap().truncate(8);
        *field = saved.to_string().into();
        let body = serde_json::to_vec(&state).unwrap();
        let mut wrapped = (body.len() as u64).to_le_bytes().to_vec();
        wrapped.extend(body);
        let prepared = plugins.prepare_preset(0, &wrapped).unwrap();
        plugins.install_preset(0, prepared);
        let render = |split| {
            let instance = plugins.hosted[&0].plugin.clone();
            let mut instrument = instance.lock().unwrap();
            instrument.set_split_outputs(split);
            instrument.note_on(0, 60, 1.0); // Legacy kick alias.
            let (mut left, mut right) = (vec![0.0; 8192], vec![0.0; 8192]);
            instrument.process(48_000, &mut left, &mut right);
            let peak = |channels: &[f32]| channels.iter().map(|value| value.abs()).fold(0.0_f32, f32::max);
            let main = peak(&left);
            if split {
                assert_eq!(instrument.extra_outputs(), 15);
                assert!(instrument.extra_output(3, &mut left, &mut right));
                assert!(peak(&left) < 1e-6);
                assert!(instrument.extra_output(4, &mut left, &mut right));
                assert!(peak(&left) > 0.01);
            }
            main
        };
        assert!(render(false) > 0.01, "selected output folds into main when splitting is off");
        assert!(render(true) < 1e-6, "selected output is exclusive when splitting is on");
    }

    #[test]
    fn ml_plasma_project_identity_survives_updates_and_hidden_menus() {
        let list = crate::plugins::builtin();
        let index = list.iter().position(|a| a.desc.id == ml_plasma::ID).unwrap();
        let descriptor = &list[index].desc;
        assert!(is_builtin(descriptor));
        assert!(is_wrapped(descriptor));
        let mut reference = plugin_ref(descriptor, vec![11, 22, 33]);
        assert!(reference.path.ends_with("ML Plasma.clap"));
        assert!(!reference.path.contains("Builtin Plugins"), "version hashes do not enter portable project paths");
        reference.path = "/another-computer/ML Plasma.clap".into();
        crate::settings_file::set_flag(ml_plasma::VISIBILITY, false);
        assert_eq!(find(&list, &reference), Some(index));
        assert!(switched_format(descriptor, &reference).is_none());
        assert!(substitute_notice(descriptor, &reference).is_none());
        let roundtrip = os_flp::wrapper::decode(&os_flp::wrapper::encode(None, &reference)).unwrap();
        assert_eq!(roundtrip.state, reference.state);
        crate::settings_file::set_flag(ml_plasma::VISIBILITY, true);
    }

    // Runs against a separately compiled native editor fixture; the shipping DLL
    // contains no editor-test entry point. No windows or audio devices are used.
    #[cfg(windows)]
    #[test]
    #[ignore = "requires ML_PLASMA_EDITOR_TEST_LIBRARY from the native fixture target"]
    fn ml_plasma_editor_state_changes_prompt_before_close() {
        let path = std::path::PathBuf::from(std::env::var_os("ML_PLASMA_EDITOR_TEST_LIBRARY")
            .expect("build ml_plasma_editor_fixture and set its path"));
        // SAFETY: the explicitly supplied fixture is built from our native test target.
        let module = unsafe { os_host::load_module(&path) }.unwrap();
        let edit = unsafe { *module.get::<unsafe extern "C" fn(i32) -> bool>(b"ml_plasma_editor_test_edit\0").unwrap() };
        let library = os_clap::Library::load(&path).unwrap();
        let descriptor = library.plugins[0].clone();
        let mut app = App::new(None);
        app.plugins = Plugins::default();
        app.plugins.available.push(crate::plugins::Available { lib: library, desc: descriptor });
        let row = crate::app::add_plugin_channel(&mut app.state.project, ml_plasma::NAME);
        app.plugins.create(row, 0).unwrap();
        app.state.hosted_rows.push(row);
        assert!(unsafe { edit(0) }, "seed an already saved custom wavetable");
        app.plugins.hosted[&row].plugin.lock().unwrap().idle();
        app.params_tick();
        let dir = os_paths::user_dir().unwrap().join(format!("plasma-editor-regression-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Saved.lmn");
        app.save_to(file.clone());
        assert!(file.exists());
        assert!(!app.unsaved(), "the starting project is saved");
        let state = || app.plugins.hosted[&row].plugin.lock().unwrap().save_state().unwrap();
        let before: serde_json::Value = serde_json::from_slice(&state()).unwrap();
        assert!(unsafe { edit(1) }, "edit an existing custom table without changing parameters");
        let after: serde_json::Value = serde_json::from_slice(&state()).unwrap();
        assert_eq!(before["plugin"]["params"], after["plugin"]["params"]);
        assert_ne!(before["plugin"]["data"], after["plugin"]["data"]);
        assert!(app.plugins.hosted[&row].plugin.lock().unwrap().take_param_events().is_empty(),
            "this edit can only reach the host through state.mark_dirty");
        app.params_tick();
        assert!(app.unsaved(), "an editor-only asset edit dirties a saved ML project");
        crate::dialog::fake::live(true);
        app.ask_discard("closing", crate::dialog::Next::Close);
        assert!(app.modal_open() && !app.want_exit, "closing asks to save the table edit");
        assert!(app.top_message().unwrap().1.contains("Save the changes"));
        app.state.dialogs.clear();
        crate::dialog::fake::live(false);
        app.save_to(file.clone());
        app.plugins.hosted[&row].plugin.lock().unwrap().idle();
        app.params_tick();
        assert!(!app.unsaved(), "saving the asset does not echo a late dirty event");
        let saved = app.plugins.hosted[&row].plugin.lock().unwrap().save_state().unwrap();
        for command in [2, 3, 4] { // bulk (>8 parameters), Undo, Redo
            assert!(unsafe { edit(command) });
            app.plugins.hosted[&row].plugin.lock().unwrap().idle();
            app.params_tick();
            assert!(app.unsaved(), "editor command {command} must dirty the project even via a rescan");
            app.save_to(file.clone());
            app.params_tick();
            assert!(!app.unsaved());
        }
        {
            let mut plugin = app.plugins.hosted[&row].plugin.lock().unwrap();
            assert!(plugin.load_state(&saved));
            plugin.idle();
        }
        assert!(unsafe { edit(5) }); // idle without an edit, after host state restoration
        app.params_tick();
        assert!(!app.unsaved(), "host state loading and idle do not masquerade as editor edits");
        {
            let mut plugin = app.plugins.hosted[&row].plugin.lock().unwrap();
            let volume = (0..plugin.param_count()).filter_map(|i| plugin.param_info(i))
                .find(|p| p.name == "Main Volume").unwrap().id;
            assert!(plugin.set_param(volume, 0.41));
            plugin.idle();
        }
        assert!(unsafe { edit(5) });
        assert!(!app.plugins.hosted[&row].plugin.lock().unwrap().take_state_changed(),
            "host automation must not echo state.mark_dirty");
        assert!(unsafe { edit(1) });
        app.params_tick();
        assert!(app.unsaved(), "asset editing still notifies after host automation");
    }

}
