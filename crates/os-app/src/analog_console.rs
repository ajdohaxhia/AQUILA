// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::app::{App, State};
use crate::dialog::{Answer, Body, DHit, Modal, Reply};
use crate::history::{self, Snap};
use crate::mixer::{self, MCmd};
use crate::playlist::{Cmd, Mark, PItem};
use os_model::AnalogConsole;
mod advanced;
pub(crate) use advanced::{desk_thumbnail, paint};

pub(crate) const VISIBILITY: &str = "visible_mixer-analog-console";
pub(crate) const PREAMP_VISIBILITY: &str = "visible_mixer-console-preamp";

pub(crate) fn preamp_visible() -> bool {
    crate::workspace_visibility::shown(VISIBILITY) && crate::workspace_visibility::shown(PREAMP_VISIBILITY)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureKind {
    MicPre,
    Channel,
    Summing,
}

impl CaptureKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::MicPre => "Mic Pre",
            Self::Channel => "Console color",
            Self::Summing => "Summing color",
        }
    }

    fn visible(self) -> bool {
        crate::workspace_visibility::shown(VISIBILITY)
            && (self != Self::MicPre || preamp_visible())
    }
}

use CaptureKind::{Channel, MicPre, Summing};

// The first column is a stable project and capture-file identifier.
macro_rules! factory_captures {
    ($(($key:literal, $label:literal, $kind:ident)),+ $(,)?) => {
        const CAPTURES: &[(&str, &str, CaptureKind)] = &[$(($key, $label, $kind)),+];
        fn factory_capture(key: &str) -> Option<&'static str> {
            match key {
                $($key => Some(include_str!(concat!("../assets/console-captures/", $key, ".json"))),)+
                _ => None,
            }
        }
    };
}

factory_captures! {
    ("Console Black - Line", "ML E Desk 400E Line", Channel),
    ("Console Black - Line Plus 6", "ML E Desk 400E Line +6", Channel),
    ("Console Black - Line Plus 9", "ML E Desk 400E Line +9", Channel),
    ("Console Black - Mic Pre", "ML E Desk 400E Mic Pre", MicPre),
    ("Console Gray - Line", "ML G Desk 400G Line", Channel),
    ("Console Gray - Mic Pre", "ML G Desk 400G Mic Pre", MicPre),
    ("Console Green - Channel 1", "ML Eighty B Channel 1", Channel),
    ("Console Green - Channel 2", "ML Eighty B Channel 2", Channel),
    ("Console BlueRed - Line", "ML 50 Desk Line", Channel),
    ("Console BlueRed - Blue Drive", "ML 50 Desk Blue Drive", Channel),
    ("Console BlueRed - Red Drive", "ML 50 Desk Red Drive", Channel),
    ("Console Black and Gray - Master", "ML E/G Desk Summing", Summing),
    ("Console Green - Master Medium", "ML Eighty B Summing Medium", Summing),
    ("Console Green - Master High", "ML Eighty B Summing High", Summing),
    ("Console BlueRed - Master", "ML 50 Desk Summing", Summing),
    ("ML 78 Desk Mic Pre", "ML 78 Desk Mic Pre", MicPre),
    ("ML Tape 821", "ML Tape 821", Summing),
}

const DESKS: &[(&str, &str, &str)] = &[
    ("ML E Desk 400E", "Console Black - Line", "Console Black and Gray - Master"),
    ("ML G Desk 400G", "Console Gray - Line", "Console Black and Gray - Master"),
    ("ML Eighty B", "Console Green - Channel 1", "Console Green - Master Medium"),
    ("ML 50 Desk", "Console BlueRed - Line", "Console BlueRed - Master"),
];

pub(crate) const CLASSIC_DESK: &str = "Classic Desk";

pub(crate) fn desk_name(project: &os_model::Project) -> &str {
    project.console_desk.as_ref().map_or(CLASSIC_DESK, |desk| desk.name.as_str())
}

