// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Unmodulated values belong to the project. Engine/UI readback is never a user edit.
use crate::app::State;
use os_model::modulation::Owner;

fn location(s:&State,key:usize,index:usize)->Option<(Owner,u16)> {
    let parameter=u16::try_from(index).ok().filter(|p|*p<0x8000)?;
    let owner=super::owner(s,key)?;
    owner.exists(&s.project).then_some((owner,parameter))
}
pub(crate) fn value(s:&State,key:usize,index:usize)->Option<f64> {
    let (owner,parameter)=location(s,key,index)?;
    s.project.plugin_modulation.iter().filter(|p|p.owner==owner)
        .flat_map(|p|&p.routes).find(|r|r.parameter==parameter).map(|r|r.base)
}

/// Called only for an intentional parameter edit or history restore, never polling/Sync.
pub(crate) fn set(s:&mut State,key:usize,index:usize,value:f64)->bool {
    if !value.is_finite(){return false;}
    let Some((owner,parameter))=location(s,key,index)else{return false};
    let value=value.clamp(0.,1.);let mut changed=false;
    for route in s.project.plugin_modulation.iter_mut().filter(|p|p.owner==owner)
        .flat_map(|p|&mut p.routes).filter(|r|r.parameter==parameter) {
        if route.base!=value {route.base=value;changed=true;}
    }
    if changed {
        s.params.playback.remove(&os_model::target::decode(owner.target(parameter)));
        s.piano.dirty=true;
    }
    changed
}

pub(crate) fn snapshot(s:&State,key:usize)->Vec<(u16,f64)> {
    let Some(owner)=super::owner(s,key)else{return Vec::new()};
    s.project.plugin_modulation.iter().filter(|p|p.owner==owner).flat_map(|p|&p.routes)
        .map(|r|(r.parameter,r.base)).collect::<std::collections::BTreeMap<_,_>>().into_iter().collect()
}
pub(crate) fn restore(s:&mut State,key:usize,values:&[(u16,f64)]) {
    for &(parameter,value)in values {set(s,key,usize::from(parameter),value);}
}
/// A successful host preset/program command reads its new bases while it still
/// owns the plugin (or before a prepared replacement reaches the audio engine).
pub(crate) fn read_plugin(s:&State,key:usize,plugin:&dyn os_host::Plugin)->Vec<(u16,f64)> {
    snapshot(s,key).into_iter().filter_map(|(index,_)| {
        let info=plugin.param_info(usize::from(index))?;
        let value=plugin.param_value(info.id)?;
        value.is_finite().then_some((index,value.clamp(0.,1.)))
    }).collect()
}
pub(crate) fn all(s:&State)->std::collections::BTreeMap<(usize,usize),f64> {
    let mut out=std::collections::BTreeMap::new();
    for plugin in &s.project.plugin_modulation {
        let Some(key)=super::key(s,plugin.owner)else{continue};
        for route in &plugin.routes {out.insert((key,usize::from(route.parameter)),route.base);}
    }
    out
}
