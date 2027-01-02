// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Live grants belong to one confirmed session and expire when leaving Live.
use crate::{app::App, live::{self, LAct}, live_mics::MicAct, live_pads::PadAct};
use os_remote::Command;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteAct {
    Choose(usize),
    Pair,
    Toggle(Instant, usize),
}

pub fn act(app: &mut App, action: RemoteAct) {
    if action == RemoteAct::Pair { return crate::remote_web::open(app); }
    let remote = &mut app.state.remote;
    if !app.state.live.open || remote.devices.is_empty() {
        return;
    }
    let i = remote.live_index.min(remote.devices.len() - 1);
    match action {
        RemoteAct::Choose(k) => remote.live_index = k.min(remote.devices.len() - 1),
        RemoteAct::Pair => {}
        RemoteAct::Toggle(stamp, grant) => {
            let Some(name) = os_remote::LIVE_PERMISSIONS.get(grant) else { return };
            let Some(server) = &remote.server else { return };
            let device = &remote.devices[i];
            // Never transfer a click to another session if its row changed while painting.
            if device.connected_at != stamp { return; }
            let allowed = !device.permissions.iter().any(|p| p == name);
            server.set_permission(&device.token, name, allowed);
            remote.devices = server.devices();
        }
    }
    app.invalidate();
}

fn direction(value: Option<f64>) -> Option<i8> {
    match value? {
        -1.0 => Some(-1),
        1.0 => Some(1),
        _ => None,
    }
}

/// The server has rechecked session expiry and grants when draining its queue.
/// Decode payloads here so network requests can never select arbitrary mixer channels or files.
fn action(app: &App, cmd: &Command) -> Option<LAct> {
    let name = cmd.cmd.strip_prefix("live.")?;
    let mic = || cmd.track.filter(|n| (1..=4).contains(n) && app.state.mixer.recording.inputs.contains_key(n));
    let pad = || cmd.track.filter(|n| (1..=16).contains(n)).map(|n| usize::from(n - 1));
    Some(match name {
        "setlist_next" => LAct::Next,
        "setlist_prev" => LAct::Prev,
        "play" => LAct::Pad(PadAct::Start),
        "stop" => LAct::Pad(PadAct::Stop),
        "mic_level" => LAct::Mic(MicAct::Level(mic()?, direction(cmd.value)?)),
        "mic_mute" => LAct::Mic(MicAct::Mute(mic()?)),
        "mute_all" => LAct::MuteMics,
        "effect_bypass" => LAct::Mic(MicAct::Fx(mic()?)),
        "pad" => LAct::Pad(PadAct::Play(pad()?)),
        "release" => LAct::Pad(PadAct::Release(pad()?)),
        "record_start" => LAct::Mic(MicAct::Record),
        "record_stop" => LAct::Mic(MicAct::Stop),
        "lyrics" => if direction(cmd.value)? > 0 { LAct::LyricNext } else { LAct::LyricPrev },
        _ => return None,
    })
}

pub fn dispatch(app: &mut App, cmd: &Command) {
    if !app.state.live.open { return; }
    if let Some(a) = action(app, cmd) {
        live::act(app, a);
        app.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_routed_mic_changes_in_the_project() {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        let mut cmd = Command {
            id: "1".into(), cmd: "live.mic_level".into(), track: Some(1), value: Some(-1.), text: None,
        };
        let level = |a: &App| crate::mixer::volume(&a.state, 1);
        let before = level(&app);
        live::open(&mut app);
        assert!(action(&app, &cmd).is_none());
        app.state.mixer.recording.inputs.insert(1, crate::capture::Input {
            device: "Test".into(), asio: false, first: 0, stereo: false,
        });
        dispatch(&mut app, &cmd);
        assert!(level(&app) < before);
        cmd.value = Some(999.);
        assert!(action(&app, &cmd).is_none());
        cmd.cmd = "live.pad".into();
        cmd.track = Some(17);
        assert!(action(&app, &cmd).is_none());
        cmd.cmd = "live.mic_mute".into();
        cmd.track = Some(0);
        assert!(action(&app, &cmd).is_none());
        for command in os_remote::COMMANDS.iter().filter_map(|s| s.strip_prefix("live.")) {
            let canonical = if command == "release" { "pad" } else { command };
            let permission = os_live::RemoteGrants::needed_for_action(canonical).unwrap();
            let index = os_remote::LIVE_PERMISSIONS.iter().position(|p|
                Some(*p) == os_remote::required_permission(&format!("live.{command}"))).unwrap();
            use os_live::LivePermission::*;
            assert_eq!(permission, [ViewLyrics,SetlistNavigate,Playback,MicLevels,Mute,Effects,Soundboard,Recording][index]);
        }
    }
}
