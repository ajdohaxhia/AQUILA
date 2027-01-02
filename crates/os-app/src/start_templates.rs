// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What one may begin from in the opening window: the tracks for a kind of work, each with a sound that suits and the
//! effects one would put there anyway. No music: that is for who opens them. They are put together with the same functions
//! as by hand, so that nothing in them is special.

use crate::app::App;
use crate::playlist as pl;
use crate::prefs::language::Language;

/// A track that is played: what it is called, the instrument and its preset.
struct Player { name: &'static str, plugin: &'static str, preset: &'static str }

/// A track to record on, or for a file, and the effects on it with their presets.
struct Voice { name: &'static str, sings: bool, effects: &'static [(&'static str, &'static str)] }

pub(crate) struct Template {
    pub name: &'static str,
    pub bpm: u32,
    players: &'static [Player],
    voices: &'static [Voice],
    master: &'static [(&'static str, &'static str)],
}

impl Template {
    /// What the tracks are called, and whether one records on them.
    pub(crate) fn tracks(&self) -> impl Iterator<Item = (&'static str, bool)> { self.players.iter().map(|p| (p.name, false)).chain(self.voices.iter().map(|v| (v.name, v.sings))) }

    /// The sounds one begins with, in the order of the tracks.
    pub(crate) fn sounds(&self) -> impl Iterator<Item = &'static str> { self.players.iter().map(|p| p.preset) }
}

/// A drum kit that somebody plays, and one made of single sounds.
const DRUMS: &str = "AQ Studio Drums";
const BEATS: &str = "ML Drums";
/// A voice that is there as soon as one sings: even, clear, without the sharp s.
const LEAD: &[(&str, &str)] = &[("AQ Dynamic EQ", "Clear Vocal"), ("AQ Tube Comp", ""), ("AQ Resonance", "Sibilance")];
const BEHIND: &[(&str, &str)] = &[("AQ Dynamic EQ", "Clear Vocal"), ("AQ Tube Comp", "")];
const SPEECH: &[(&str, &str)] = &[("AQ Dynamic EQ", "De-Ess"), ("AQ Loudness Rider", "Podcast 16")];

pub(crate) const TEMPLATES: &[Template] = &[
    Template { name: "Hip hop", bpm: 90, voices: &[], master: &[("AQ Maximizer", "Safety Ceiling")], players: &[
        Player { name: "Drums", plugin: BEATS, preset: "Boom Bap" }, Player { name: "Bass", plugin: "AQ Sub Bass", preset: "Round Sub" },
        Player { name: "Keys", plugin: "AQ Electric Piano", preset: "Warm Tines" }, Player { name: "Guitar", plugin: "AQ Electric Guitar", preset: "Warm Jazz" },
        Player { name: "Strings", plugin: "AQ Strings", preset: "Mellow Chamber" },
    ] },
    Template { name: "Trap", bpm: 140, voices: &[], master: &[("AQ Maximizer", "Solid 808")], players: &[
        Player { name: "Drums", plugin: BEATS, preset: "Trap" }, Player { name: "808", plugin: "AQ Sub Bass", preset: "Trap 808" },
        Player { name: "Music box", plugin: "AQ Toy Keys", preset: "Old Music Box" }, Player { name: "Guitar", plugin: "AQ Acoustic Guitar", preset: "Trap Nylon" },
        Player { name: "Strings", plugin: "AQ Strings", preset: "Tremolo Tension" },
    ] },
    Template { name: "Lo-fi", bpm: 78, voices: &[], master: &[("AQ Cassette", "")], players: &[
        Player { name: "Drums", plugin: BEATS, preset: "Lo-Fi" }, Player { name: "Bass", plugin: "AQ Acoustic Bass", preset: "Dusty Upright" },
        Player { name: "Keys", plugin: "AQ Lo-Fi Keys", preset: "Dusty Tines" }, Player { name: "Guitar", plugin: "AQ Acoustic Guitar", preset: "Lo-Fi Guitar" },
        Player { name: "Strings", plugin: "AQ Bowed", preset: "Old Record Strings" },
    ] },
    Template { name: "Pop", bpm: 104, master: &[("AQ Maximizer", "Safety Ceiling")], voices: &[Voice { name: "Voice", sings: true, effects: LEAD }], players: &[
        Player { name: "Drums", plugin: DRUMS, preset: "Studio Pop" }, Player { name: "Bass", plugin: "AQ Electric Bass", preset: "Finger Round" },
        Player { name: "Piano", plugin: "AQ Upright", preset: "Pop Upright" }, Player { name: "Guitar", plugin: "AQ Acoustic Guitar", preset: "Pop Strum" },
    ] },
    Template { name: "Vocals", bpm: 90, master: &[], players: &[Player { name: "Piano", plugin: "AQ Upright", preset: "Singer at the Piano" }], voices: &[
        Voice { name: "Lead vocal", sings: true, effects: LEAD }, Voice { name: "Vocal double", sings: true, effects: BEHIND }, Voice { name: "Vocal harmony", sings: true, effects: BEHIND }, Voice { name: "Ad-libs", sings: true, effects: BEHIND },
    ] },
    Template { name: "Rock", bpm: 128, master: &[("AQ Maximizer", "Safety Ceiling")], voices: &[Voice { name: "Voice", sings: true, effects: LEAD }], players: &[
        Player { name: "Drums", plugin: DRUMS, preset: "Heavy Rock" }, Player { name: "Bass", plugin: "AQ Electric Bass", preset: "Pick Rock" },
        Player { name: "Rhythm guitar", plugin: "AQ Electric Guitar", preset: "Power Chords" }, Player { name: "Lead guitar", plugin: "AQ Electric Guitar", preset: "Lead" },
    ] },
    Template { name: "Film", bpm: 72, voices: &[], master: &[], players: &[
        Player { name: "Piano", plugin: "AQ Grand Piano", preset: "Film Piano" }, Player { name: "Violins", plugin: "AQ Bowed", preset: "Violins" },
        Player { name: "Cellos", plugin: "AQ Bowed", preset: "Cellos" }, Player { name: "Horns", plugin: "AQ Brass", preset: "Four Horns" },
        Player { name: "Choir", plugin: "AQ Choir", preset: "Film Choir" }, Player { name: "Percussion", plugin: "AQ Orchestral Perc", preset: "Concert Stage" },
    ] },
    Template { name: "House", bpm: 124, voices: &[], master: &[("AQ Maximizer", "Safety Ceiling")], players: &[
        Player { name: "Drums", plugin: BEATS, preset: "House" }, Player { name: "Percussion", plugin: "AQ Percussion", preset: "House Top Loop" },
        Player { name: "Bass", plugin: "AQ Acid Bass", preset: "Rolling Bass" }, Player { name: "Chords", plugin: "AQ Supersaw", preset: "House Stab" },
        Player { name: "Pad", plugin: "AQ Pad Machine", preset: "Warm Machine" },
    ] },
    Template { name: "Ambient", bpm: 70, voices: &[], master: &[], players: &[
        Player { name: "Landscape", plugin: "AQ Atmos", preset: "First Morning" }, Player { name: "Pad", plugin: "AQ Pad Machine", preset: "First Light" },
        Player { name: "Cloud", plugin: "AQ Granular", preset: "Frozen Choir" }, Player { name: "Harp", plugin: "AQ World Plucks", preset: "Dream Harp" },
        Player { name: "Piano", plugin: "AQ Upright", preset: "Northern Felt" },
    ] },
    Template { name: "Latin", bpm: 98, voices: &[], master: &[("AQ Maximizer", "Safety Ceiling")], players: &[
        Player { name: "Percussion", plugin: "AQ Percussion", preset: "Cuban Night" }, Player { name: "Bass", plugin: "AQ Acoustic Bass", preset: "Tumbao" },
        Player { name: "Piano", plugin: "AQ Upright", preset: "Bright Upright" }, Player { name: "Guitar", plugin: "AQ Acoustic Guitar", preset: "Spanish Nights" },
        Player { name: "Brass", plugin: "AQ Brass", preset: "Brass Stabs" },
    ] },
    Template { name: "Podcast", bpm: 120, players: &[], master: &[("AQ Loudness Meter", "Podcast 16")], voices: &[
        Voice { name: "Voice 1", sings: true, effects: SPEECH }, Voice { name: "Voice 2", sings: true, effects: SPEECH }, Voice { name: "Music", sings: false, effects: &[("AQ Loudness Rider", "Music Bed")] },
    ] },
];

/// A new song from template `k`, once the open one is saved or let go; 0 is the one without tracks.
pub(crate) fn begin(app: &mut App, k: usize) { app.ask_discard("starting a new project", if k == 0 { crate::dialog::Next::NoTracksTemplate } else { crate::dialog::Next::StartTemplate(k - 1) }); }

pub(crate) fn make(app: &mut App, k: usize) {
    let Some(t) = TEMPLATES.get(k) else { return };
    crate::start_page::close(app);
    app.start_no_tracks();
    app.state.tempo = f64::from(t.bpm);
    app.state.project.tempo = Some(f64::from(t.bpm));
    let mut missing: Vec<&str> = Vec::new();
    for p in t.players { if !player(app, p) { missing.push(p.plugin); } }
    for v in t.voices {
        let Some(insert) = crate::new_tracks::record_track(app, Some(Language::current().text(v.name))) else { continue };
        for (name, preset) in v.effects { if !effect(app, insert, name, preset) { missing.push(name); } }
    }
    for (name, preset) in t.master { if !effect(app, 0, name, preset) { missing.push(name); } }
    let s = &mut app.state;
    s.mixer.pending.clear();
    s.song_mode = true;
    s.playlist.track = 0;
    s.raise(crate::app::Win::Playlist);
    s.piano.dirty = true;
    // It is a beginning: nothing to take back, and nothing to save before something is done to it.
    s.history = Default::default();
    app.mark_saved();
    app.state.message = (!missing.is_empty()).then(|| format!("{} is not here: rescan the plug-ins", missing.join(", ")));
    app.invalidate();
}

/// A new track with an instrument and one of its presets, and an empty clip to write in.
pub(crate) fn track(app: &mut App, name: &'static str, plugin: &'static str, preset: &'static str) -> bool { player(app, &Player { name, plugin, preset }) }

/// A track with the player's instrument and its sound, and an empty clip to write in.
fn player(app: &mut App, p: &Player) -> bool {
    let Some(index) = app.plugins.available.iter().position(|g| g.desc.name == p.plugin) else { return false };
    let Some(row) = crate::new_tracks::next_row(app) else { return false };
    let before = app.state.project.channels.len();
    crate::playlist_tracks::insert_with_pattern(app, index, row);
    if app.state.project.channels.len() == before { return false; }
    let channel = app.state.project.channels.len() - 1;
    // The program brings one instrument to life a moment, the last that was asked for: here each does before the next.
    if let Some((row, index)) = app.state.session.pending_plugin.take() { app.host_instrument(row, index); }
    app.state.session.pending_open = None;
    if app.plugins.descriptor(channel).is_none() { return false; }
    sound(app, channel, p.plugin, p.preset);
    let (s, name) = (&mut app.state, Language::current().text(p.name));
    let strip = s.project.channels[channel].mixer_track;
    s.project.channels[channel].name = Some(name.into());
    if let Some(m) = crate::mixer::track_mut(s, strip) { m.name = Some(name.into()); }
    pl::arr_mut(s).tracks[usize::from(row)].name = Some(name.into());
    let id = s.project.channels[channel].index;
    if let Some(number) = s.project.instrument_lanes.iter().rev().find(|lane| lane.0 == id).map(|lane| lane.3) { crate::patterns::pat_mut(s, number).name = Some(name.into()); }
    true
}

fn sound(app: &mut App, key: usize, plugin: &str, preset: &str) {
    if let Some(f) = crate::presets::factory(plugin).into_iter().find(|f| f.name == preset) { crate::presets::load_into(app, key, &f.path); }
}

fn effect(app: &mut App, insert: u16, name: &str, preset: &str) -> bool {
    let Some(uid) = app.plugins.effects.iter().find(|e| e.desc.name == name).map(|e| e.desc.uid()) else { return false };
    let Ok(slot) = crate::plugin_picker::chains::insert_effect(app, &uid, insert) else { return false };
    app.sync_effects();
    sound(app, crate::plugins::fx_key(insert, slot), name, preset);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each is there whole, with the sounds it asks for, and silent; nothing in it has to be saved yet, and it opens again.
    #[test]
    fn every_template_is_ready_to_work_in() {
        for (k, t) in TEMPLATES.iter().enumerate() {
            let mut app = App::new(None);
            app.plugins = crate::plugins::Plugins::builtins();
            make(&mut app, k);
            let s = &app.state;
            assert_eq!(s.message, None, "{}", t.name);
            assert_eq!((s.project.channels.len(), pl::track_count(s) as usize, s.tempo as u32), (t.players.len(), t.tracks().count(), t.bpm), "{}", t.name);
            for p in t.players { assert!(crate::presets::factory(p.plugin).iter().any(|f| f.name == p.preset), "{}: {} has no {}", t.name, p.plugin, p.preset); }
            for (name, preset) in t.voices.iter().flat_map(|v| v.effects).chain(t.master) { assert!(preset.is_empty() || crate::presets::factory(name).iter().any(|f| f.name == *preset), "{}: {name} has no {preset}", t.name); }
            for (k, p) in t.players.iter().enumerate() {
                assert_eq!(s.project.channels[k].name.as_deref(), Some(p.name));
                assert!(app.plugins.presets.get(&k).is_some_and(|f| f.file_stem().is_some_and(|n| n.to_string_lossy() == p.preset)), "{}: {} plays its starting sound", t.name, p.plugin);
            }
            assert!(s.project.patterns.iter().all(|p| p.notes.is_empty()), "{}: it has music in it", t.name);
            assert!(!app.unsaved(), "{}: nothing was done to it yet", t.name);
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("Song.lmn");
            app.save_to(file.clone());
            let mut again = App::new(None);
            again.plugins = crate::plugins::Plugins::builtins();
            again.open(file);
            let slots = |s: &crate::app::State| s.project.mixer.iter().map(|m| m.slots.iter().flatten().count()).sum::<usize>();
            assert_eq!((again.state.project.channels.len(), slots(&again.state)), (t.players.len(), slots(&app.state)), "{} opened again", t.name);
            assert_eq!(slots(&app.state), t.voices.iter().map(|v| v.effects.len()).sum::<usize>() + t.master.len(), "{}: its effects", t.name);
        }
    }
}
