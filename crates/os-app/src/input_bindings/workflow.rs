// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Mixer steps for a saved Controls sequence.
use crate::{app::App, mixer};

pub(super) const ADD_INSERT: &str = "mixer.add-insert";
pub(super) const ACTIONS: &[(&str, &str)] = &[
    (ADD_INSERT, "Mixer / Add insert after selected"),
    ("mixer.sidechain-start", "Mixer / Sidechain starting insert to selected"),
    ("mixer.mix-assistant", "Mixer / Open Mix Assistant"),
];

const EFFECT: &str = "mixer.effect:";

pub(super) fn effect_action(uid: &str, name: &str) -> String {
    format!("{EFFECT}{}", serde_json::to_string(&(uid, name)).unwrap())
}

fn effect(id: &str) -> Option<(String, String)> {
    // The UID is the portable identity. Keep the display name for saved steps and missing-plug-in errors.
    let (uid, name): (String, String) = serde_json::from_str(id.strip_prefix(EFFECT)?).ok()?;
    (!uid.is_empty() && !name.is_empty()).then_some((uid, name))
}

pub(super) fn available(id: &str) -> bool {
    ACTIONS.iter().any(|&(action, _)| action == id) || effect(id).is_some()
}

pub(super) fn label(id: &str) -> Option<String> {
    effect(id).map(|(_, name)| format!("Insert {name}"))
}

pub(super) fn terminal(id: &str) -> bool {
    id == "mixer.mix-assistant"
}

pub(super) fn missing_effect(app: &App, id: &str) -> Option<String> {
    let (uid, name) = effect(id)?;
    let exists = app.plugins.effect_index_of_uid(&uid)
        .and_then(|index| app.plugins.effects.get(index))
        .is_some_and(|plugin| !crate::plugins::legacy_only_effect(&plugin.desc)
            && !app.state.plugdb.prefs.is_hidden(&uid));
    (!exists).then(|| format!("Sequence not started. {name} is unavailable."))
}

pub(super) fn run(
    app: &mut App, id: &str, starting_insert: u16, last_effect: &mut Option<(u16, u8)>,
) -> Result<(), String> {
    let track = app.state.selected_mixer;
    match id {
        ADD_INSERT => mixer::insert_after_for_action(app),
        "mixer.sidechain-start" => {
            mixer::sidechain_for_action(&mut app.state, starting_insert, track)?;
            if let Some((_, slot)) = last_effect.filter(|&(target, _)| target == track)
                && let Some(input) = mixer::inputs(&app.state, track).iter().position(|&src| src == starting_insert)
                && let Some(before) = mixer::channel_copy(&app.state, track)
            {
                let session = &mut app.state.session;
                if crate::project_plugins::set_slot_sidechain(&mut session.project, &session.plugins, track, slot, input + 1) {
                    crate::history::record(&mut app.state, "Set effect sidechain input",
                        crate::history::Snap::MixerChannel(Box::new(before)));
                } else {
                    app.state.message = Some("Sidechain send added. Choose the input in the effect if it supports one.".into());
                }
            }
            Ok(())
        }
        "mixer.mix-assistant" => {
            crate::mix_assistant::open(app);
            Ok(())
        }
        _ => {
            let (uid, name) = effect(id).ok_or("Unknown Mixer action")?;
            let slot = crate::plugin_picker::chains::insert_effect(app, &uid, track)
                .map_err(|error| format!("{name}: {error}"))?;
            *last_effect = Some((track, slot));
            app.open_fx(track, slot);
            Ok(())
        }
    }
}
