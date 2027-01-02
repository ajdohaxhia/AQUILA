// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Routing policy shared by rendered audio workflows.
use crate::{app::State, history::Snap, mixer};

pub fn next_free() -> bool { crate::prefs::check(&crate::prefs::BOUNCE_FREE) }

/// The last insert a mixer can have.
const LAST: u16 = 4093;

pub fn free_insert(s: &State) -> Result<u16, String> {
    if let Some(n)=available_inserts(s).next() {return Ok(n);}
    if mixer::inserts(s)>=LAST { return Err("No free Mixer insert is available for this bounce".into()); }
    Ok(mixer::inserts(s)+1)
}

/// The free inserts, then the numbers of the ones still to be made behind the last (`make`).
pub(crate) fn free_or_new(s: &State) -> impl Iterator<Item=u16> + '_ {
    available_inserts(s).chain(mixer::inserts(s)+1..=LAST)
}

/// Every insert up to `n` in a copy of the project, as `make` puts them in the song itself.
pub(crate) fn reach(p: &mut os_model::Project, n: u16) {
    while p.mixer.len() > 1 && p.mixer.len() < usize::from(n)+2 {
        // The hidden last track stays the last.
        let at=p.mixer.len()-1;
        let mut new=os_model::MixerTrack::new(at as u16);
        new.slots_enabled=false;
        p.mixer.insert(at,new);
        p.mixer[at+1].index=at as u16+1;
    }
}

/// `edit` with the inserts it needs up to `n`, and those inserts made: one step back takes both away.
pub(crate) fn make(s: &mut State, n: u16, name: &'static str, edit: Snap) {
    let (first, previous, selection)=(mixer::inserts(s)+1, s.selected_mixer, s.mixer.sel.clone());
    let count=(n+1).saturating_sub(first);
    if count==0 { return crate::history::record(s, name, edit); }
    let insert=Snap::MixerInsert{n:first,count,remove:true,previous,selection:selection.clone()};
    crate::history::record(s, name, Snap::WithMixerInsert{insert:Box::new(insert),edit:Box::new(edit)});
    mixer::insert_tracks(s, None, count);
    (s.selected_mixer, s.mixer.sel)=(previous, selection);
}

pub(crate) fn available_inserts(s: &State) -> impl Iterator<Item=u16> + '_ {
    s.project.mixer.iter().filter(|m| m.index > 0
        && !mixer::locked(s,m.index) && !m.clip_fx && m.name.is_none()
        && m.enabled && m.slots.iter().all(Option::is_none) && m.rack_strip.is_none()
        && m.strip.iter().all(|v|*v==0) && !m.tune_enabled && m.deess.unwrap_or(0)==0
        && m.eq==os_model::EQ_DEFAULT && m.routes==[0] && m.hardware_output.is_none() && m.input_delays.is_empty()
        && m.volume.unwrap_or(0.8)==0.8 && m.pan.unwrap_or(0.)==0.
        && m.stereo_separation.unwrap_or(0.)==0. && !m.polarity && !m.swap && !m.mono_input
        && m.latency_in==0. && m.latency_out==0. && m.send_levels.is_empty()
        && !s.project.automations.iter().any(|a|a.targets.iter().any(|t|crate::channel_bounce::mixer_target(*t)==Some(m.index)))
        && !s.project.init_controls.iter().any(|v|crate::channel_bounce::mixer_target(v.target)==Some(m.index))
        && !s.project.patterns.iter().any(|p|p.controls.iter().any(|v|crate::channel_bounce::mixer_target(v.kind)==Some(m.index)))
        && !s.mixer.recording.inputs.contains_key(&m.index) && !s.mixer.recording.armed.contains(&m.index)
        && !s.project.channels.iter().any(|c|c.mixer_track==m.index)
        && !s.project.mixer.iter().any(|other|other.routes.contains(&m.index))
        && !s.project.peak_links.iter().any(|l|l.source==m.index)).map(|m|m.index)

}

pub fn snapshot(s:&State, n:u16) -> Option<Snap> {
    (n>mixer::inserts(s)).then(||Snap::MixerInsert{n,count:1,remove:true,previous:s.selected_mixer,selection:s.mixer.sel.clone()})
}
pub fn with_insert(s:&State,n:Option<u16>,edit:Snap)->Snap {
    if let Some(insert)=n.and_then(|n|snapshot(s,n)) {Snap::WithMixerInsert{insert:Box::new(insert),edit:Box::new(edit)}}else{edit}
}
pub fn ensure(s:&mut State,n:u16) {
    if n>mixer::inserts(s) { mixer::add_track(s,None); }
}

pub fn neutralize(p:&mut os_model::Project) {
    for m in &mut p.mixer {
        let index=m.index;
        *m=os_model::MixerTrack::new(index);
        m.strip_bypassed=true;
    }
    p.peak_links.clear();
}