pub(crate) fn capture_label(capture: &os_model::ConsoleCapture) -> &str {
    CAPTURES.iter().find(|(key, _, _)| *key == capture.name)
        .map_or(capture.name.as_str(), |&(_, label, _)| label)
}

fn capture_kind(track: u16, capture: &os_model::ConsoleCapture) -> CaptureKind {
    if track == 0 { return Summing; }
    CAPTURES.iter().find(|(key, _, _)| *key == capture.name).map_or(Channel, |&(_, _, kind)| kind)
}

pub(crate) fn mic_pre(track: &os_model::MixerTrack) -> Option<&os_model::ConsoleCapture> {
    track.console_capture.as_ref().filter(|capture| track.index != 0 && capture.is_mic_pre())
}

pub(crate) fn mic_pre_knob(track: &os_model::MixerTrack) -> crate::knobs::KnobId {
    if mic_pre(track).is_some() { crate::knobs::KnobId::ConsolePreamp(track.index) }
    else { crate::knobs::KnobId::StandardPreamp(track.index) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Enabled(bool),
    Desk(Option<usize>),
    Summing(bool),
    ChannelDrive(u16, Option<u8>),
    Settings(u16),
    CaptureEffect,
    ChannelCapture(u16, CaptureKind, Option<usize>),
    PreampLevel(u16, CaptureKind, i16),
}

fn choice(label: impl Into<std::borrow::Cow<'static, str>>, command: Command) -> PItem {
    PItem::new(label, Cmd::Mixer(MCmd::AnalogConsole(command)))
}

fn capture_path(name: &str) -> Option<std::path::PathBuf> {
    let relative = std::path::Path::new("Console Captures").join(format!("{name}.json"));
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(&relative)))
        .filter(|file| file.is_file()).or_else(|| {
            os_paths::user_dir().map(|dir| dir.join(relative)).filter(|file| file.is_file())
        })
}

fn load_capture(name: &str, input_tenth_db: i16) -> Result<os_model::ConsoleCapture, String> {
    use std::io::Read;
    let model = if let Some(path) = capture_path(name) {
        let limit = os_model::ConsoleCapture::MAX_BYTES;
        let mut bytes = Vec::new();
        std::fs::File::open(path).map_err(|error| error.to_string())?
            .take((limit + 1) as u64).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
        if bytes.len() > limit { return Err("Console capture exceeds the supported size".into()); }
        String::from_utf8(bytes).map_err(|_| "Console capture must be UTF-8 JSON")?
    } else {
        factory_capture(name).ok_or("This console capture is unavailable")?.to_owned()
    };
    let capture = os_model::ConsoleCapture { name: name.into(), model: model.into(), input_tenth_db };
    os_engine::engine::validate_console_capture(&capture, crate::transport::Transport::device_rate().unwrap_or(48000))?;
    Ok(capture)
}

pub(crate) fn capture_menu(state: &State, track: u16, kind: CaptureKind) -> Vec<PItem> {
    let Some(channel) = mixer::track(state, track) else { return Vec::new(); };
    let active = channel.console_capture.as_ref().filter(|capture| capture_kind(track, capture) == kind);
    let default = if kind == MicPre { "Standard" } else { "Follow Mixer" };
    let mut items = vec![PItem::head(kind.label()),
        choice(default, Command::ChannelCapture(track, kind, None)).mark(Mark::Radio(active.is_none()))];
    for (index, &(name, label, section)) in CAPTURES.iter().enumerate() {
        let selected = active.is_some_and(|capture| capture.name == name);
        if section != kind { continue; }
        items.push(choice(label, Command::ChannelCapture(track, kind, Some(index))).mark(Mark::Radio(selected)));
    }
    if active.is_some() || kind == MicPre {
        let id = if kind == MicPre { mic_pre_knob(channel) } else { crate::knobs::KnobId::ConsolePreamp(track) };
        let level = active.map_or(channel.standard_preamp_tenth_db, |capture| capture.input_tenth_db);
        items.push(PItem::sep());
        items.push(PItem::new("Type in input level…",
            Cmd::TypeIn(crate::typein::Target::Knob(id))));
        items.push(PItem::sub(
            format!("Input level  {:+.1} dB", f32::from(level) / 10.0),
            [-24, -18, -12, -9, -6, -3, 0, 3, 6, 9, 12, 18, 24].into_iter()
                .map(|db| choice(format!("{db:+} dB"), Command::PreampLevel(track, kind, db * 10))
                    .mark(Mark::Radio(level == db * 10))).collect(),
        ));
    }
    items
}

