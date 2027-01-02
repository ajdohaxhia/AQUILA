// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! «Better 1 or 2?» for a track: the effect that plays it in two versions and asks (`aq_suite::plugins::aq_better`) goes
//! into the first free slot, or comes to the front where it is already, and the song plays: nobody can choose in silence.

use crate::app::{Action, App, State};
use crate::mixer::{self, FxReq};

pub(crate) const NAME: &str = "AQ Better 1 or 2";
pub(crate) const LABEL: &str = "Better 1 or 2?";

/// The slot of `track` it is in.
fn slot(app: &App, track: u16) -> Option<u8> {
    let slots = &mixer::track(&app.state, track)?.slots;
    slots.iter().position(|s| s.as_ref().is_some_and(|s| crate::project_plugins::slot_title(s) == NAME)).map(|k| k as u8)
}

/// The strip that the Playlist track `t` is heard through: the one it records to, or that of the first thing on it.
pub(crate) fn strip(s: &State, t: u16) -> Option<u16> {
    let of = |channel: u16| s.project.channels.iter().find(|c| c.index == channel).map(|c| c.mixer_track);
    crate::track_links::audio_mixer(s, t).or_else(|| {
        let clip = s.project.arrangement()?.clips.iter().filter(|c| c.track == t && !c.muted).min_by_key(|c| c.position)?;
        match clip.source { os_model::ClipSource::Channel(k) => of(k), os_model::ClipSource::Pattern(n) => of(s.project.pattern(n)?.notes.first()?.channel) }
    }).filter(|n| *n > 0)
}

/// Returns what there is to say when it cannot.
pub(crate) fn open(app: &mut App, track: u16) -> Option<String> {
    if mixer::locked(&app.state, track) { return Some(mixer::LOCK_MESSAGE.into()); }
    app.state.selected_mixer = track;
    let slot = match slot(app, track) {
        Some(slot) => slot,
        None => {
            let Some(uid) = app.plugins.effects.iter().find(|e| e.desc.name == NAME).map(|e| e.desc.uid()) else { return Some(format!("{NAME} is not here: rescan the plug-ins")) };
            match crate::plugin_picker::chains::insert_effect(app, &uid, track) { Ok(slot) => slot, Err(why) => return Some(why) }
        }
    };
    app.state.mixer.pending.push(FxReq::Show { track, slot });
    if !app.transport.playing() { app.act(Action::Play); }
    app.invalidate();
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_put_on_a_track_once_and_the_song_plays() {
        let mut app = App::new(None);
        app.plugins = crate::plugins::Plugins::builtins();
        let free = app.state.project.mixer.iter().find(|m| m.index == 3).unwrap().slots.iter().filter(|s| s.is_none()).count();
        assert_eq!(mixer::run(&mut app, mixer::MCmd::Better(3)), None);
        let first = slot(&app, 3).expect("it is on the track");
        assert!(app.state.selected_mixer == 3 && matches!(app.state.mixer.pending.last(), Some(FxReq::Show { track: 3, slot }) if *slot == first));
        assert!(app.transport.playing(), "there is something to choose");
        assert_eq!(mixer::run(&mut app, mixer::MCmd::Better(3)), None);
        assert_eq!(app.state.project.mixer.iter().find(|m| m.index == 3).unwrap().slots.iter().filter(|s| s.is_none()).count(), free - 1, "the same one again");
    }
}
