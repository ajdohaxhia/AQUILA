// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use os_flp::wrapper;
use os_model::{MixerTrack, Project, SlotPlugin};
use std::collections::BTreeSet;

const EQ_SLOT: usize = 10;

fn inputs(project: &Project, target: u16) -> Vec<u16> {
    let mut tracks: Vec<_> = project
        .mixer
        .iter()
        .filter(|track| track.index != 0 && track.index != target && track.routes.contains(&target))
        .map(|track| track.index)
        .collect();
    tracks.sort_unstable();
    tracks.dedup();
    tracks
}

/// The proposed key port, including the track if it has yet to be connected.
pub(super) fn port(project: &Project, source: u16, target: u16) -> usize {
    inputs(project, target).partition_point(|&track| track < source) + 1
}

fn creates_cycle(project: &Project, source: u16, target: u16) -> bool {
    let mut pending = vec![target];
    let mut visited = BTreeSet::new();
    while let Some(track) = pending.pop() {
        if track == source {
            return true;
        }
        if visited.insert(track) {
            if let Some(mixer_track) = project.mixer.iter().find(|mixer_track| mixer_track.index == track) {
                pending.extend(&mixer_track.routes);
            }
        }
    }
    false
}

fn remap_wrapper(slot: &mut SlotPlugin, previous_inputs: usize, inserted: usize) -> Result<(), String> {
    for (bus, old) in wrapper::input_ports(&slot.state).into_iter().enumerate() {
        let Ok(old) = usize::try_from(old) else { continue };
        let next = match old {
            old if (inserted..=previous_inputs).contains(&old) => old + 1,
            old if old == previous_inputs + 1 => {
                return Err("A currently disconnected plug-in input would start receiving audio.".into());
            }
            _ => continue,
        };
        slot.state = wrapper::set_input_port(&slot.state, bus, next as i32)
            .ok_or("An existing plug-in input could not be preserved.")?;
    }
    Ok(())
}

fn native_keys(slot: &SlotPlugin) -> [usize; 2] {
    use os_engine::effects;
    let one = |port| [port, 0];
    match slot.name.as_str() {
        crate::plugins::EQ_FILE_NAME => one(effects::eq::routed::sidechain_port(&slot.state)),
        "Fruity Limiter" => {
            one(effects::from_slot(&slot.name, &slot.state, 48_000).map_or(0, |effect| effect.key_input()))
        }
        crate::plugins::VOCODEX_FILE_NAME => {
            effects::vocoder::Settings::from_state(&slot.state).map_or([0; 2], |settings| {
                let ports = settings.routing();
                [ports.modulator.max(0) as usize, ports.carrier.max(0) as usize]
            })
        }
        _ => [0; 2],
    }
}

fn native_key_changes(port: usize, previous_inputs: usize, inserted: usize) -> bool {
    // Native effects clamp an out-of-range input to the last track, unlike wrappers.
    port != 0
        && (previous_inputs == 0
            || port.min(previous_inputs) >= inserted
            || port > previous_inputs && inserted == previous_inputs + 1)
}

fn shifts_an_extra_output(source: &MixerTrack, target: u16) -> bool {
    use os_engine::effects::stereo_shaper::{DIFFERENCE, Settings};
    let mut outputs = source.routes.clone();
    outputs.sort_unstable();
    outputs.dedup();
    let mut new_outputs = outputs.clone();
    new_outputs.push(target);
    new_outputs.sort_unstable();
    let destination = |routes: &[u16], port: usize| routes.get(port - 1).or_else(|| routes.last()).copied();
    source
        .slots
        .iter()
        .flatten()
        .filter(|effect| effect.name == "Fruity Stereo Shaper")
        .filter_map(|effect| Settings::from_state(&effect.state))
        .filter_map(|settings| usize::try_from(settings.v[DIFFERENCE]).ok().filter(|&port| port > 0))
        .any(|port| destination(&outputs, port) != destination(&new_outputs, port))
}

