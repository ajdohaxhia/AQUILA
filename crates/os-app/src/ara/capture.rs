// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Renders a Mixer insert output into a stable source for a hosted ARA editor.
use super::{choices, choose_with_link};
use os_model::{ChannelKind, Clip, ClipSource, Project, target::{self, Target}};
use std::collections::{BTreeSet, HashMap};
use crate::{app::App, mixer::{self, MCmd}, pattern_render, playlist::{self as pl, Cmd, PItem, Popup}};

pub(crate) const VISIBILITY: &str = "visible_ara_mixer_capture";
pub(crate) const REPLACE_VISIBILITY: &str = "visible_ara_mixer_replace_playback";

#[derive(Debug)]
struct CapturePlan {
    start: u32,
    end: u32,
    replacement: Option<Replacement>,
}

#[derive(Debug)]
struct Replacement {
    clips: Vec<usize>,
    destination: u16,
}

fn capture_plan(project: &Project, track: u16, replace: bool) -> Result<CapturePlan, String> {
    let arrangement = project.arrangement().ok_or("No Playlist arrangement is open.")?;
    let audible = |clip: &Clip| {
        !clip.muted && clip.length != 0
            && arrangement.tracks.get(usize::from(clip.track)).is_none_or(|lane| lane.enabled)
    };
    // A send at zero can still carry audio when an automation lane or pattern raises it.
    let automated: BTreeSet<_> = project.automations.iter().flat_map(|a| a.targets.iter().copied())
        .chain(project.patterns.iter().flat_map(|p| p.controls.iter().map(|c| c.kind)))
        .chain(project.init_controls.iter().map(|c| c.target))
        .filter_map(|value| match target::decode(value) {
            Target::MixerSend(from, to) => Some((from, to)),
            _ => None,
        }).collect();
    let mut routed_inputs = BTreeSet::new();
    let mut sidechain_inputs = BTreeSet::new();
    let mut extra_outputs = BTreeSet::new();
    for m in project.mixer.iter().filter(|m| m.enabled && m.slots_enabled) {
        let mut inputs = None;
        for (slot, plugin) in m.slots.iter().enumerate().filter_map(|(slot, p)| p.as_ref().map(|p| (slot, p))) {
            // The routing can also be exposed by slot automation, so inspect its stored ports even when bypassed.
            let (main, auxiliary) = crate::project_plugins::slot_ports(project, usize::from(m.index), slot);
            if main != 0 || auxiliary != 0 {
                let inputs = inputs.get_or_insert_with(|| mixer::mixer_inputs(project, m.index));
                if let Some(&source) = main.checked_sub(1).and_then(|i| inputs.get(i)) {
                    routed_inputs.insert((source, m.index));
                }
                if let Some(&source) = auxiliary.checked_sub(1).and_then(|i| inputs.get(i)) {
                    sidechain_inputs.insert((source, m.index));
                }
            }
            if plugin.name == "Fruity Stereo Shaper" {
                extra_outputs.extend(m.routes.iter().map(|&to| (m.index, to)));
            }
        }
    }
    let signal = |from: &os_model::MixerTrack, to: u16| {
        to != from.index && (automated.contains(&(from.index, to))
            || routed_inputs.contains(&(from.index, to)) || extra_outputs.contains(&(from.index, to))
            || from.send_levels.iter().find(|(id, _)| *id == to).is_none_or(|(_, gain)| *gain > 0.))
    };
    let mut feeding = BTreeSet::from([track]);
    loop {
        let count = feeding.len();
        for from in project.mixer.iter().filter(|m| m.index != 0 && m.enabled) {
            if from.routes.iter().any(|&to| feeding.contains(&to) && signal(from, to)) {
                feeding.insert(from.index);
            }
        }
        if count == feeding.len() { break; }
    }
    let enabled: BTreeSet<_> = project.mixer.iter().filter(|m| m.enabled).map(|m| m.index).collect();
    let mut sources = HashMap::new();
    let mut start = u32::MAX;
    let mut end = 0;
    let mut originals = Vec::new();
    let parallel = replace && (
        project.mixer.iter().any(|from| {
            feeding.contains(&from.index) && from.index != track
                && (from.hardware_output.is_some() || from.routes.iter().any(|&to| {
                    enabled.contains(&to) && !feeding.contains(&to) && signal(from, to)
                }))
        }) || sidechain_inputs.iter().any(|(from, to)| feeding.contains(from) && !feeding.contains(to))
        || project.peak_links.iter().any(|link| feeding.contains(&link.source))
        || extra_outputs.iter().any(|(from, _)| *from == track)
    );
    let video = arrangement.timeline.videos.iter().any(|v| v.audio);
    for (index, clip) in arrangement.clips.iter().enumerate() {
        if !audible(clip) { continue; }
        let routes = sources.entry(clip.source).or_insert_with(|| {
            let channels = project.clip_channels(std::slice::from_ref(clip));
            project.channels.iter().filter(|c| channels.contains(&c.index) && c.enabled
                && !matches!(c.kind, ChannelKind::Automation | ChannelKind::Layer)
                && enabled.contains(&c.mixer_track))
                .map(|c| c.mixer_track).collect::<BTreeSet<_>>()
        });
        if routes.is_disjoint(&feeding) { continue; }
        if replace && (parallel || !routes.is_subset(&feeding)
            || arrangement.tracks.get(usize::from(clip.track)).is_some_and(|t| t.locked || t.frozen.is_some())
            || arrangement.timeline.arranger_playback_channels.iter().any(|id| clip.source == ClipSource::Channel(*id)))
        {
            return Err("These sources also serve another path or are protected. Choose the editor directly to keep the original mix playing.".into());
        }
        start = start.min(clip.position);
        end = end.max(clip.end());
        originals.push(index);
    }
    // A video soundtrack or an unclassified insert source can also produce audio.
    // Retain the whole Playlist horizon in these cases.
    if (video || end == 0) && !replace {
        start = 0;
        end = arrangement.clips.iter().filter(|clip| audible(clip)).map(Clip::end).max().unwrap_or(0);
        let map = project.tempo_map(project.tempo.unwrap_or(120.));
        for video in arrangement.timeline.videos.iter().filter(|v| v.audio) {
            end = end.max(map.tick(video.end()).ceil() as u32);
        }
    }
    if end == 0 || (replace && video) {
        return Err("Choose a Mixer output fed by unmuted Playlist clips for this capture.".into());
    }
    let replacement = if replace {
        let target = project.mixer.iter().find(|m| m.index == track).ok_or("Mixer track is unavailable.")?;
        let mut outputs = target.routes.iter().copied().filter(|&to| enabled.contains(&to) && signal(target, to));
        let destination = if track == 0 { 0 } else {
            let first = outputs.next();
            let unity = |to| target.send_levels.iter().find(|(id, _)| *id == to)
                .is_none_or(|(_, gain)| (*gain - 0.8).abs() < 1e-6);
            first.filter(|&to| outputs.next().is_none() && unity(to) && !automated.contains(&(track, to))
                && !routed_inputs.contains(&(track, to)) && target.hardware_output.is_none())
                .ok_or("Replacing playback requires one unity Mixer send. Choose the editor directly to keep the original mix playing.")?
        };
        Some(Replacement { clips: originals, destination })
    } else { None };
    Ok(CapturePlan { start, end, replacement })
}