pub(crate) fn capture_submenus(state: &State, track: u16) -> Vec<PItem> {
    if !crate::workspace_visibility::shown(VISIBILITY) || mixer::locked(state, track)
        || !mixer::track(state, track).is_some_and(|channel| !channel.clip_fx)
    {
        return Vec::new();
    }
    let mut kinds = vec![if track == 0 { Summing } else { Channel }];
    if track != 0 && preamp_visible() { kinds.push(MicPre); }
    kinds.into_iter().map(|kind| PItem::sub(kind.label(), capture_menu(state, track, kind))).collect()
}

fn change_capture(app: &mut App, index: u16, kind: CaptureKind, selection: Option<usize>) -> Result<(), String> {
    let Some(track) = mixer::track(&app.state, index).filter(|track| !track.clip_fx) else { return Ok(()); };
    if mixer::locked(&app.state, index) { return Err(mixer::LOCK_MESSAGE.into()); }
    if (kind == Summing) != (index == 0) { return Err("Choose a capture for this stage".into()); }
    let next = if let Some(index_in_bank) = selection {
        let &(name, _, section) = CAPTURES.get(index_in_bank).ok_or("Unknown console capture")?;
        if section != kind { return Err("Choose a capture for this stage".into()); }
        if track.console_capture.as_ref().is_some_and(|capture| capture.name == name) { return Ok(()); }
        let level = if kind == MicPre { mic_pre(track).map_or(track.standard_preamp_tenth_db, |p| p.input_tenth_db) }
            else { track.console_capture.as_ref().map_or(0, |p| p.input_tenth_db) };
        Some(load_capture(name, level)?)
    } else {
        if !track.console_capture.as_ref().is_some_and(|capture| capture_kind(index, capture) == kind) {
            return Ok(());
        }
        None
    };
    if track.console_capture != next {
        let old = track.console_capture.clone();
        history::record(&mut app.state, "Console capture", Snap::ConsoleCapture(index, old));
        if let Some(dst) = mixer::track_mut(&mut app.state, index) { dst.console_capture = next; }
        app.state.piano.dirty = true;
        app.invalidate();
    }
    Ok(())
}

pub(crate) fn channel_menu(state: &State, track: u16) -> Option<PItem> {
    let channel = mixer::track(state, track)?;
    if track == 0 || channel.clip_fx || mixer::locked(state, track) {
        return None;
    }
    let current = channel.console_drive;
    let mut items = vec![
        choice("Follow console", Command::ChannelDrive(track, None))
            .mark(Mark::Radio(current.is_none())),
    ];
    for drive in [0, 15, 25, 50, 75, 100] {
        items.push(
            choice(
                format!("{drive}%"),
                Command::ChannelDrive(track, Some(drive)),
            )
            .mark(Mark::Radio(current == Some(drive))),
        );
    }
    items.push(choice("Advanced Settings…", Command::Settings(track)));
    Some(PItem::sub("Console drive", items))
}