fn send_is_controlled(project: &Project, source: u16, target: u16) -> bool {
    use os_model::target::{Target, decode};
    let send = Target::MixerSend(source, target);
    project
        .automations
        .iter()
        .flat_map(|automation| automation.targets.iter().copied())
        .chain(project.init_controls.iter().map(|control| control.target))
        .chain(project.peak_links.iter().map(|link| link.target))
        .chain(project.controller_links.iter().map(|link| link.target()))
        .any(|value| decode(value) == send)
}

fn new_send(project: &Project, source: &mut MixerTrack, target: &mut MixerTrack, port: usize) -> Result<(), String> {
    if send_is_controlled(project, source.index, target.index) {
        return Err("The proposed sidechain send is already targeted by automation or a controller.".into());
    }
    if shifts_an_extra_output(source, target.index) {
        return Err("The new route would change the source’s Stereo Shaper output.".into());
    }
    let n = inputs(project, target.index).len();
    for slot in target.slots.iter_mut().flatten() {
        if slot.name == wrapper::WRAPPER {
            remap_wrapper(slot, n, port)?;
        } else if native_keys(slot).into_iter().any(|key| native_key_changes(key, n, port)) {
            return Err(format!("The new route would change the {} sidechain.", slot.name));
        }
    }
    source.routes.push(target.index);
    source.routes.sort_unstable();
    source.send_levels.retain(|(destination, _)| *destination != target.index);
    source.send_levels.push((target.index, 0.0));
    Ok(())
}