#[derive(Debug)]
pub(crate) struct Pending {
    track: u16,
    editor: String,
    source: Project,
    tempo: f64,
    plan: CapturePlan,
}

pub(crate) fn menu(app: &mut App, track: u16) {
    let editors = choices(app);
    let items_for = |replace| editors.iter().map(|editor| {
        PItem::new(editor.name.clone(), Cmd::Mixer(MCmd::CaptureAra(track, editor.uid(), replace)))
    }).collect::<Vec<_>>();
    let mut items = items_for(false);
    if items.is_empty() {
        items.push(PItem::head("No ARA editors found in the plugin list"));
    } else if crate::workspace_visibility::shown(REPLACE_VISIBILITY) {
        items.push(PItem::sub("Replace source playback", items_for(true)));
    }
    items.push(PItem::new("Scan for ARA editors…", Cmd::AraScan));
    let (x, y) = app.mouse;
    app.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
    app.invalidate();
}

pub(crate) fn start(app: &mut App, track: u16, editor: &str, replace: bool) -> Result<(), String> {
    if app.export.is_some() || app.mix_assistant.busy() || app.mixer_ara.is_some()
        || app.state.playlist.vocal.pending_output.is_some()
    {
        return Err("Wait for the current render to finish.".into());
    }
    if !choices(app).iter().any(|choice| choice.uid() == editor) {
        return Err("The ARA editor is unavailable.".into());
    }
    crate::clip_effects::normalize(app)?;
    let s = &app.state;
    let channel = mixer::track(s, track).ok_or("Mixer track is unavailable")?;
    if !mixer::audible(s, channel.index) { return Err("Unmute this Mixer track to analyze its output.".into()); }
    let mut render = crate::rack::play_project(s);
    render.set_varispeed_cents(0);
    let plan = capture_plan(&render, track, replace)?;
    if let Some(replacement) = &plan.replacement
        && replacement.clips.iter().any(|&i| {
            pl::clips(s).get(i) != render.arrangement().and_then(|a| a.clips.get(i))
        })
    {
        return Err("Render the generated arrangement clips before replacing source playback.".into());
    }
    crate::clip_effects::validate(&render)?;
    let folder = pattern_render::folder(s);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let name = pattern_render::file_stem(&folder, &format!("{} - ARA capture", mixer::name(s, track)));
    let mut job = pattern_render::job(s, &folder, &name);
    job.capture_tracks = Some(vec![usize::from(track)]);
    job.primary_track = Some(crate::export::PrimaryTrack {
        index: usize::from(track), trim_before: u64::from(plan.start), master_input: track == 0 && replace, allow_silence: false,
    });
    // Render from the song start for plug-in and sidechain history, then omit
    // the leading region from the WAV passed to the editor.
    job.span = Some((0, u64::from(plan.end)));
    job.options.insert_fx = true;
    job.options.master_fx = true;
    job.options.tail = crate::export::Tail::Cut;
    app.mixer_ara = Some(Pending { track, editor: editor.into(), source: s.project.clone(), tempo: s.tempo, plan });
    app.start_project_export(render, job, true);
    if app.export.is_none() && app.state.playlist.vocal.pending_output.is_none() {
        app.mixer_ara = None;
        return Err("Could not start the Mixer capture.".into());
    }
    Ok(())
}

