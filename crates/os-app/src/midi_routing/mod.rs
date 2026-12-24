// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One editor for named MIDI sends and live input assignments.
use crate::{
    app::{App, State},
    history::{self, Snap},
    playlist::{self as pl, Cmd, PItem},
};
use os_model::{
    ChannelKind, Project,
    midi_patch::{self as patch, Filter, Link, Source},
    modulation::Owner,
};
use std::time::Instant;
mod panel;
mod presets;
#[cfg(test)]
mod tests;
pub use panel::Panel;
pub const VISIBILITY: &str = "visible_midi-routing";
pub const STRIP: &str = "visible_midi-direction-menus";
pub fn strip_labels(p: &Project, key: usize) -> Option<[String; 2]> {
    if !shown() || !crate::workspace_visibility::shown(STRIP) {
        return None;
    }
    let ports = crate::plugin_midi::ports(p, key)?;
    let o = owner(p, key)?;
    let send = match o {
        Owner::Channel(_) => {
            p.channels[key].kind == ChannelKind::Plugin
                && !crate::hardware_synth::is(&p.channels[key])
        }
        Owner::Effect(..) => true,
    };
    let language = crate::prefs::language::Language::current();
    Some([false, true].map(|out| {
        if out && !send {
            return String::new();
        }
        let mut routes = p.midi_links.iter().filter(|l| {
            if out {
                l.from == Source::Plugin(o)
            } else {
                l.to == o
            }
        });
        let port = if out { ports.output } else { ports.input };
        let detail = if let Some(l) = routes.next() {
            let first = if out {
                name(p, l.to)
            } else {
                source(p, &l.from)
            };
            let extra = routes.count() + usize::from(port.is_some());
            format!(
                "{}{}{}",
                if l.filter.bypass { "Off · " } else { "" },
                first,
                if extra == 0 {
                    String::new()
                } else {
                    format!(" +{extra}")
                }
            )
        } else {
            port.map_or_else(|| language.text("Choose…").into(), |v| format!("{} {v}", language.text("Port")))
        };
        format!("{}   {detail}", language.text(if out { "MIDI To" } else { "MIDI From" }))
    }))
}
pub fn shown() -> bool {
    crate::workspace_visibility::shown(VISIBILITY)
}
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Open(Option<usize>, bool),
    Connect(Source, Owner),
    Parts(usize),
}
fn owner(p: &Project, key: usize) -> Option<Owner> {
    if let Some((t, k)) = crate::plugins::fx_of(key) {
        Some(Owner::Effect(t, k))
    } else {
        Some(Owner::Channel(p.channels.get(key)?.index))
    }
}
fn row(p: &Project, id: u16) -> Option<usize> {
    p.channels.iter().position(|c| c.index == id)
}
fn name(p: &Project, o: Owner) -> String {
    match o {
        Owner::Channel(id) => p.channel(id).and_then(|c| {
            c.name
                .clone()
                .filter(|n| !n.is_empty() && n != os_flp::wrapper::WRAPPER)
                .or_else(|| crate::project_plugins::plugin_title(c))
        }),
        Owner::Effect(t, k) => p
            .mixer
            .iter()
            .find(|m| m.index == t)
            .and_then(|m| m.slots.get(k as usize))
            .and_then(Option::as_ref)
            .map(|s| {
                format!(
                    "{} / {} · {}",
                    t,
                    usize::from(k) + 1,
                    crate::project_plugins::slot_title(s)
                )
            }),
    }
    .unwrap_or_else(|| "Missing destination".into())
}
fn label(p: &Project, o: Owner) -> String {
    match o {
        Owner::Channel(id) => format!("{}   {}", row(p, id).map_or(0, |r| r + 1), name(p, o)),
        _ => name(p, o),
    }
}
fn source(p: &Project, s: &Source) -> String {
    match s {
        Source::Device(d) => d.clone(),
        Source::Plugin(o) => label(p, *o),
    }
}
fn destinations(p: &Project) -> Vec<Owner> {
    let mut out: Vec<_> = p
        .channels
        .iter()
        .filter(|c| c.kind.hosted_note_effects() || c.kind == ChannelKind::Layer)
        .map(|c| Owner::Channel(c.index))
        .collect();
    for t in &p.mixer {
        for (k, s) in t.slots.iter().enumerate() {
            if s.is_some() {
                out.push(Owner::Effect(t.index, k as u8));
            }
        }
    }
    out
}
fn sources(s: &State) -> Vec<Source> {
    let mut out: Vec<_> = s
        .midi
        .inputs
        .iter()
        .map(|d| Source::Device(d.name.clone()))
        .collect();
    for l in &s.project.midi_links {
        if matches!(l.from, Source::Device(_)) && !out.contains(&l.from) {
            out.push(l.from.clone());
        }
    }
    out.extend(
        destinations(&s.project)
            .into_iter()
            .filter(|o| match o {
                Owner::Channel(id) => s.project.channel(*id).is_some_and(|c| {
                    c.kind == ChannelKind::Plugin && !crate::hardware_synth::is(c)
                }),
                _ => true,
            })
            .map(Source::Plugin),
    );
    out
}
fn locked(s: &State, o: Owner) -> bool {
    match o {
        Owner::Channel(id) => s
            .project
            .channel(id)
            .is_none_or(|c| crate::mixer::locked(s, c.mixer_track)),
        Owner::Effect(t, _) => crate::mixer::locked(s, t),
    }
}
fn blocked(s: &State, l: &Link) -> bool {
    locked(s, l.to) || matches!(l.from,Source::Plugin(o) if locked(s,o))
}
fn validate(s: &State, links: &[Link]) -> Result<(), String> {
    if links.len() > patch::LIMIT {
        return Err("This project already has 512 MIDI connections.".into());
    }
    let mut edges = patch::manual(&s.project);
    let manual = edges.len();
    for (i, l) in links.iter().enumerate() {
        if !patch::valid(&s.project, l) {
            return Err("Choose a valid source, destination and filter range.".into());
        }
        if links[..i].contains(l) {
            return Err(
                "This exact connection already exists. Change the split or destination.".into(),
            );
        }
        if l.filter.bypass {
            continue;
        }
        if let Source::Plugin(src) = l.from {
            if edges[..manual].contains(&(src, l.to)) {
                return Err(
                    "Already connected by a port or note send. Disconnect it first.".into(),
                );
            }
            if patch::cycle(&edges, src, l.to) {
                return Err("This connection would create a MIDI feedback loop.".into());
            }
            edges.push((src, l.to));
        }
    }
    Ok(())
}
fn commit(app: &mut App, links: Vec<Link>) -> Result<(), String> {
    let s = &mut app.state;
    let old = &s.project.midi_links;
    if old == &links {
        return Ok(());
    }
    if old.iter().any(|l| !links.contains(l) && blocked(s, l))
        || links.iter().any(|l| !old.contains(l) && blocked(s, l))
    {
        return Err(crate::mixer::LOCK_MESSAGE.into());
    }
    if links.len() >= old.len() || links.iter().any(|l| !old.contains(l)) {
        validate(s, &links)?;
    }
    let snap = Snap::MidiLinks(old.clone());
    history::record(s, "Edit MIDI routing", snap);
    s.project.midi_links = links;
    s.piano.dirty = true;
    app.sync_midi_links();
    app.sync_live();
    Ok(())
}
fn connect(app: &mut App, from: Source, to: Owner) -> Result<(), String> {
    if matches!((&from, to), (Source::Device(_), Owner::Effect(..))) {
        return device_effect(app, from, to, false);
    }
    let mut links = app.state.project.midi_links.clone();
    links.push(Link {
        from,
        to,
        filter: Filter::default(),
    });
    commit(app, links)
}
// A rack source makes the keyboard performance recordable, including in an offline render.
fn device_effect(app: &mut App, from: Source, to: Owner, replace: bool) -> Result<(), String> {
    let s = &app.state;
    if s.project.midi_links.len() + 2 > patch::LIMIT {
        return Err("Not enough available MIDI routes.".into());
    }
    for l in s.project.midi_links.iter().filter(|l| l.from == from) {
        if replace && blocked(s, l) {
            return Err(crate::mixer::LOCK_MESSAGE.into());
        }
        if s.project
            .midi_links
            .iter()
            .any(|out| out.from == Source::Plugin(l.to) && out.to == to)
        {
            return Err("Already connected through a rack channel. See Connections.".into());
        }
    }
    // parts captures the full pre-edit rack and connections as one history step.
    parts(app, to, 1, 1, false)?;
    let s = &mut app.state;
    let id = s.project.channels[s.selected_channel].index;
    if replace {
        s.project.midi_links.retain(|l| l.from != from);
    }
    s.project.midi_links.push(Link {
        from,
        to: Owner::Channel(id),
        filter: Filter::default(),
    });
    s.piano.dirty = true;
    app.sync_midi_links();
    app.sync_live();
    Ok(())
}
pub fn menu(s: &State, key: usize, out: bool) -> Vec<PItem> {
    if !shown() {
        return vec![];
    }
    let Some(o) = owner(&s.project, key) else {
        return vec![];
    };
    let mut items = vec![PItem::new(
        "MIDI routing…",
        Cmd::MidiRouting(Command::Open(Some(key), out)),
    )];
    if out {
        for dest in destinations(&s.project) {
            if dest != o {
                items.push(PItem::new(
                    label(&s.project, dest),
                    Cmd::MidiRouting(Command::Connect(Source::Plugin(o), dest)),
                ));
            }
        }
    } else {
        for src in sources(s) {
            if src != Source::Plugin(o) {
                items.push(PItem::new(
                    source(&s.project, &src),
                    Cmd::MidiRouting(Command::Connect(src, o)),
                ));
            }
        }
    }
    items
}
pub fn items(s: &State, key: usize) -> Vec<PItem> {
    if !shown() {
        return vec![];
    }
    let mut v = vec![PItem::sub("MIDI from", menu(s, key, false))];
    if crate::plugins::fx_of(key).is_some()
        || s.project
            .channels
            .get(key)
            .is_some_and(|c| c.kind == ChannelKind::Plugin && !crate::hardware_synth::is(c))
    {
        v.push(PItem::sub("MIDI to", menu(s, key, true)));
    }
    if crate::plugins::fx_of(key).is_none()
        && s.project.channels.get(key).is_some_and(|c| {
            c.kind == ChannelKind::Plugin
                && !crate::midi_out_instrument::is(c)
                && !crate::hardware_synth::is(c)
        })
    {
        v.push(PItem::new(
            "Create MIDI channels…",
            Cmd::MidiRouting(Command::Parts(key)),
        ));
    }
    v
}
pub fn run(app: &mut App, cmd: Command) {
    if !shown() {
        return;
    }
    app.state.playlist.popup = None;
    match cmd {
        Command::Connect(a, b) => {
            app.state.message = Some(
                connect(app, a, b)
                    .err()
                    .unwrap_or_else(|| "MIDI connected".into()),
            )
        }
        Command::Open(key, out) => {
            app.routing = Some(Panel::new(
                app,
                key.and_then(|k| owner(&app.state.project, k)),
                out,
                false,
            ))
        }
        Command::Parts(key) => {
            app.routing = Some(Panel::new(app, owner(&app.state.project, key), false, true))
        }
    }
    app.invalidate();
}
fn parts(app: &mut App, to: Owner, count: u8, first: u8, lanes: bool) -> Result<(), String> {
    let s = &app.state;
    if s.rec.recording() || app.audio_rec.is_some() {
        return Err("Finish recording before creating parts.".into());
    }
    if count == 0
        || first == 0
        || first as usize + count as usize > 17
        || !to.exists(&s.project)
        || locked(s, to)
    {
        return Err("Check the target and choose channels within 1–16.".into());
    }
    let start = s.project.channels.len();
    if s.project
        .channels
        .iter()
        .map(|c| usize::from(c.index))
        .max()
        .unwrap_or(0)
        + count as usize
        >= 65535
        || s.project.midi_links.len() + count as usize > patch::LIMIT
    {
        return Err("Not enough available channels or routes.".into());
    }
    let free: Vec<_> =
        (0..pl::TRACKS)
            .filter(|r| {
                !pl::clips(s).iter().any(|c| c.track == *r)
                    && !s.project.instrument_lanes.iter().any(|v| {
                        v.2 == *r && Some(v.1) == s.project.arrangement().map(|a| a.number)
                    })
                    && pl::track_info(s, *r).is_none_or(|t| {
                        !t.locked
                            && !t.grouped
                            && !t.folder
                            && t.name.is_none()
                            && t.comp.is_none()
                            && t.frozen.is_none()
                            && t.attached_mixer.is_none()
                    })
            })
            .take(count as usize)
            .collect();
    if lanes && free.len() < count as usize {
        return Err("Not enough empty Playlist tracks.".into());
    }
    let index = app
        .plugins
        .index_of(crate::midi_out_instrument::NAME)
        .ok_or("ML MIDI Out is unavailable.")?;
    let mut back = Vec::new();
    for i in 0..count {
        let r = start + i as usize;
        let data = crate::midi_out_instrument::part_state(first - 1 + i);
        if let Err(e) = app.plugins.create_with(r, index, Some(&data)) {
            for x in start..r {
                app.plugins.drop_key(x);
            }
            return Err(e);
        }
        back.push((r, index, data));
    }
    let s = &mut app.state;
    let snap = history::Rows::now(
        s,
        false,
        (start..start + count as usize).collect(),
        back.clone(),
    );
    history::record(s, "Create MIDI channels", Snap::Rows(Box::new(snap)));
    let title = name(&s.project, to);
    for (i, (r, _, data)) in back.into_iter().enumerate() {
        let part = format!("{title} · MIDI {}", first as usize + i);
        let key = crate::app::add_plugin_channel(&mut s.project, crate::midi_out_instrument::NAME);
        let ch = &mut s.project.channels[key];
        let id = ch.index;
        ch.name = Some(part.clone());
        ch.plugin_state = Some(data);
        ch.mixer_track = 0;
        s.project.midi_links.push(Link {
            from: Source::Plugin(Owner::Channel(id)),
            to,
            filter: Filter::default(),
        });
        s.session.plugins.added(&crate::settings_file::store(), r);
        s.hosted_rows.push(r);
        crate::rack::added_channel(s, r);
        if lanes {
            let track = free[i];
            let pattern = s.pattern.max(1);
            let arr = pl::arr_mut(s);
            let n = arr.number;
            let t = &mut arr.tracks[track as usize];
            t.name = Some(part);
            t.mode = os_model::PlaylistTrackMode::Instrument;
            s.project
                .instrument_lanes
                .push((id, n, track, pattern));
        }
    }
    s.selected_channel = start;
    s.rack.select_only(start);
    s.piano.dirty = true;
    crate::attached_mixer::clear(s);
    app.transport.set_instruments(app.plugins.instruments());
    app.sync_live();
    Ok(())
}