/// Prepare the two changed inserts without changing the live project.
pub(super) fn route(
    project: &Project,
    source: u16,
    target: u16,
    slot: u8,
    aux_port: usize,
    effect: SlotPlugin,
) -> Result<[MixerTrack; 2], String> {
    if source == 0 || target == 0 || source == target {
        return Err("Choose two different mixer inserts.".into());
    }
    let track = |index| project.mixer.iter().find(|track| track.index == index);
    let mut source_track = track(source).ok_or("The source insert no longer exists.")?.clone();
    let mut target_track = track(target).ok_or("The target insert no longer exists.")?.clone();
    if source_track.clip_fx || target_track.clip_fx || source_track.edit_locked || target_track.edit_locked {
        return Err("The source or target is protected.".into());
    }
    if creates_cycle(project, source, target) {
        return Err("The sidechain would create a mixer routing loop.".into());
    }
    let slot = usize::from(slot);
    if slot == EQ_SLOT || target_track.slots.get(slot).is_none_or(Option::is_some) {
        return Err("The Spectral Duck slot is no longer available.".into());
    }
    if !target_track.slots_enabled && target_track.slots.iter().any(Option::is_some) {
        return Err("Enable effects on the target insert before preparing Spectral Duck.".into());
    }
    if aux_port != port(project, source, target) {
        return Err("The target insert’s sidechain inputs changed. Analyze again.".into());
    }
    if !source_track.routes.contains(&target) {
        new_send(project, &mut source_track, &mut target_track, aux_port)?;
    }
    target_track.slots[slot] = Some(effect);
    target_track.slots_enabled = true;
    target_track.slot_on[slot] = true;
    target_track.slot_mix[slot] = 1.0;
    Ok([source_track, target_track])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let track = |index, routes, send_levels| MixerTrack { index, routes, send_levels, ..MixerTrack::new(index) };
        Project {
            mixer: vec![track(1, vec![0, 3], vec![(3, 0.4)]), track(2, vec![0], vec![]), track(3, vec![0], vec![])],
            ..Default::default()
        }
    }

    fn effect() -> SlotPlugin {
        SlotPlugin { id: os_model::Id::NONE, name: "Test".into(), state: vec![], midi: Default::default() }
    }

    #[test]
    fn preserves_an_existing_audible_send() {
        let before = project();
        let prepared = route(&before, 1, 3, 1, 1, effect()).unwrap();
        assert_eq!(prepared[0], before.mixer[0]);
        assert_eq!(prepared[1].slots[1].as_ref().unwrap().name, "Test");
    }

    #[test]
    fn adds_an_inaudible_send_and_keeps_existing_outputs() {
        let before = project();
        let prepared = route(&before, 2, 3, 1, 2, effect()).unwrap();
        assert_eq!(prepared[0].routes, vec![0, 3]);
        assert_eq!(prepared[0].send_levels, vec![(3, 0.0)]);
        assert_eq!(before.mixer[1].routes, vec![0]);
    }

    #[test]
    fn refuses_an_occupied_slot() {
        let mut before = project();
        before.mixer[2].slots[1] = Some(effect());
        assert!(route(&before, 1, 3, 1, 1, effect()).is_err());
    }

    #[test]
    fn remaps_wrapper_ports_to_keep_their_sources() {
        use os_flp::wrapper;
        let mut before = project();
        before.mixer[0].routes = vec![0];
        before.mixer[1].routes.push(3);
        let blob = wrapper::encode(
            None,
            &os_model::PluginRef {
                format: "clap".into(),
                name: "Existing".into(),
                path: "Existing.clap".into(),
                ..Default::default()
            },
        );
        let blob = wrapper::set_input_port(&blob, 0, 1).unwrap();
        let blob = wrapper::set_input_port(&blob, 1, 1).unwrap();
        before.mixer[2].slots[0] = Some(SlotPlugin { name: wrapper::WRAPPER.into(), state: blob, ..effect() });

        assert_eq!(port(&before, 1, 3), 1);
        let prepared = route(&before, 1, 3, 1, 1, effect()).unwrap();
        let slot = prepared[1].slots[0].as_ref().unwrap();
        assert_eq!(wrapper::input_ports(&slot.state), [2, 2]);
        assert_eq!(wrapper::decode(&slot.state).unwrap().name, "Existing");
    }

    #[test]
    fn refuses_a_route_cycle_or_wrong_port() {
        let mut before = project();
        assert!(route(&before, 2, 3, 1, 1, effect()).is_err());
        before.mixer[2].routes.push(2);
        assert!(route(&before, 2, 3, 1, 2, effect()).is_err());
    }

    #[test]
    fn refuses_to_retarget_a_native_sidechain() {
        use os_engine::effects::eq::routed;
        let mut before = project();
        before.mixer[0].routes = vec![0];
        before.mixer[1].routes.push(3);
        let mut state = vec![];
        routed::set_sidechain_port(&mut state, 1);
        before.mixer[2].slots[0] = Some(SlotPlugin { name: crate::plugins::EQ_FILE_NAME.into(), state, ..effect() });
        assert!(route(&before, 1, 3, 1, 1, effect()).is_err());
    }

    #[test]
    fn refuses_to_make_a_previously_disconnected_wrapper_port_live() {
        let mut before = project();
        let blob = wrapper::encode(
            None,
            &os_model::PluginRef {
                format: "clap".into(),
                name: "Existing".into(),
                path: "Existing.clap".into(),
                ..Default::default()
            },
        );
        before.mixer[2].slots[0] = Some(SlotPlugin {
            name: wrapper::WRAPPER.into(),
            state: wrapper::set_input_port(&blob, 1, 2).unwrap(),
            ..effect()
        });
        assert!(route(&before, 2, 3, 1, 2, effect()).is_err());
    }

    #[test]
    fn refuses_a_new_send_that_a_controller_could_make_audible() {
        let mut before = project();
        before.controller_links.push(os_model::ControllerLink::new(0, 0, os_model::target::send(2, 3)));
        assert!(route(&before, 2, 3, 1, 2, effect()).is_err());
    }

    #[test]
    fn preserves_the_target_chain_bypass() {
        let mut before = project();
        before.mixer[2].slots_enabled = false;
        before.mixer[2].slots[0] = Some(effect());
        assert!(route(&before, 1, 3, 1, 1, effect()).is_err());
        assert!(!before.mixer[2].slots_enabled);
    }

    #[test]
    fn refuses_when_an_extra_output_would_move_to_the_new_send() {
        use os_engine::effects::stereo_shaper::{DIFFERENCE, Settings};
        let mut before = project();
        let mut settings = Settings::default();
        settings.v[DIFFERENCE] = 2;
        before.mixer[1].slots[0] =
            Some(SlotPlugin { name: "Fruity Stereo Shaper".into(), state: settings.to_state(), ..effect() });
        assert!(route(&before, 2, 3, 1, 2, effect()).is_err());
    }
}