pub(crate) fn menu(state: &State) -> Vec<PItem> {
    let c = state.project.analog_console;
    let track = state.selected_mixer;
    let mut items = vec![
        PItem::head("Mixer desk"),
        choice("Off", Command::Enabled(false)).mark(Mark::Radio(!c.enabled)),
    ];
    for (index, &(name, _, _)) in DESKS.iter().enumerate() {
        let selected = state.project.console_desk.as_ref().is_some_and(|desk| desk.name == name);
        items.push(choice(name, Command::Desk(Some(index))).mark(Mark::Radio(c.enabled && selected)));
    }
    items.push(choice(CLASSIC_DESK, Command::Desk(None))
        .mark(Mark::Radio(c.enabled && state.project.console_desk.is_none())));
    items.push(PItem::sep());
    items.push(choice("Summing", Command::Summing(!c.summing)).mark(Mark::Check(c.summing)));
    items.extend(capture_submenus(state, 0));
    items.extend(channel_menu(state, track));
    if track != 0 { items.extend(capture_submenus(state, track)); }
    items.push(choice("Advanced Settings…", Command::Settings(track)));
    if mixer::track(state, track).is_some_and(|m| !m.clip_fx) && !mixer::locked(state, track) {
        items.push(choice("NAM / JSON capture…", Command::CaptureEffect));
    }
    items
}

fn load_desk(selection: Option<usize>, current: Option<&os_model::ConsoleDesk>) -> Result<Option<os_model::ConsoleDesk>, String> {
    Ok(if let Some(index) = selection {
        let &(name, channel, summing) = DESKS.get(index).ok_or("Unknown mixer desk")?;
        if let Some(desk) = current.filter(|desk| desk.name == name) {
            Some(desk.clone())
        } else {
            Some(os_model::ConsoleDesk {
                name: name.into(),
                channel: load_capture(channel, 0)?,
                summing: load_capture(summing, 0)?,
            })
        }
    } else { None })
}

fn choose_desk(app: &mut App, selection: Option<usize>) -> Result<(), String> {
    let next = load_desk(selection, app.state.project.console_desk.as_ref())?;
    let settings = AnalogConsole { enabled: true, ..app.state.project.analog_console };
    apply(app, settings, None, Some(next), None);
    Ok(())
}

