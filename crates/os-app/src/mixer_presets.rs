// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Portable Mixer presets. The native track model owns the settings shared by all Mixer views.
use crate::{
    app::{App, State},
    dialog::{Kind, Then},
    filedlg::{FileDlg, Mode},
    mixer::{self, ChannelCopy, FxReq, MCmd},
    playlist::{Cmd, PItem},
};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use os_model::{MixerTrack, Project, target::MAX_MIXER_INSERT};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const VISIBILITY: &str = "visible_mixer-state-presets";
const VERSION: u16 = 1;
const MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope { Mixer, Track(u16) }

impl Scope {
    fn label(self) -> &'static str {
        match self { Self::Mixer => "Mixer state", Self::Track(_) => "Mixer track state" }
    }

    fn extension(self) -> &'static str {
        match self { Self::Mixer => "mlmix", Self::Track(_) => "mltrack" }
    }

    fn folder(self) -> Result<PathBuf, String> {
        let root = os_paths::user_file("Mixer Presets").ok_or("The AQUILA profile folder is unavailable")?;
        Ok(root.join(match self { Self::Mixer => "Mixer States", Self::Track(_) => "Track States" }))
    }

    fn matches(self, path: &Path) -> bool {
        path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case(self.extension()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Faders { Current, Unity, Zero, Preserve }

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Command {
    Save(Scope, Faders, bool),
    Browse(Scope),
    Load(Scope, PathBuf),
}

pub(crate) fn items(scope: Scope) -> Vec<PItem> {
    if !crate::workspace_visibility::shown(VISIBILITY) { return Vec::new(); }
    let item = |label, command| PItem::new(label, Cmd::Mixer(MCmd::StatePreset(command)));
    let mut faders = vec![(Faders::Current, "Current fader levels"), (Faders::Unity, "Faders at unity (0 dB)")];
    if scope == Scope::Mixer {
        faders.extend([(Faders::Zero, "Faders at zero (minimum)"), (Faders::Preserve, "Leave destination faders unchanged")]);
    }
    let choices = faders.into_iter().map(|(faders, label)| {
        PItem::sub(label, vec![
            item("Include plugins and settings…", Command::Save(scope, faders, true)),
            item("Without plugins…", Command::Save(scope, faders, false)),
        ])
    }).collect();
    let mut quick: Vec<_> = scope.folder().ok().and_then(|dir| fs::read_dir(dir).ok()).into_iter().flatten()
        .filter_map(Result::ok).filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path()).filter(|path| scope.matches(path))
        .filter_map(|path| Some((path.file_stem()?.to_string_lossy().into_owned(), path)))
        .collect();
    quick.sort_by_cached_key(|(name, _)| (name.to_lowercase(), name.clone()));
    let mut quick: Vec<_> = quick.into_iter().map(|(name, path)| {
        PItem::new(name, Cmd::Mixer(MCmd::StatePreset(Command::Load(scope, path))))
    }).collect();
    if quick.is_empty() { quick.push(PItem::not_yet("No saved states")); }
    vec![
        PItem::sub(if scope == Scope::Mixer { "Save mixer state" } else { "Save mixer track state" }, choices),
        item(if scope == Scope::Mixer { "Load mixer state from file…" } else { "Load mixer track state from file…" }, Command::Browse(scope)),
        PItem::sub(if scope == Scope::Mixer { "Saved mixer states" } else { "Saved mixer track states" }, quick),
    ]
}

pub(crate) fn run(app: &mut App, command: Command) -> Option<String> {
    let (scope, save) = match command {
        Command::Save(scope, faders, plugins) => (scope, Some((faders, plugins))),
        Command::Browse(scope) => (scope, None),
        Command::Load(scope, path) => {
            file_done(app, scope, None, path);
            return None;
        }
    };
    let result = (|| -> Result<(), String> {
        let dir = scope.folder()?;
        fs::create_dir_all(&dir).map_err(|error| format!("Could not create the preset folder: {error}"))?;
        let title = format!("{} {}", if save.is_some() { "Save" } else { "Load" }, scope.label().to_lowercase());
        let mut dlg = FileDlg::new(if save.is_some() { Mode::Save } else { Mode::Open }, &title, scope.extension(), Then::MixerPreset(scope, save))
            .filter(scope.label(), &[scope.extension()]).start(Some(&dir));
        if save.is_some() {
            let name = match scope {
                Scope::Mixer => app.state.path.as_deref().and_then(Path::file_stem)
                    .map_or_else(|| "Mixer State".into(), |name| name.to_string_lossy().into_owned()),
                Scope::Track(track) => mixer::name(&app.state, track),
            };
            let name = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
            dlg = dlg.name(&format!("{}.{}", name.trim().trim_end_matches('.'), scope.extension()));
        }
        app.file_dialog(dlg);
        Ok(())
    })();
    result.err()
}

pub(crate) fn file_done(app: &mut App, scope: Scope, save: Option<(Faders, bool)>, path: PathBuf) {
    let result = match save {
        Some((faders, plugins)) => capture(app, scope, faders, plugins).and_then(|preset| write(&path, &preset)).map(|()| Vec::new()),
        None => read(&path).and_then(|preset| apply(app, scope, preset)),
    };
    match result {
        Ok(missing) => {
            let action = if save.is_some() { "Saved" } else { "Loaded" };
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let warning = if missing.is_empty() { String::new() } else {
                format!(". Plug-in settings kept for unavailable effects: {}", missing.join(", "))
            };
            app.say(format!("{action} {name}{warning}"));
            app.invalidate();
        }
        Err(error) => app.tell(Kind::Error, "Mixer preset", vec![(error, false)]),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Layout {
    regular: u8,
    traditional: u8,
    full_size: u8,
    vintage: u8,
    rack_width: f32,
    rack_comfortable: bool,
    rack_min_height: BTreeMap<u16, f32>,
    collapsed: BTreeSet<u16>,
}

impl Layout {
    pub(crate) fn now(s: &State) -> Self {
        let m = &s.mixer;
        Self { regular: m.layout, traditional: m.traditional_layout, full_size: m.full_size,
            vintage: m.vintage_layout, rack_width: m.rack_width, rack_comfortable: m.rack_comfortable,
            rack_min_height: m.rack_min_height.clone(),
            collapsed: s.project.mixer.iter().filter(|track| m.collapsed_sections.contains(&track.runtime_id))
                .map(|track| track.index).collect() }
    }

    pub(crate) fn put(self, s: &mut State) {
        mixer::set_regular_layout(s, self.regular);
        let collapsed = s.project.mixer.iter().filter(|track| self.collapsed.contains(&track.index))
            .map(|track| track.runtime_id).collect();
        let m = &mut s.mixer;
        m.traditional_layout = mixer::restored_traditional(self.traditional);
        m.full_size = self.full_size.min(mixer::FULL_SIZES.len() as u8 - 1);
        m.vintage_layout = if self.vintage == mixer::WIDE { mixer::WIDE } else { mixer::TRADITIONAL };
        m.rack_width = self.rack_width.clamp(96., 320.);
        m.rack_comfortable = self.rack_comfortable;
        m.rack_min_height = self.rack_min_height;
        m.collapsed_sections = collapsed;
        m.section_motion = Default::default();
        m.rack_auto_width.clear();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TrackState {
    channel: ChannelCopy,
    input: Option<String>,
    incoming: Vec<(u16, Option<f64>)>,
    input_order: Vec<u16>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ChannelRoute {
    id: u16,
    name: Option<String>,
    track: u16,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Contents {
    Mixer {
        inserts: u16,
        tracks: Vec<TrackState>,
        channels: Vec<ChannelRoute>,
        layout: Layout,
        console: os_model::AnalogConsole,
        desk: Option<os_model::ConsoleDesk>,
        bypass: Option<bool>,
    },
    Track { track: Box<TrackState> },
}

#[derive(Debug, Serialize, Deserialize)]
struct Preset {
    version: u16,
    faders: Faders,
    plugins: bool,
    contents: Contents,
}

fn flush(app: &mut App) {
    app.mixer_tick();
    app.params_tick();
    app.store_builtin_states();
}

fn capture(app: &mut App, scope: Scope, faders: Faders, plugins: bool) -> Result<Preset, String> {
    flush(app);
    let indices: Vec<_> = match scope {
        Scope::Mixer => app.state.project.mixer.iter().filter(|m| !m.clip_fx && m.index <= mixer::inserts(&app.state))
            .map(|m| m.index).collect(),
        Scope::Track(n) => vec![n],
    };
    let s = &app.state;
    let solo = s.mixer.solo.as_ref().filter(|(keep, _)| mixer::audible_set(s, keep));
    let mut project = s.project.clone();
    if plugins {
        crate::project_plugins::store_mixer_slots(&mut project, &app.plugins, &indices)?;
    }
    let capture_track = |n| -> Result<TrackState, String> {
        let mut channel = mixer::channel_copy(s, n).filter(|c| !c.track.clip_fx && n <= mixer::inserts(s))
            .ok_or("Select a Mixer track")?;
        if plugins {
            channel.track = project.mixer.iter().find(|track| track.index == n).ok_or("Select a Mixer track")?.clone();
        } else {
            channel.track.slots.fill(None);
            channel.track.slot_on.fill(true);
            channel.track.slot_mix.fill(1.0);
            channel.track.slot_names.fill(None);
            channel.track.slot_colors.fill(None);
            channel.track.slot_icons.fill(None);
            channel.modulation.clear();
        }
        if let Some((_, before)) = solo && let Some((_, enabled)) = before.iter().find(|(id, _)| *id == n) {
            channel.track.enabled = *enabled;
        }
        channel.track.volume = match faders {
            Faders::Current => channel.track.volume,
            Faders::Unity => Some(0.8),
            Faders::Zero => Some(0.0),
            Faders::Preserve => None,
        };
        let input = s.mixer.recording.inputs.get(&n).map(crate::capture::Input::key);
        let incoming = project.mixer.iter().filter(|m| !m.clip_fx && m.index <= mixer::inserts(s) && m.routes.contains(&n))
            .map(|m| (m.index, send_level(m, n))).collect();
        Ok(TrackState { channel, input, incoming, input_order: mixer::mixer_inputs(&project, n) })
    };
    let contents = match scope {
        Scope::Mixer => Contents::Mixer {
            inserts: mixer::inserts(s),
            tracks: indices.into_iter().map(capture_track).collect::<Result<_, _>>()?,
            channels: project.channels.iter().filter(|c| indices_contains(s, c.mixer_track))
                .map(|c| ChannelRoute { id: c.index, name: c.name.clone(), track: c.mixer_track }).collect(),
            layout: Layout::now(s), console: project.analog_console, desk: project.console_desk,
            bypass: plugins.then_some(s.mixer.all_fx_bypassed),
        },
        Scope::Track(n) => Contents::Track { track: Box::new(capture_track(n)?) },
    };
    Ok(Preset { version: VERSION, faders, plugins, contents })
}

fn indices_contains(s: &State, n: u16) -> bool {
    n <= mixer::inserts(s) && mixer::track(s, n).is_some_and(|track| !track.clip_fx)
}

pub(crate) fn send_level(track: &MixerTrack, dst: u16) -> Option<f64> {
    track.send_levels.iter().find_map(|&(n, level)| (n == dst).then_some(level))
}

fn write(path: &Path, preset: &Preset) -> Result<(), String> {
    let save = || -> io::Result<()> {
        let parent = path.parent().ok_or_else(|| io::Error::other("Choose a preset folder"))?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        let writer = BufWriter::new(temp.as_file_mut());
        let mut gzip = GzEncoder::new(writer, Compression::fast());
        serde_json::to_writer(&mut gzip, preset)?;
        gzip.finish()?.flush()?;
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|e| e.error)?;
        Ok(())
    };
    save().map_err(|error| format!("Could not save the Mixer preset: {error}"))
}

fn read(path: &Path) -> Result<Preset, String> {
    let file = File::open(path).map_err(|error| format!("Could not open the Mixer preset: {error}"))?;
    let mut content = BufReader::new(GzDecoder::new(file).take(MAX_BYTES + 1));
    let preset = serde_json::from_reader(&mut content).map_err(|error| format!("Could not read the Mixer preset: {error}"))?;
    if content.get_ref().limit() == 0 { return Err("The Mixer preset is too large".into()); }
    Ok(preset)
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Snapshot {
    modulation: Vec<os_model::modulation::Plugin>,
    tracks: Vec<MixerTrack>,
    channels: Vec<(u16, u16)>,
    inputs: HashMap<u16, crate::capture::Input>,
    armed: BTreeSet<u16>,
    layout: Layout,
    console: os_model::AnalogConsole,
    desk: Option<os_model::ConsoleDesk>,
    bypass: bool,
    solo: Option<(Vec<u16>, Vec<(u16, bool)>)>,
}

impl Snapshot {
    pub(crate) fn now(s: &State) -> Self {
        Self {
            modulation:s.project.plugin_modulation.clone(),
            tracks: s.project.mixer.clone(),
            channels: s.project.channels.iter().map(|c| (c.index, c.mixer_track)).collect(),
            inputs: s.mixer.recording.inputs.clone(), armed: s.mixer.recording.armed.clone(),
            layout: Layout::now(s), console: s.project.analog_console, desk: s.project.console_desk.clone(),
            bypass: s.mixer.all_fx_bypassed,
            solo: s.mixer.solo.clone(),
        }
    }

    pub(crate) fn put(self, s: &mut State) {
        for old in &s.session.project.mixer {
            let next = self.tracks.get(usize::from(old.index)).filter(|n| n.index == old.index);
            for (slot, effect) in old.slots.iter().enumerate() {
                if effect.as_ref() != next.and_then(|n| n.slots[slot].as_ref()) {
                    s.mixer.pending.push(FxReq::Delete { track: old.index, slot: slot as u8 });
                }
            }
        }
        s.project.mixer = self.tracks;
        s.project.plugin_modulation=self.modulation;
        let channels: HashMap<_, _> = self.channels.into_iter().collect();
        for channel in &mut s.project.channels {
            if let Some(&track) = channels.get(&channel.index) { channel.mixer_track = track; }
        }
        s.mixer.recording.inputs = self.inputs;
        s.mixer.recording.armed = self.armed;
        self.layout.put(s);
        s.project.analog_console = self.console;
        s.project.console_desk = self.desk;
        s.mixer.all_fx_bypassed = self.bypass;
        let last = mixer::inserts(s);
        s.selected_mixer = s.selected_mixer.min(last);
        s.mixer.sel.retain(|&n| n <= last);
        s.mixer.solo = self.solo;
        crate::attached_mixer::clear(s);
        s.piano.dirty = true;
    }
}

fn validate_track(state: &TrackState) -> Result<(), String> {
    let track = &state.channel.track;
    let level = |v: f64| (0.0..=1.0).contains(&v);
    let routes: BTreeSet<_> = track.routes.iter().copied().collect();
    let levels: BTreeSet<_> = track.send_levels.iter().map(|&(n, _)| n).collect();
    if track.clip_fx || track.index > MAX_MIXER_INSERT || routes.len() != track.routes.len()
        || levels.len() != track.send_levels.len() || routes.contains(&track.index)
        || routes.iter().any(|&n| n > MAX_MIXER_INSERT)
        || track.send_levels.iter().any(|(n, v)| !routes.contains(n) || !level(*v))
        || !track.volume.is_none_or(level)
        || track.slot_mix.iter().any(|&v| !level(v))
        || track.rack_strip.as_ref().is_some_and(|strip| strip.slot >= 64)
        || state.channel.names.keys().any(|&slot| slot >= 64)
        || state.input_order.windows(2).any(|pair| pair[0] >= pair[1])
        || state.incoming.iter().any(|&(n, v)| n == 0 || n > MAX_MIXER_INSERT || n == track.index || !v.is_none_or(level))
        || state.input.as_deref().is_some_and(|key| crate::capture::Input::parse(key).is_none())
    {
        return Err("The preset contains invalid Mixer track settings".into());
    }
    Ok(())
}

pub(crate) fn set_send(track: &mut MixerTrack, dst: u16, connection: Option<Option<f64>>) {
    if let Some(level) = connection {
        if !track.routes.contains(&dst) { track.routes.push(dst); }
        track.send_levels.retain(|&(n, _)| n != dst);
        if let Some(value) = level { track.send_levels.push((dst, value)); }
    } else {
        track.routes.retain(|&n| n != dst);
        track.send_levels.retain(|&(n, _)| n != dst);
    }
}

/// Incoming ports are ordinals. Keep their source insert when copying to a different graph.
pub(crate) fn remap_ports(track: &mut MixerTrack, before: &[u16], after: &[u16]) {
    if before == after { return; }
    let port = |number: usize| number.checked_sub(1).and_then(|i| before.get(i))
        .and_then(|source| after.iter().position(|n| n == source)).map_or(0, |i| i + 1);
    for slot in track.slots.iter_mut().flatten() {
        if slot.name == crate::plugins::EQ_FILE_NAME {
            use os_engine::effects::eq::routed::{set_sidechain_port, sidechain_port};
            let old = sidechain_port(&slot.state);
            if port(old) != old { set_sidechain_port(&mut slot.state, port(old)); }
        } else if slot.name == os_flp::wrapper::WRAPPER {
            for (bus, old) in os_flp::wrapper::input_ports(&slot.state).into_iter().enumerate() {
                if old > 0 && port(old as usize) != old as usize
                    && let Some(state) = os_flp::wrapper::set_explicit_input_port(&slot.state, bus, port(old as usize) as i32)
                {
                    slot.state = state;
                }
            }
        }
    }
}

pub(crate) fn routes_are_valid(tracks: &[MixerTrack]) -> bool {
    let mut indegree = vec![0usize; tracks.len()];
    for &dst in tracks.iter().flat_map(|t| t.routes.iter()) {
        let Some(count) = indegree.get_mut(usize::from(dst)) else { return false; };
        *count += 1;
    }
    let mut ready: Vec<_> = indegree.iter().enumerate().filter_map(|(i, &n)| (n == 0).then_some(i)).collect();
    let mut seen = 0;
    while let Some(i) = ready.pop() {
        seen += 1;
        for &dst in &tracks[i].routes {
            let j = usize::from(dst);
            indegree[j] -= 1;
            if indegree[j] == 0 { ready.push(j); }
        }
    }
    seen == tracks.len()
}

pub(crate) fn input_order(tracks: &[MixerTrack]) -> Vec<Vec<u16>> {
    let mut inputs = vec![Vec::new(); tracks.len()];
    for track in tracks.iter().filter(|track| track.index != 0) {
        for &dst in &track.routes {
            if let Some(list) = inputs.get_mut(usize::from(dst)) { list.push(track.index); }
        }
    }
    inputs
}

fn channel_assignments(project: &Project, routes: &[ChannelRoute]) -> Vec<(u16, u16)> {
    project.channels.iter().map(|channel| {
        let suitable = |route: &&ChannelRoute| route.name == channel.name;
        let matched = routes.iter().find(|route| suitable(route) && route.id == channel.index).or_else(|| {
            channel.name.as_ref()?;
            let mut matching = routes.iter().filter(suitable);
            let one = matching.next()?;
            (matching.next().is_none() && project.channels.iter().filter(|c| c.name == channel.name).count() == 1)
                .then_some(one)
        });
        let private = project.clip_fx_channels.contains(&channel.index);
        (channel.index, matched.filter(|_| !private).map_or(channel.mixer_track, |route| route.track))
    }).collect()
}

fn apply(app: &mut App, scope: Scope, preset: Preset) -> Result<Vec<String>, String> {
    apply_to(app, scope, preset, None)
}

pub(crate) fn drag_track(app: &mut App, from: u16, to: u16, faders: Faders, plugins: bool) -> Option<String> {
    let targets = mixer::targets(&app.state, to).into_iter().filter(|&n| n != from).collect::<Vec<_>>();
    if targets.is_empty() { return None; }
    let count = targets.len();
    Some(match capture(app, Scope::Track(from), faders, plugins)
        .and_then(|preset| apply_to(app, Scope::Track(to), preset, Some(targets))) {
        Ok(missing) if missing.is_empty() => format!("Copied Mixer track state to {count} track(s)"),
        Ok(missing) => format!("Copied Mixer track state; settings retained for unavailable effects: {}", missing.join(", ")),
        Err(error) => error,
    })
}

fn apply_to(app: &mut App, scope: Scope, preset: Preset, targets: Option<Vec<u16>>) -> Result<Vec<String>, String> {
    if preset.version != VERSION { return Err("This Mixer preset uses an unsupported format version".into()); }
    if app.audio_rec.is_some() || app.state.rec.recording() || !app.state.mixer.recording.live.is_empty() {
        return Err("Stop recording before loading a Mixer preset".into());
    }
    if app.export.is_some() { return Err("Wait for the export before loading a Mixer preset".into()); }
    let (last, entries, mixer_settings) = match (scope, preset.contents) {
        (Scope::Mixer, Contents::Mixer { inserts, tracks, channels, layout, console, desk, bypass }) => {
            let saved: BTreeSet<_> = tracks.iter().map(|state| state.channel.track.index).collect();
            if inserts > MAX_MIXER_INSERT || saved.len() != tracks.len() || !saved.contains(&0)
                || saved.iter().any(|&n| n > inserts) || channels.iter().any(|channel| !saved.contains(&channel.track))
                || !layout.rack_width.is_finite() || layout.rack_width <= 0.0
                || layout.rack_min_height.iter().any(|(&n, &h)| n > MAX_MIXER_INSERT || !h.is_finite() || h <= 0.0)
            {
                return Err("The preset contains an invalid Mixer layout".into());
            }
            (inserts, tracks.into_iter().map(|state| (state.channel.track.index, state)).collect::<Vec<_>>(),
                Some((channels, layout, console, desk, bypass)))
        }
        (Scope::Track(target), Contents::Track { track }) => {
            let targets = targets.unwrap_or_else(|| vec![target]);
            if targets.is_empty() || targets.iter().any(|&n| !indices_contains(&app.state, n)) { return Err("Select an existing Mixer track".into()); }
            if targets.iter().any(|&n| (n == 0) != (track.channel.track.index == 0)) {
                return Err("Use a Master preset on Master and an insert preset on a Mixer insert".into());
            }
            (mixer::inserts(&app.state), targets.into_iter().map(|n| (n, (*track).clone())).collect(), None)
        }
        _ => return Err(format!("Choose a {} preset", scope.label().to_lowercase())),
    };
    for (_, entry) in &entries { validate_track(entry)?; }

    let s = &app.state;
    let existing = mixer::inserts(s);
    for (target, entry) in &entries {
        if mixer::locked(s, *target) { return Err(mixer::LOCK_MESSAGE.into()); }
        if *target <= existing && !indices_contains(s, *target) {
            return Err(format!("Mixer insert {target} is reserved for clip effects in this project"));
        }
        if entry.channel.track.routes.iter().any(|&dst| dst > last.max(existing) || dst == *target) {
            return Err("This preset sends to a missing insert or to its own destination track".into());
        }
    }

    flush(app);
    let mut before = Snapshot::now(&app.state);
    let mut next = before.clone();
    if let Some((keep, original)) = next.solo.take() && mixer::audible_set(&app.state, &keep) {
        for (id, enabled) in original {
            if let Some(track) = next.tracks.get_mut(usize::from(id)) { track.enabled = enabled; }
        }
    }
    if last > existing {
        let mut hidden = next.tracks.pop().ok_or("This project has no Mixer")?;
        for n in existing + 1..=last {
            next.tracks.push(MixerTrack::new(n));
        }
        hidden.index = last + 1;
        next.tracks.push(hidden);
    }
    let mut saved_inputs = BTreeMap::new();
    let mut replacing = BTreeSet::new();
    for (n, state) in entries {
        let TrackState { mut channel, input, incoming, input_order } = state;
        channel.settle();
        let ChannelCopy { mut track, modulation, .. } = channel;
        let destination = next.tracks.get_mut(usize::from(n)).filter(|dst| dst.index == n).ok_or("Select an existing Mixer insert")?;
        track.index = n;
        track.runtime_id = destination.runtime_id;
        track.origin = destination.origin;
        if preset.faders == Faders::Preserve && n <= existing { track.volume = destination.volume; }
        if preset.plugins {
            next.modulation.retain(|p|!matches!(p.owner,os_model::modulation::Owner::Effect(t,_)if t==n));
            next.modulation.extend(modulation.into_iter().map(|mut p|{if let os_model::modulation::Owner::Effect(_,k)=p.owner{p.owner=os_model::modulation::Owner::Effect(n,k);}p.sanitize();p}));
            replacing.insert(n);
            saved_inputs.insert(n, input_order);
        } else {
            track.slots = std::mem::replace(&mut destination.slots, std::array::from_fn(|_| None));
            track.slot_names = std::mem::replace(&mut destination.slot_names, std::array::from_fn(|_| None));
            track.slot_colors = destination.slot_colors;
            track.slot_icons = std::mem::replace(&mut destination.slot_icons, std::array::from_fn(|_| None));
            track.slot_on = destination.slot_on;
            track.slot_mix = destination.slot_mix;
            track.slots_enabled = destination.slots_enabled;
            track.parametric_pre = destination.parametric_pre;
            track.rack_strip = destination.rack_strip.take();
        }
        *destination = track;

        let input = input.as_deref().and_then(crate::capture::Input::parse);
        if next.inputs.get(&n) != input.as_ref() {
            next.armed.remove(&n);
            next.inputs.remove(&n);
            next.inputs.extend(input.map(|input| (n, input)));
        }
        if matches!(scope, Scope::Track(_)) {
            let incoming: BTreeMap<_, _> = incoming.into_iter().collect();
            if incoming.keys().any(|&src| src > existing || src == n || !indices_contains(&app.state, src)) {
                return Err("An incoming send in this preset needs a different Mixer insert".into());
            }
            for source in next.tracks.iter_mut().filter(|src| src.index != 0 && src.index != n && src.index <= existing && !src.clip_fx) {
                let connection = incoming.get(&source.index).copied();
                if connection != source.routes.contains(&n).then(|| send_level(source, n)) {
                    set_send(source, n, connection);
                }
            }
        }
    }
    if let Some((channels, layout, console, desk, bypass)) = mixer_settings {
        next.channels = channel_assignments(&app.state.project, &channels);
        next.layout = layout;
        next.console = console;
        next.desk = desk;
        next.bypass = bypass.unwrap_or(next.bypass);
    }
    if !crate::plugin_modulation::fits(&next.modulation){return Err(crate::plugin_modulation::CAPACITY_MESSAGE.into());}
    if !routes_are_valid(&next.tracks) {
        return Err("The preset routing would create a feedback loop or an invalid send".into());
    }

    let old_inputs = input_order(&before.tracks);
    let new_inputs = input_order(&next.tracks);
    let mut affected = replacing.clone();
    for (i, (old, new)) in before.tracks.iter().zip(&next.tracks).take(usize::from(existing) + 1).enumerate() {
        let route_changed = old.routes != new.routes || old.send_levels != new.send_levels;
        let inputs_changed = old_inputs[i] != new_inputs[i];
        if (route_changed || inputs_changed) && mixer::locked(&app.state, old.index) {
            return Err(mixer::LOCK_MESSAGE.into());
        }
        if inputs_changed { affected.insert(old.index); }
    }
    let mut project = app.state.project.clone();
    crate::project_plugins::store_mixer_slots(&mut project, &app.plugins, &affected.into_iter().collect::<Vec<_>>())?;
    before.tracks = project.mixer;
    for (i, track) in next.tracks.iter_mut().enumerate() {
        let n = track.index;
        let old_index = if i == new_inputs.len() - 1 { Some(before.tracks.len() - 1) } else { (n <= existing).then_some(i) };
        if !replacing.contains(&n) && let Some(old) = old_index.and_then(|index| before.tracks.get(index)) {
            track.slots = old.slots.clone();
        }
        let ports = saved_inputs.get(&n).map(Vec::as_slice)
            .or_else(|| old_index.and_then(|index| old_inputs.get(index)).map(Vec::as_slice)).unwrap_or_default();
        remap_ports(track, ports, &new_inputs[i]);
    }
    let s = &mut app.state;
    s.project.mixer = before.tracks.clone();
    let label = if scope == Scope::Mixer { "Load Mixer state" } else { "Load Mixer track state" };
    crate::history::record(s, label, crate::history::Snap::MixerState(Box::new(before)));
    next.put(s);
    app.mixer_tick();
    app.sync_effects();
    app.sync_wrapped();
    app.sync_native();
    crate::mixer::close_locked_editors(app);
    let mut missing = BTreeSet::new();
    for n in replacing {
        let Some(track) = mixer::track(&app.state, n) else { continue };
        for (slot, state) in track.slots.iter().enumerate() {
            let Some(state) = state else { continue };
            let key = crate::plugins::fx_key(n, slot as u8);
            if let Some(name) = app.missing.wrapped.get(&key) {
                missing.insert(name.clone());
            } else if app.fx_failed.contains(&key) || app.native_failed.contains(&key) {
                missing.insert(state.name.clone());
            }
        }
    }
    Ok(missing.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dialog::{Body, Reply}, mixer::MHit};
    use os_model::SlotPlugin;

    fn app() -> App {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.plugins = crate::plugins::Plugins::builtins();
        app
    }

    fn edit(app: &mut App, n: u16) -> &mut MixerTrack {
        mixer::track_mut(&mut app.state, n).unwrap()
    }

    fn track(app: &App, n: u16) -> &MixerTrack {
        mixer::track(&app.state, n).unwrap()
    }

    fn live_eq(app: &mut App, n: u16, k: u8) -> Vec<u8> {
        use lemon_parametric_eq_2::params;
        let mut flat = params::default_state();
        edit(app, n).slots[usize::from(k)] = Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: crate::plugins::EQ_FILE_NAME.into(), state: flat.clone() });
        app.sync_effects();
        params::set_field(&mut flat, 1, -630);
        let key = crate::plugins::fx_key(n, k);
        assert!(app.plugins.set_state(key, &params::plugin_state_from_fl(&flat)));
        app.plugins.eq_file_state(key).unwrap()
    }

    #[test]
    fn mixer_presets_whole_file_restores_live_plugins_layout_and_routes() {
        let mut app = app();
        let eq = live_eq(&mut app, 2, 0);
        let track2 = edit(&mut app, 2);
        track2.name = Some("Lead vocal".into());
        track2.volume = Some(0.63);
        track2.pan = Some(-0.12);
        track2.strip = [1800, 22833, 870, 3200, 17600, 4, 2];
        track2.deess = Some(8000);
        track2.tune = [21000, 1, 2, 1];
        track2.tune_enabled = true;
        track2.tame_hard = true;
        track2.separator = true;
        track2.separator_name = Some("Vocals".into());
        track2.slot_mix[0] = 0.71;
        set_send(track2, 4, Some(Some(0.0)));
        let separator_id = track2.runtime_id;
        mixer::set_slot_appearance(&mut app.state, 2, 0, mixer::SlotAppearance {
            label: Some("Lead EQ".into()), color: Some(os_model::Rgb::new(30, 120, 200)), icon: Some("Wave".into()),
        });
        app.state.mixer.collapsed_sections.insert(separator_id);
        app.state.mixer.full_size = 5;
        mixer::set_regular_layout(&mut app.state, mixer::WIDE);
        app.state.project.analog_console.enabled = true;
        app.state.project.channels[0].mixer_track = 4;
        let before_fx = edit(&mut app, 4);
        before_fx.slots[0] = Some(SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: crate::plugins::EQ_FILE_NAME.into(), state: eq.clone() });
        os_engine::effects::eq::routed::set_sidechain_port(&mut before_fx.slots[0].as_mut().unwrap().state, 1);
        app.sync_effects();
        let saved = capture(&mut app, Scope::Mixer, Faders::Current, true).unwrap();
        let source_track = track(&app, 2).clone();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Vocals.mlmix");
        write(&file, &saved).unwrap();

        edit(&mut app, 5).volume = Some(0.22);
        app.state.mixer.collapsed_sections.clear();
        app.state.mixer.full_size = 0;
        mixer::set_regular_layout(&mut app.state, crate::rack_mixer::VIEW);
        app.state.project.analog_console.enabled = false;
        app.state.project.channels[0].mixer_track = 0;
        let changed = edit(&mut app, 2);
        changed.strip = [0; 7];
        changed.volume = Some(0.1);
        set_send(changed, 4, None);
        let destination_layout = Layout::now(&app.state);
        apply(&mut app, Scope::Mixer, read(&file).unwrap()).unwrap();
        assert_eq!(track(&app, 2), &source_track);
        assert_eq!(app.state.project.channels[0].mixer_track, 4);
        assert_eq!(app.state.mixer.layout, mixer::WIDE);
        assert_eq!(app.state.mixer.full_size, 5);
        assert!(app.state.mixer.collapsed_sections.contains(&separator_id));
        assert!(app.state.project.analog_console.enabled);
        assert_eq!(crate::project_plugins::slot_ports(&app.state.project, 4, 0).1, 1);
        assert_eq!(app.plugins.eq_file_state(crate::plugins::fx_key(2, 0)), Some(eq));
        assert_eq!(mixer::slot_name(&app.state, 2, 0).as_deref(), Some("Lead EQ"));

        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(track(&app, 2).volume, Some(0.1));
        assert_eq!(Layout::now(&app.state), destination_layout);
        assert_eq!(app.state.project.channels[0].mixer_track, 0);
        crate::history::redo(&mut app.state).unwrap();
        app.mixer_tick();
        app.sync_effects();
        assert_eq!(track(&app, 2), &source_track);
        let project = dir.path().join("Restored mixer.lmn");
        app.save_to(project.clone());
        let mut reopened = super::tests::app();
        reopened.open(project);
        assert_eq!(track(&reopened, 2).strip, source_track.strip);
        assert_eq!(track(&reopened, 2).tune, source_track.tune);
        assert_eq!(send_level(track(&reopened, 2), 4), Some(0.0));
        assert_eq!(mixer::slot_name(&reopened.state, 2, 0).as_deref(), Some("Lead EQ"));
    }

    #[test]
    fn mixer_presets_fader_modes_and_plugin_exclusion_preserve_existing_chains() {
        let mut app = app();
        live_eq(&mut app, 2, 0);
        edit(&mut app, 2).volume = Some(0.57);
        edit(&mut app, 2).strip[1] = 11800;
        let presets: Vec<_> = [Faders::Current, Faders::Unity, Faders::Zero, Faders::Preserve].into_iter()
            .map(|fader| capture(&mut app, Scope::Mixer, fader, false).unwrap()).collect();
        let effect = crate::plugins::fx_key(2, 0);
        let prior = app.plugins.eq_file_state(effect).unwrap();
        let instance = app.plugins.hosted[&effect].plugin.clone();
        for (preset, level) in presets.into_iter().zip([0.57, 0.8, 0.0, 0.33]) {
            edit(&mut app, 2).volume = Some(0.33);
            edit(&mut app, 2).strip[1] = 0;
            apply(&mut app, Scope::Mixer, preset).unwrap();
            assert_eq!(track(&app, 2).volume, Some(level));
            assert_eq!(track(&app, 2).strip[1], 11800);
            assert_eq!(app.plugins.eq_file_state(effect), Some(prior.clone()));
            assert!(std::sync::Arc::ptr_eq(&instance, &app.plugins.hosted[&effect].plugin));
        }
    }

    #[test]
    fn mixer_presets_track_copy_rebinds_sidechain_and_undoes_atomically() {
        let mut app = app();
        let eq = live_eq(&mut app, 2, 0);
        set_send(edit(&mut app, 1), 2, Some(Some(0.0)));
        set_send(edit(&mut app, 2), 5, Some(Some(0.33)));
        let slot = edit(&mut app, 2).slots[0].as_mut().unwrap();
        slot.state = eq;
        os_engine::effects::eq::routed::set_sidechain_port(&mut slot.state, 1);
        edit(&mut app, 3).slots_enabled = false;
        edit(&mut app, 3).volume = Some(0.3);
        let saved = capture(&mut app, Scope::Track(2), Faders::Unity, true).unwrap();
        let target = Scope::Track(3);
        let prior = track(&app, 3).clone();
        apply(&mut app, target, saved).unwrap();
        assert_eq!(track(&app, 3).volume, Some(0.8));
        assert_eq!(send_level(track(&app, 3), 5), Some(0.33));
        assert_eq!(send_level(track(&app, 1), 3), Some(0.0));
        assert_eq!(crate::project_plugins::slot_ports(&app.state.project, 3, 0).1, 1);
        assert!(app.plugins.hosted.contains_key(&crate::plugins::fx_key(3, 0)));
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(track(&app, 3), &prior);
        assert!(!track(&app, 1).routes.contains(&3));
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(track(&app, 3).volume, Some(0.8));

        let saved = capture(&mut app, Scope::Track(2), Faders::Current, false).unwrap();
        let before = Snapshot::now(&app.state);
        assert!(apply(&mut app, Scope::Track(5), saved).is_err());
        assert_eq!(Snapshot::now(&app.state), before);
    }

    #[test]
    fn mixer_presets_shared_menus_dialogs_quick_load_and_visibility() {
        crate::settings_file::set_flag(VISIBILITY, true);
        let mut app = app();
        crate::dialog::fake::live(true);
        let scope = Scope::Track(2);
        let path = scope.folder().unwrap().join(format!("Zz Vocal {}.mltrack", std::process::id()));
        let whole_path = Scope::Mixer.folder().unwrap().join(format!("Zz Desk {}.mlmix", std::process::id()));
        let save = |scope| Cmd::Mixer(MCmd::StatePreset(Command::Save(scope, Faders::Current, false)));
        for (scope, path) in [(scope, &path), (Scope::Mixer, &whole_path)] {
            crate::playlist::run(&mut app, save(scope));
            let Body::File(file) = &app.state.dialogs.last().unwrap().body else { panic!("Save dialog") };
            assert_eq!(file.dir, scope.folder().unwrap());
            app.answer(Reply::File(Some(path.clone())));
            assert!(path.is_file());
            crate::playlist::run(&mut app, Cmd::Mixer(MCmd::StatePreset(Command::Browse(scope))));
            let Body::File(file) = &app.state.dialogs.last().unwrap().body else { panic!("Load dialog") };
            assert_eq!(file.dir, scope.folder().unwrap());
            app.answer(Reply::File(None));
        }
        for layout in [mixer::WIDE, mixer::TRADITIONAL, crate::rack_mixer::VIEW] {
            mixer::set_regular_layout(&mut app.state, layout);
            mixer::hit(&mut app, MHit::Options);
            let menu = app.state.playlist.popup.take().unwrap();
            assert!(menu.items.iter().all(|item| !matches!(item.cmd, Cmd::Mixer(MCmd::StatePreset(_)))),
                "preset commands stay grouped instead of filling the root menu");
            let presets = &menu.items.iter().find(|i| i.label == "Mixer presets").unwrap().children;
            let faders = &presets.iter().find(|i| i.label == "Save mixer state").unwrap().children;
            assert_eq!(faders.len(), 4);
            assert!(faders.iter().all(|item| item.children.len() == 2));
            assert!(mixer::right(&mut app, MHit::Strip(2)));
            let menu = app.state.playlist.popup.take().unwrap();
            assert!(menu.items.iter().all(|item| !matches!(item.cmd, Cmd::Mixer(MCmd::StatePreset(_)))),
                "track preset commands stay in their submenu");
            assert!(menu.items.iter().any(|item| item.label == "Copy"));
            let presets = &menu.items.iter().find(|i| i.label == "Track presets").unwrap().children;
            let faders = &presets.iter().find(|i| i.label == "Save mixer track state").unwrap().children;
            assert_eq!(faders.len(), 2);
            assert!(faders.iter().all(|item| item.children.len() == 2));
            let quick = &presets.iter().find(|i| i.label == "Saved mixer track states").unwrap().children;
            let pick = Cmd::Mixer(MCmd::StatePreset(Command::Load(scope, path.clone())));
            assert!(quick.iter().any(|item| item.cmd == pick));
            edit(&mut app, 2).strip[4] = 20000;
            app.state.playlist.popup = Some(menu);
            crate::native_key_press(&mut app, &winit::keyboard::Key::Character("z".into()),
                Some(winit::keyboard::KeyCode::KeyV), winit::keyboard::ModifiersState::empty(), false, false);
            let path = crate::menu_keys::selected_path(&app).expect("saved state selected by letter");
            let mut rows = app.state.playlist.popup.as_ref().unwrap().items.as_slice();
            for &i in &path[..path.len()-1] { rows = &rows[i].children; }
            assert_eq!(rows[*path.last().unwrap()].cmd, pick);
            crate::native_key_press(&mut app, &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
                Some(winit::keyboard::KeyCode::Enter), winit::keyboard::ModifiersState::empty(), false, false);
            assert!(app.state.playlist.popup.is_none());
            assert!(app.state.dialogs.is_empty());
            assert_eq!(track(&app, 2).strip[4], 0);
        }
        crate::settings_file::set_flag(VISIBILITY, false);
        assert!(items(scope).is_empty() && items(Scope::Mixer).is_empty());
        assert!(path.is_file() && whole_path.is_file());
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&whole_path);
        crate::dialog::fake::live(false);
    }

    #[test]
    fn mixer_presets_recalls_wrapped_effects_and_can_add_missing_inserts() {
        let mut source = app();
        let n = mixer::add_track(&mut source.state, None);
        source.mixer_tick();
        let name = "ML Limiter";
        edit(&mut source, n).slots[1] = Some(crate::plugins::new_slot(name));
        let index = source.plugins.effect_index(name).unwrap();
        source.plugins.create_effect(n, 1, index, None).unwrap();
        let key = crate::plugins::fx_key(n, 1);
        let param = source.plugins.param_infos(key).into_iter().find(|p| !p.read_only && !p.bypass).unwrap();
        let value = if param.default < 0.5 { param.max } else { param.min };
        assert!(source.plugins.set_param_named(key, &param.name, value));
        source.plugins.hosted[&key].plugin.lock().unwrap().idle();
        let actual = source.plugins.param_value(key, param.id).unwrap();
        assert_ne!(actual, param.default);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Mix.mlmix");
        let preset = capture(&mut source, Scope::Mixer, Faders::Current, true).unwrap();
        let Contents::Mixer { tracks, .. } = &preset.contents else { panic!("Whole Mixer state") };
        let slot = tracks.iter().find(|track| track.channel.track.index == n).unwrap().channel.track.slots[1].as_ref().unwrap();
        assert!(crate::project_plugins::wrapped_slot(slot).is_some());
        write(&path, &preset).unwrap();

        let mut target = app();
        let last = mixer::inserts(&target.state);
        assert_eq!(n, last + 1);
        apply(&mut target, Scope::Mixer, read(&path).unwrap()).unwrap();
        assert_eq!(mixer::inserts(&target.state), n);
        assert_eq!(target.plugins.param_value(key, param.id), Some(actual));
        crate::history::undo(&mut target.state).unwrap();
        assert_eq!(mixer::inserts(&target.state), last);
        crate::history::redo(&mut target.state).unwrap();
        target.mixer_tick();
        target.sync_wrapped();
        assert_eq!(target.plugins.param_value(key, param.id), Some(actual));
    }
}
