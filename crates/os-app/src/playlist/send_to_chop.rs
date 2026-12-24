// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::playlist as pl;
use crate::{app::App, history, project_plugins};
use os_flp::wrapper;
use os_model::ClipSource;
use std::path::Path;

pub(crate) const VISIBILITY: &str = "visible_playlist-send-to-chop";
pub(super) const LABEL: &str = "Send source to ML Chop";
const CHOP: &str = "ML Chop";

pub(super) fn send(app: &mut App, index: usize) -> Result<String, String> {
    if !crate::workspace_visibility::shown(VISIBILITY) {
        return Err("Send source to ML Chop is hidden in Workspace Visibility.".into());
    }
    let s = &app.state;
    let Some(ClipSource::Channel(source)) = pl::clips(s).get(index).map(|c| c.source) else {
        return Err("Choose an audio clip or consolidate the selected patterns first.".into());
    };
    let path = s
        .project
        .channel(source)
        .filter(|channel| channel.kind.is_sampler())
        .and_then(|channel| channel.sample_path.as_deref())
        .map(crate::plugins::resolve_sample)
        .ok_or("The clip has no audio source.")?;
    let data = os_engine::sample::load_shared(Path::new(&path))
        .map_err(|e| format!("Cannot read clip audio: {e}"))?;
    if data.frames() == 0 {
        return Err("The clip's source file is empty.".into());
    }
    if s.project.channels.iter().any(|c| c.index == u16::MAX) {
        return Err("The project has reached its channel limit.".into());
    }
    let (instrument, desc) = app
        .plugins
        .available
        .iter()
        .enumerate()
        .find(|(_, a)| a.desc.name == CHOP && project_plugins::is_builtin(&a.desc))
        .map(|(i, a)| (i, a.desc.clone()))
        .ok_or("The built-in ML Chop is unavailable.")?;
    let row = s.project.channels.len();
    app.plugins.create(row, instrument)?;
    let state = app
        .plugins
        .load_slicing_sample(row, &path)
        .then(|| app.plugins.state(row))
        .flatten();
    let Some(state) = state else {
        app.plugins.drop_key(row);
        return Err("ML Chop could not load the clip's source.".into());
    };

    let s = &mut app.state;
    let before = history::Snap::Rack(Box::new(history::RackSide::now(s, row)));
    history::record(s, LABEL, before);
    crate::app::add_plugin_channel(&mut s.project, CHOP);
    let channel = &mut s.project.channels[row];
    channel.plugin = Some(wrapper::WRAPPER.into());
    channel.plugin_state = Some(wrapper::encode(
        None,
        &project_plugins::plugin_ref(&desc, state),
    ));
    s.selected_channel = row;
    s.rack.select_only(row);
    crate::rack::added_channel(s, row);
    s.piano.dirty = true;
    s.session.plugins.added(&crate::settings_file::store(), row);
    s.hosted_rows.push(row);
    s.pending_open = Some(row);
    app.transport.set_instruments(app.plugins.instruments());
    Ok("Clip source loaded in a new ML Chop.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_send_source_to_chop_menu_preserves_clip_and_reopens() {
        let dir = std::env::temp_dir().join("playlist-send-to-chop");
        std::fs::create_dir_all(&dir).unwrap();
        let sample = dir.join("source ü.wav");
        os_engine::wav::write_f32_stereo(
            &mut std::fs::File::create(&sample).unwrap(),
            44100,
            &vec![0.1; 8820],
        )
        .unwrap();
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.plugins = crate::plugins::Plugins::builtins();
        let index = pl::add_audio_clip_as(
            &mut app.state,
            sample.to_str().unwrap(),
            0,
            0,
            "Add test clip",
        )
        .unwrap();
        let before = app.state.project.clone();
        let row = app.state.project.channels.len();

        let menu = pl::clip_menu(&app.state, index, 0., 0.);
        let processing = menu
            .items
            .iter()
            .find(|x| x.label == "Audio processing")
            .unwrap();
        let command = processing
            .children
            .iter()
            .find(|x| x.label == LABEL)
            .unwrap()
            .cmd
            .clone();
        crate::workspace_visibility::toggle(VISIBILITY);
        let hidden = pl::clip_menu(&app.state, index, 0., 0.);
        assert!(
            !hidden
                .items
                .iter()
                .flat_map(|x| &x.children)
                .any(|x| x.label == LABEL)
        );
        assert!(send(&mut app, index).is_err());
        assert_eq!(app.state.project, before);
        crate::workspace_visibility::toggle(VISIBILITY);

        assert!(
            pl::run(&mut app, command)
                .unwrap()
                .contains("loaded in a new ML Chop")
        );
        assert_eq!(app.plugins.sampler_path(row).as_deref(), sample.to_str());
        assert_eq!(app.state.pending_open, Some(row));
        assert_eq!(app.state.project.arrangements, before.arrangements);
        let wrapper = project_plugins::wrapped_channel(&app.state.project.channels[row]).unwrap();
        assert_eq!(wrapper.name, CHOP);
        app.state.pending_open = None;
        assert_eq!(history::undo(&mut app.state).as_deref(), Some(LABEL));
        app.plugin_tick();
        assert!(!app.plugins.hosted.contains_key(&row));
        assert_eq!(app.state.project, before);
        assert_eq!(history::redo(&mut app.state).as_deref(), Some(LABEL));
        app.plugin_tick();
        assert_eq!(app.plugins.sampler_path(row).as_deref(), sample.to_str());
        assert_eq!(
            project_plugins::wrapped_channel(&app.state.project.channels[row])
                .unwrap()
                .state,
            wrapper.state
        );

        let file = dir.join("chop.lmn");
        // Open the redone model as a fresh session so the plug-in must load the stored wrapper state.
        let bytes = os_flp::project::create(&app.state.project)
            .unwrap()
            .to_bytes()
            .unwrap();
        std::fs::write(&file, bytes).unwrap();
        let mut reopened = App::new(None);
        reopened.plugins = crate::plugins::Plugins::builtins();
        reopened.open(file);
        reopened.sync_wrapped();
        assert_eq!(
            reopened.plugins.sampler_path(row).as_deref(),
            sample.to_str()
        );
        assert_eq!(
            pl::clips(&reopened.state).len(),
            pl::clips(&app.state).len()
        );
    }
}