fn open_capture(app: &mut App) {
    let s = &app.state;
    let track = s.selected_mixer;
    let Some(m) = mixer::track(s, track).filter(|m| !m.clip_fx && !mixer::locked(s, track)) else {
        return;
    };
    let slots =
        (0..mixer::user_slot_capacity(s, track)).map(|i| mixer::visible_user_slot(s, track, i));
    if let Some(slot) = slots.clone().find(|&slot| {
        m.slots[usize::from(slot)]
            .as_ref()
            .is_some_and(|p| p.name == "ML Amp")
    }) {
        app.open_fx(track, slot);
        return;
    }
    let Some(slot) = slots
        .into_iter()
        .find(|&slot| m.slots[usize::from(slot)].is_none())
    else {
        app.state.message = Some("Choose an insert with an available effect slot".into());
        return;
    };
    let Some(index) = app.plugins.effect_index("ML Amp") else {
        return;
    };
    if let Some(before) = mixer::channel_copy(s, track) {
        history::record(
            &mut app.state,
            "Add capture effect",
            Snap::MixerChannel(Box::new(before)),
        );
    }
    if let Some(message) = mixer::run(app, MCmd::AddEffect(slot, index)) {
        app.state.message = Some(message);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Control {
    Drive,
    Mix,
    Variation,
    SumDrive,
    SumMix,
    Width,
    ChannelDrive,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Dial {
    control: Control,
    value: u8,
    travel: f32,
    low: u8,
    high: u8,
}

impl Dial {
    pub(crate) fn set(self, app: &mut App, delta: f32) {
        let value = (f32::from(self.value) + delta / self.travel * f32::from(self.high - self.low))
            .round().clamp(f32::from(self.low), f32::from(self.high)) as u8;
        hit(app, Hit::Value(self.control, value));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hit {
    Enabled(bool),
    Summing(bool),
    Desk(Option<usize>),
    BusMenu,
    Bus(Option<usize>),
    Value(Control, u8),
    Reseed,
    Follow,
    Apply,
    Close,
}

pub(crate) struct Form {
    settings: AnalogConsole,
    channel: Option<(u16, u64, Option<u8>)>,
    desk: Option<os_model::ConsoleDesk>,
    bus: Option<os_model::ConsoleCapture>,
    bus_changed: bool,
    bus_choices: Vec<usize>,
    bus_menu: bool,
    error: Option<String>,
}

fn apply(
    app: &mut App,
    settings: AnalogConsole,
    channel: Option<(u16, u64, Option<u8>)>,
    desk: Option<Option<os_model::ConsoleDesk>>,
    bus: Option<Option<os_model::ConsoleCapture>>,
) {
    let s = &mut app.state;
    let mut snapshots = Vec::new();
    let update_console = s.project.analog_console != settings;
    if update_console {
        snapshots.push(Snap::AnalogConsole(s.project.analog_console));
    }
    let desk = desk.filter(|new| new != &s.project.console_desk);
    if desk.is_some() {
        snapshots.push(Snap::ConsoleDesk(s.project.console_desk.clone()));
    }
    let bus = bus.filter(|new| {
        !mixer::locked(s, 0) && mixer::track(s, 0).is_some_and(|master| &master.console_capture != new)
    });
    if bus.is_some() {
        snapshots.push(Snap::ConsoleCapture(0, mixer::track(s, 0).and_then(|master| master.console_capture.clone())));
    }
    let channel = channel.and_then(|(track, identity, drive)| {
        let m = mixer::track(s, track)?;
        (track != 0
            && !m.clip_fx
            && !mixer::locked(s, track)
            && m.runtime_id == identity
            && m.console_drive != drive)
            .then_some((track, drive, m.console_drive))
    });
    if let Some((track, _, old)) = channel {
        snapshots.push(Snap::ConsoleDrive(track, old));
    }
    if !snapshots.is_empty() {
        history::record(s, "Analog Console", Snap::Several(snapshots));
        if update_console {
            s.project.analog_console = settings;
        }
        if let Some(desk) = desk { s.project.console_desk = desk; }
        if let Some(bus) = bus && let Some(master) = mixer::track_mut(s, 0) { master.console_capture = bus; }
        if let Some((track, drive, _)) = channel {
            if let Some(m) = mixer::track_mut(s, track) {
                m.console_drive = drive;
            }
        }
        s.piano.dirty = true;
        app.invalidate();
    }
}

pub(crate) fn command(app: &mut App, command: Command) {
    if !crate::workspace_visibility::shown(VISIBILITY) {
        return;
    }
    let s = &app.state;
    let channel = |track| {
        mixer::track(s, track)
            .filter(|m| track != 0 && !m.clip_fx && !mixer::locked(s, track))
            .map(|m| (track, m.runtime_id, m.console_drive))
    };
    let mut settings = s.project.analog_console;
    match command {
        Command::Desk(selection) => {
            if let Err(message) = choose_desk(app, selection) { app.state.message = Some(message); }
        }
        Command::Enabled(enabled) => {
            settings.enabled = enabled;
            apply(app, settings, None, None, None);
        }
        Command::Summing(summing) => {
            settings.summing = summing;
            apply(app, settings, None, None, None);
        }
        Command::ChannelDrive(track, drive) => {
            let channel = channel(track).map(|(n, id, _)| (n, id, drive));
            apply(app, settings, channel, None, None);
        }
        Command::Settings(track) => {
            let channel = channel(track);
            let desk = s.project.console_desk.clone();
            let bus = mixer::track(s, 0).and_then(|master| master.console_capture.clone());
            let bus_choices = CAPTURES.iter().enumerate().filter_map(|(i, &(_, _, kind))| {
                (kind == Summing).then_some(i)
            }).collect();
            app.state.playlist.popup = None;
            app.show_form(Body::AnalogConsole(Form {
                settings, channel, desk, bus, bus_choices,
                bus_changed: false, bus_menu: false, error: None,
            }));
        }
        Command::CaptureEffect => open_capture(app),
        Command::ChannelCapture(track, kind, capture) if kind.visible() => {
            if let Err(message) = change_capture(app, track, kind, capture) { app.state.message = Some(message); }
        }
        Command::PreampLevel(track, kind, tenth_db) => {
            if !kind.visible() || mixer::locked(&app.state, track) { return; }
            let Some(channel) = mixer::track(&app.state, track).filter(|m| !m.clip_fx) else { return };
            let id = if kind == MicPre { mic_pre_knob(channel) } else { crate::knobs::KnobId::ConsolePreamp(track) };
            if ((app.state.knob(id) - 0.5) * 480.0).round() as i16 != tenth_db {
                history::knob(&mut app.state, id, false);
                app.state.set_knob(id, 0.5 + f32::from(tenth_db) / 480.0);
                app.invalidate();
            }
        }
        Command::ChannelCapture(..) => {},
    }
}

pub(crate) fn hit(app: &mut App, hit: Hit) {
    let Some(Modal {
        body: Body::AnalogConsole(form),
        ..
    }) = app.state.dialogs.last_mut()
    else {
        return;
    };
    let c = &mut form.settings;
    match hit {
        Hit::Desk(selection) => match load_desk(selection, form.desk.as_ref()) {
            Ok(desk) => { form.desk = desk; c.enabled = true; form.error = None; }
            Err(error) => form.error = Some(error),
        },
        Hit::BusMenu => form.bus_menu = !form.bus_menu,
        Hit::Bus(selection) => {
            form.bus_menu = false;
            let next = selection.map(|index| {
                let &(key, _, _) = CAPTURES.get(index).filter(|(_, _, kind)| *kind == Summing)
                    .ok_or("Unknown summing capture")?;
                if let Some(current) = form.bus.as_ref().filter(|bus| bus.name == key) { return Ok(current.clone()); }
                load_capture(key, form.bus.as_ref().map_or(0, |bus| bus.input_tenth_db))
            }).transpose();
            match next {
                Ok(bus) => { form.bus = bus; form.bus_changed = true; form.error = None; }
                Err(error) => form.error = Some(error),
            }
        }
        Hit::Enabled(enabled) => c.enabled = enabled,
        Hit::Summing(enabled) => c.summing = enabled,
        Hit::Reseed => c.variation_seed = c.variation_seed.wrapping_add(1),
        Hit::Follow => {
            if let Some((_, _, drive)) = &mut form.channel {
                *drive = None;
            }
        }
        Hit::Value(control, value) => match control {
            Control::Drive => c.channel_drive = value,
            Control::Mix => c.channel_mix = value,
            Control::Variation => c.variation = value,
            Control::SumDrive => c.summing_drive = value,
            Control::SumMix => c.summing_mix = value,
            Control::Width => c.stereo_width = value,
            Control::ChannelDrive => {
                if let Some((_, _, drive)) = &mut form.channel {
                    *drive = Some(value);
                }
            }
        },
        Hit::Apply => {
            let (settings, channel) = (*c, form.channel);
            let desk = Some(form.desk.clone());
            let bus = form.bus_changed.then(|| form.bus.clone());
            app.answer(Reply::Button(Answer::Ok));
            apply(app, settings, channel, desk, bus);
        }
        Hit::Close => app.answer(Reply::Button(Answer::Cancel)),
    }
    app.invalidate();
}


#[cfg(test)]
mod factory_tests {
    use super::*;

    #[test]
    fn clean_install_loads_all_console_models_and_reopens_each_desk() {
        let mut app = App::new(None);
        for &(key, _, kind) in CAPTURES {
            let expected = factory_capture(key).unwrap();
            let capture = load_capture(key, 0).unwrap();
            assert_eq!(capture.is_mic_pre(), kind == MicPre, "{key}");
            assert_eq!(&*capture.model, expected, "{key}");
        }
        for (index, &(name, _, _)) in DESKS.iter().enumerate() {
            assert!(menu(&app.state).iter().any(|item| item.label == name));
            command(&mut app, Command::Desk(Some(index)));
            let project = &app.state.project;
            assert_eq!(desk_name(project), name);
            let bytes = os_flp::project::create(project).unwrap().to_bytes().unwrap();
            let file = os_flp::FlpFile::parse(&bytes).unwrap();
            let reopened = os_flp::project::load(&file).unwrap();
            assert_eq!(reopened.console_desk, project.console_desk);
        }
    }
}