pub(crate) fn finish(app: &mut App, capture: Pending, result: Result<(f64, Vec<std::path::PathBuf>), String>) {
    let place = |app: &mut App| -> Result<Option<String>, String> {
        let (_, files) = result?;
        if app.state.project != capture.source || app.state.tempo != capture.tempo {
            return Err("The project changed during capture. The audio file was saved without adding an ARA clip.".into());
        }
        let editor = choices(app).iter().position(|choice| choice.uid() == capture.editor)
            .ok_or("The ARA editor is no longer available")?;
        let path = files.first().and_then(|path| path.to_str()).ok_or("No audio file was captured")?;
        let s = &mut app.state;
        let length = capture.plan.end - capture.plan.start;
        let mut track = pl::track_after_used(s);
        if capture.plan.replacement.is_some() {
            track = (track..pl::TRACKS).find(|&row| pl::track_on(s, row)
                && !pl::track_info(s, row).is_some_and(|lane| lane.locked || lane.frozen.is_some() || lane.folder))
                .unwrap_or(pl::TRACKS);
        }
        if track >= pl::TRACKS || pl::clips(s).iter().any(|clip| clip.track == track)
            || pl::track_info(s, track).is_some_and(|track| track.locked || track.frozen.is_some())
            || s.project.channels.iter().any(|channel| channel.index == u16::MAX)
        {
            return Err("The audio file was saved. Free a Playlist track before adding it as an ARA clip.".into());
        }
        let undo = s.history.begin_sequence();
        let Some(index) = pl::add_audio_clip_as(s, path, track, capture.plan.start, "Capture Mixer track") else {
            crate::history::end_sequence(s, undo, "Capture Mixer track");
            return Err("Could not read the captured audio file.".into());
        };
        let clip = &mut pl::arr_mut(s).clips[index];
        clip.length = length;
        clip.muted = true;
        let mut message = choose_with_link(app, index, editor, Some(capture.track));
        if let Some(replacement) = capture.plan.replacement
            && let Some(row) = super::row(app, index)
            && super::is(&app.state.project.channels[row])
        {
            let s = &mut app.state;
            pl::snapshot_with(s, "Replace source playback", crate::history::Snap::Rack(Box::new(
                crate::history::RackSide::now(s, row),
            )));
            s.project.channels[row].mixer_track = replacement.destination;
            let clips = &mut pl::arr_mut(s).clips;
            for original in replacement.clips {
                clips[original].muted = true;
            }
            clips[index].muted = false;
            s.piano.dirty = true;
            message = Some("ARA capture is audible. Its original Playlist clips are muted. Undo restores the original mix.".into());
        }
        crate::history::end_sequence(&mut app.state, undo, "Capture Mixer track for ARA");
        app.sync_live();
        Ok(message)
    };
    app.state.message = Some(match place(app) {
        Ok(None) => "Mixer capture opened in ARA. Its Playlist clip is muted so the original mix stays audible.".into(),
        Ok(Some(message)) | Err(message) => message,
    });
    app.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn mixer_ara_range_follows_insert_feeders_and_does_not_mute_the_backing_track() {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        pl::arr_mut(&mut app.state);
        let project = &mut app.state.project;
        project.mixer = (0..4).map(os_model::MixerTrack::new).collect();
        project.mixer[2].routes = vec![1];
        let mut add = |track| {
            let row = crate::app::add_channel(project);
            project.channels[row].kind = ChannelKind::AudioClip;
            project.channels[row].mixer_track = track;
            ClipSource::Channel(project.channels[row].index)
        };
        let vocal = add(2);
        let music = add(3);
        let arrangement = project.arrangement_mut().unwrap();
        arrangement.clips = vec![
            Clip::new(0, 13_700, 0, music),
            Clip::new(200, 600, 1, vocal),
            Clip::new(1_100, 900, 1, vocal),
        ];
        let old_end = arrangement.clips.iter().map(Clip::end).max().unwrap();
        let plan = capture_plan(project, 1, true).unwrap();
        assert_eq!((plan.start, plan.end, old_end), (200, 2_000, 13_700));
        let replacement = plan.replacement.unwrap();
        assert_eq!(replacement.clips, [1, 2]);
        assert_eq!(replacement.destination, 0);
        let master = capture_plan(project, 0, true).unwrap();
        assert_eq!(master.replacement.unwrap().clips, [0, 1, 2]);
        project.mixer[2].routes.push(0);
        assert!(capture_plan(project, 1, true).is_err());
        assert_eq!(capture_plan(project, 1, false).unwrap().end, 2_000);
        eprintln!("Capture ticks: previous 0..{old_end}, optimized {}..{}", plan.start, plan.end);
    }

    #[derive(Default)]
    struct CaptureClock {
        frames: Vec<u64>,
        note_count: usize,
    }

    impl os_engine::Instrument for CaptureClock {
        fn muted_audio_clip_frame(&mut self, frame: Option<u64>) {
            self.frames.extend(frame);
        }

        fn note_on(&mut self, _: u32, _: u8, _: f32) {
            self.note_count += 1;
        }

        fn note_off(&mut self, _: u32, _: u8) {}

        fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
            left.fill(0.);
            right.fill(0.);
        }
    }

    #[test]
    #[ignore = "requires LEMON_ARA_TEST_PLUGIN and LEMON_ARA_TEST_FIXTURE_DIR"]
    fn mixer_ara_capture_follows_arrangement_and_stays_silent() {
        let plugin = std::path::PathBuf::from(std::env::var_os("LEMON_ARA_TEST_PLUGIN").unwrap());
        let folder = std::path::PathBuf::from(std::env::var_os("LEMON_ARA_TEST_FIXTURE_DIR").unwrap());
        let wav = folder.join("mixer-source.wav");
        let rate = 44_100;
        let audio: Vec<_> = (0..rate * 2)
            .flat_map(|frame| {
                let sample = (frame as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.2;
                [sample, sample]
            })
            .collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), rate, &audio).unwrap();
        let module = os_vst3::Module::load(&plugin).unwrap();
        let desc = module.plugins().iter().find(|desc| desc.features.iter().any(|f| f == "ARA")).unwrap().clone();
        let uid = desc.uid();
        let mut app = App::new(None);
        app.state.path = Some(folder.join("mixer-capture.lmn"));
        app.plugins.set_rate(rate);
        app.plugins.effects.push(crate::plugins::Available { lib: module, desc });
        crate::attached_mixer::toggle(&mut app);
        let original = pl::add_audio_clip_as(&mut app.state, wav.to_str().unwrap(), 0, 0, "Test source").unwrap();
        let source = super::super::row(&app, original).unwrap();
        let insert = 1;
        app.state.project.channels[source].mixer_track = insert;
        mixer::track_mut(&mut app.state, insert).unwrap().enabled = true;
        start(&mut app, insert, &uid, false).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.export.is_some() {
            assert!(std::time::Instant::now() < deadline, "Mixer capture timed out");
            app.export_tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let index = original + 1;
        let captured = pl::clips(&app.state).get(index).expect("Mixer capture clip");
        assert!(captured.muted);
        let row = super::super::row(&app, index).unwrap();
        let instance = app.plugins.hosted[&row].plugin.clone();
        for _ in 0..20 {
            instance.lock().unwrap().idle();
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        let render = |app: &App, hosted: bool| {
            let project = crate::rack::play_project(&app.state);
            let mut library = os_engine::sample::SampleLibrary::new(None);
            let instruments = if hosted { app.plugins.instruments() } else { Vec::new() };
            let mut engine = os_engine::Engine::with_instruments(
                &project, &mut library, rate, os_engine::PlayMode::Song, &instruments,
            );
            engine.render_all(256)
        };
        let peak = |audio: &[f32]| audio.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert_eq!(render(&app, true), render(&app, false), "muted capture must leave the mix unchanged");
        pl::arr_mut(&mut app.state).clips[original].muted = true;
        pl::arr_mut(&mut app.state).clips[index].muted = false;
        let unmuted = peak(&render(&app, true));
        eprintln!("Unmuted Mixer capture replay peak: {unmuted}");
        assert!(unmuted > 0.02, "unmuted Mixer capture must play through the real ARA processor: {unmuted}");

        pl::arr_mut(&mut app.state).clips[original].muted = false;
        pl::arr_mut(&mut app.state).clips[index].muted = true;
        let expected = super::super::source_tick(&pl::clips(&app.state)[index], 0.5, app.state.project.ppq, app.state.tempo).unwrap();
        super::super::playback_request(&mut app, row, os_host::PlaybackRequest::Seek(0.5));
        assert_eq!(app.state.playlist.pos, expected, "muted Mixer capture must still control the song position");

        let render_live = |app: &App, instruments: &[(usize, os_engine::SharedInstrument)], seek: u64| {
            let project = crate::rack::play_project(&app.state);
            let mut library = os_engine::sample::SampleLibrary::new(None);
            let mut engine = os_engine::Engine::with_instruments(
                &project, &mut library, rate, os_engine::PlayMode::Song, instruments,
            );
            engine.seek_tick(seek);
            let mut output = vec![0.; 4096];
            engine.process(&mut output);
            output
        };
        let clock = Arc::new(Mutex::new(CaptureClock::default()));
        let ppq = u64::from(app.state.project.ppq);
        let time_map = app.state.project.tempo_map(app.state.tempo);
        let capture = &mut pl::arr_mut(&mut app.state).clips[index];
        capture.position = ppq as u32;
        capture.window = Some((250., 1500.));
        let seek = ppq + ppq / 2;
        let mix = render_live(&app, &[], seek);
        assert_eq!(mix, render_live(&app, &[(row, clock.clone())], seek));
        let clock = clock.lock().unwrap();
        let expected_frame = time_map.frame(seek, rate) - time_map.frame(ppq, rate) + u64::from(rate / 4);
        assert!(clock.frames[0].abs_diff(expected_frame) <= 1, "{:?}", clock.frames);
        assert!(clock.frames.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(clock.note_count, 0, "transport-only clips must not start audio voices");

        let project_path = folder.join("mixer-capture.lmn");
        app.save_to(project_path.clone());
        assert!(project_path.is_file(), "{:?}", app.state.message);
        let archive = app.state.project.channels[row].plugin_state.clone().unwrap();
        let source = app.state.project.channels[row].index;
        app.open(project_path);
        assert_eq!(app.state.project.channels[row].plugin_state.as_ref(), Some(&archive));
        assert!(pl::clips(&app.state)[index].muted);
        assert_eq!(super::super::open_link(&mut app, source), None);
        assert!(app.plugins.hosted[&row].ara_saved.is_some());

        // A short source that starts later in the song must retain its timing.
        // A longer clip routed elsewhere previously extended this WAV.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.state.playlist.wave_wait {
            assert!(std::time::Instant::now() < deadline, "Saved project loading timed out");
            app.tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let ppq = u32::from(app.state.project.ppq);
        let start_tick = ppq * 4;
        pl::arr_mut(&mut app.state).clips[original].position = start_tick;
        let source_length = pl::clips(&app.state)[original].length;
        let backing = pl::add_audio_clip_as(&mut app.state, wav.to_str().unwrap(), 9, 0, "Backing").unwrap();
        let backing_row = super::super::row(&app, backing).unwrap();
        app.state.project.channels[backing_row].mixer_track = 0;
        pl::arr_mut(&mut app.state).clips[backing].length = ppq * 64;
        let before = pl::clips(&app.state).to_vec();
        let expected_end = start_tick + source_length;
        let menu_selection = crate::mixer::MCmd::CaptureAra(insert, uid, true);
        assert_eq!(crate::mixer::run(&mut app, menu_selection), None);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.export.is_some() {
            assert!(std::time::Instant::now() < deadline, "Replacement capture timed out");
            app.export_tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let replacement = before.len();
        let clips = pl::clips(&app.state);
        assert!(clips[original].muted, "{:?}", app.state.message);
        assert!(!clips[backing].muted);
        assert!(!clips[replacement].muted);
        assert_eq!((clips[replacement].position, clips[replacement].end()), (start_tick, expected_end));
        let replacement_row = super::super::row(&app, replacement).unwrap();
        assert!(super::super::is(&app.state.project.channels[replacement_row]));
        assert_eq!(app.state.project.channels[replacement_row].mixer_track, 0);
        let path = std::path::Path::new(app.state.project.channels[replacement_row].sample_path.as_ref().unwrap());
        let sample = os_engine::sample::load_shared(path).unwrap();
        let map = app.state.project.tempo_map(app.state.tempo);
        let expected_frames = map.frame(u64::from(expected_end), sample.rate) - map.frame(u64::from(start_tick), sample.rate);
        assert!((sample.frames() as u64).abs_diff(expected_frames) <= 1);
        let after = clips.to_vec();
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), before);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), after);
        let save = os_flp::project::create(&app.state.project).unwrap();
        let reopened = os_flp::project::load(&save).unwrap();
        let loaded = &reopened.arrangement().unwrap().clips;
        // The writer orders the saved clips by time, so locate each by its source and position.
        for i in [original, backing, replacement] {
            let expected = &after[i];
            let found = loaded.iter().find(|clip| clip.source == expected.source
                && clip.position == expected.position && clip.track == expected.track).unwrap();
            assert_eq!(found.muted, expected.muted);
        }
        eprintln!("Verified replacement WAV: {} frames at {}; old capture end {} ticks, replacement {}..{}",
            sample.frames(), sample.rate, ppq * 64, start_tick, expected_end);
    }
}
