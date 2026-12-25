// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The samples that an instrument names in its own state, not in its channel: a drum sampler's pads and a slicer's loop.
//! Collecting, copying, moving and looking for the files of a song go through here for them.

use os_model::Channel;

use crate::app::App;
use crate::{drums, settings_file, slicer};

/// Gives each such path of channel `ch` to `to`, and stores the one it answers. Whether any changed.
pub(crate) fn rename(ch: &mut Channel, to: &mut dyn FnMut(&str) -> Option<String>) -> bool {
    let (pads, slices) = (drums::is_fpc(ch), slicer::is_slicer(ch));
    let Some(state) = ch.plugin_state.as_mut().filter(|_| pads || slices) else { return false };
    if pads {
        let Some(mut kit) = lemon_drum_sampler::state::State::parse(state) else { return false };
        let changed = kit.rename_samples(to);
        if changed { *state = kit.to_bytes(); }
        return changed;
    }
    let Some(mut cut) = lemon_slicer::state::State::parse(state) else { return false };
    let stored = cut.path();
    let Some(new) = (!stored.is_empty()).then(|| to(&stored)).flatten() else { return false };
    cut.set_path(&new);
    *state = cut.to_bytes();
    true
}

/// The paths as channel `ch` stores them.
pub(crate) fn stored(ch: &Channel) -> Vec<String> {
    let mut found = Vec::new();
    if drums::is_fpc(ch) || slicer::is_slicer(ch) {
        rename(&mut ch.clone(), &mut |path| { found.push(path.to_owned()); None });
    }
    found
}

impl App {
    /// The paths of row `row` go where `to` says, in the project and in the instrument that plays them. Whether any did.
    pub(crate) fn rename_own_samples(&mut self, row: usize, to: &mut dyn FnMut(&str) -> Option<String>) -> bool {
        let Some(ch) = self.state.project.channels.get(row).filter(|ch| drums::is_fpc(ch) || slicer::is_slicer(ch)) else { return false };
        let mut ch = ch.clone();
        // What it plays now: the channel itself gets that at the next save only.
        if let Some(state) = self.plugins.drums_file_state(row).or_else(|| self.plugins.slicer_file_state(row)) { ch.plugin_state = Some(state); }
        if !rename(&mut ch, to) { return false; }
        let (settings, state) = (settings_file::store(), ch.plugin_state.clone().unwrap_or_default());
        self.plugins.set_state(row, &if drums::is_fpc(&ch) { drums::plugin_state(&settings, &state) } else { slicer::plugin_state(&settings, &state) });
        self.state.project.channels[row].plugin_state = ch.plugin_state;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::missing::tests::wav;
    use lemon_drum_sampler::state::State as Kit;
    use os_model::ChannelKind;
    use std::path::{Path, PathBuf};

    fn folder(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aquila-own-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Samples")).unwrap();
        dir
    }

    fn text(path: &Path) -> String { path.to_string_lossy().into_owned() }

    /// A song whose drum sampler plays one sample on a pad and whose slicer cuts another, both in its data folder.
    fn song(dir: &Path) -> App {
        for (name, frames) in [("hit.wav", 441), ("loop.wav", 44100), ("old.wav", 100)] { std::fs::write(dir.join("Samples").join(name), wav(frames)).unwrap(); }
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        let rows: Vec<usize> = (0..2).map(|_| crate::app::add_channel(&mut app.state.project)).collect();
        let mut kit = Kit::default();
        kit.set_sample(3, &text(&dir.join("Samples/hit.wav")));
        let mut cut = lemon_slicer::state::State::parse(&lemon_slicer::params::default_state()).unwrap();
        cut.set_path(&text(&dir.join("Samples/loop.wav")));
        for (row, name, state) in [(rows[0], drums::FILE_NAME, kit.to_bytes()), (rows[1], slicer::FILE_NAME, cut.to_bytes())] {
            let ch = &mut app.state.project.channels[row];
            (ch.kind, ch.plugin, ch.plugin_state) = (ChannelKind::Plugin, Some(name.into()), Some(state));
        }
        app.state.project.data_folder = Some(os_model::DataFolder { choice: os_model::DataFolder::RELATIVE, folder: String::new() });
        app.save_to(dir.join("Song.lmn"));
        app
    }

    fn paths(app: &App) -> Vec<String> { app.state.project.channels.iter().flat_map(stored).collect() }

    /// Clean up deletes only what no instrument plays, and says what it found missing.
    #[test]
    fn cleaning_up_keeps_the_samples_on_pads_and_in_slicers() {
        let dir = folder("clean");
        let mut app = song(&dir);
        app.delete_unused_ask();
        let crate::dialog::Body::Msg(m) = &app.state.dialogs.last().unwrap().body else { panic!() };
        assert_eq!(m.then, crate::dialog::Then::DeleteUnused(vec![dir.join("Samples/old.wav")]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_pad_is_looked_for_and_followed() {
        let dir = folder("missing");
        let mut app = song(&dir);
        assert!(crate::missing::missing_samples(&app.state).is_empty());
        let there = dir.join("Elsewhere");
        std::fs::rename(dir.join("Samples"), &there).unwrap();
        let missing = crate::missing::missing_samples(&app.state);
        assert_eq!(missing.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>(), paths(&app));
        for (row, old) in missing {
            let new = text(&there.join(Path::new(&old).file_name().unwrap()));
            assert!(app.rename_own_samples(row, &mut |p| (p == old).then(|| new.clone())));
        }
        assert_eq!(paths(&app), [text(&there.join("hit.wav")), text(&there.join("loop.wav"))]);
        // Copied into the song's folder, the instruments play the copies.
        app.copy_used_samples_to(&dir);
        assert_eq!(paths(&app), [text(&dir.join("Samples/hit.wav")), text(&dir.join("Samples/loop.wav"))]);
        assert!(dir.join("Samples/hit.wav").is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
