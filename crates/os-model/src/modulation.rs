// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Project-local modulation for parameters of hosted instruments and effects.
use serde::{Deserialize, Serialize};

pub const MAX_PLUGINS: usize = 64;
pub const MAX_SOURCES: usize = 6;
pub const MAX_ROUTES: usize = 16;
pub const MAX_BINDINGS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Owner { Channel(u16), Effect(u16,u8) }
impl Owner {
    pub fn target(self, parameter:u16)->u32 {
        match self {Self::Channel(c)=>crate::target::channel_param(c,parameter),Self::Effect(t,s)=>crate::target::slot_param(t,s,parameter)}
    }
    pub fn exists(self,p:&crate::Project)->bool {
        match self {Self::Channel(c)=>p.channel(c).is_some(),Self::Effect(t,s)=>p.mixer.iter().find(|m|m.index==t).and_then(|m|m.slots.get(s as usize)).is_some_and(Option::is_some)}
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dock { Top, #[default] Bottom, Left, Right }
impl Dock {
    pub const ALL:[Self;4]=[Self::Top,Self::Bottom,Self::Left,Self::Right];
    pub fn label(self)->&'static str {match self {Self::Top=>"Top",Self::Bottom=>"Bottom",Self::Left=>"Left",Self::Right=>"Right"}}
    pub fn side(self)->bool {matches!(self,Self::Left|Self::Right)}
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind { #[default] Sine, Triangle, Saw, Square, Shape, Sequencer, Follower, Random, AttackDecay, Morph, Fold, Macro, Crossfade, Hold, Formula }
impl Kind {
    pub const ALL:[Self;15]=[Self::Sine,Self::Triangle,Self::Saw,Self::Square,Self::Shape,Self::Sequencer,Self::Follower,Self::Random,Self::AttackDecay,Self::Morph,Self::Fold,Self::Macro,Self::Crossfade,Self::Hold,Self::Formula];
    pub fn label(self)->&'static str {match self {Self::Sine=>"Sine LFO",Self::Triangle=>"Triangle LFO",Self::Saw=>"Saw LFO",Self::Square=>"Square LFO",Self::Shape=>"Drawn LFO",Self::Sequencer=>"Step sequencer",
        Self::Follower=>"Envelope follower",Self::Random=>"Random",Self::AttackDecay=>"Attack decay",
        Self::Morph=>"Morph LFO",Self::Fold=>"Wavefold LFO",Self::Macro=>"Macro knob",
        Self::Crossfade=>"Crossfader",Self::Hold=>"Sample & hold",Self::Formula=>"Formula"}}
    pub fn next(self)->Self {Self::ALL[(Self::ALL.iter().position(|k|*k==self).unwrap_or(0)+1)%Self::ALL.len()]}
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub kind:Kind,
    pub enabled:bool,
    /// Shape control, manual position or follower release, depending on kind.
    pub control:f64,
    pub program:[u8;3],
    pub hz:f64,
    /// Quarter-note beats in one cycle; None uses Hz.
    pub beats:Option<f64>,
    pub depth:f64,
    pub phase:f64,
    /// Bipolar values, linearly interpolated in Shape; held in Sequencer.
    pub points:[f64;16],
}
impl Default for Source {
    fn default()->Self {Self {kind:Kind::Sine,enabled:true,control:0.5,program:[1,2,0],hz:1.,beats:Some(4.),depth:1.,phase:0.,points:std::array::from_fn(|i|if i%2==0{0.75}else{-0.75})}}
}
impl Source {
    pub fn value(&self,phase:f64)->f64 {
        let p=(phase+self.phase).rem_euclid(1.);
        let x=p*2.-1.;
        let sine=|| (p*std::f64::consts::TAU).sin();
        let k=self.control;
        let v=match self.kind {
            Kind::Follower=>0., // audio-dependent, supplied by the mixer
            Kind::Macro=>k,Kind::Crossfade=>k*2.-1.,
            Kind::AttackDecay=>{
                let peak=0.01+0.98*k;
                if p<peak {p/peak} else {(1.-p)/(1.-peak)}
            }
            Kind::Morph=>sine()*(1.-k)+x*k,
            Kind::Fold=>1.-((sine()*(1.+8.*k)+1.).rem_euclid(4.)-2.).abs(),
            Kind::Random|Kind::Hold=>{
                // Counter-based values keep seeks and offline renders repeatable.
                let at=(phase+self.phase)*8.;
                let seed=(k*1000.).round() as u64;
                let noise=|i:u64|{
                    let mut z=i.wrapping_add(seed).wrapping_mul(0x9e3779b97f4a7c15);
                    z=(z^(z>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
                    z=(z^(z>>27)).wrapping_mul(0x94d049bb133111eb);
                    (z^(z>>31)) as f64 / u64::MAX as f64*2.-1.
                };
                let i=at.floor() as i64 as u64;
                let a=noise(i);
                if self.kind==Kind::Hold {a} else {
                    let t=at-at.floor();
                    a+(noise(i.wrapping_add(1))-a)*t*t*(3.-2.*t)
                }
            }
            Kind::Formula=>self.program.iter().fold(x,|v,op|match op {
                1=>(v*std::f64::consts::PI).sin(),2=>v.abs()*2.-1.,3=>-v,
                4=>v*v*v,5=>(v*(1.+k*7.)).clamp(-1.,1.),6=>v.signum(),_=>v
            }),
            Kind::Sine=>(p*std::f64::consts::TAU).sin(),
            Kind::Triangle=>1.-4.*(p-0.5).abs(),
            Kind::Saw=>p*2.-1.,Kind::Square=>if p<0.5{1.}else{-1.},
            Kind::Shape|Kind::Sequencer=>{let at=p*16.;let a=(at.floor()as usize).min(15);let b=(a+1)%16;
                if self.kind==Kind::Shape {self.points[a]+(self.points[b]-self.points[a])*at.fract()}else{self.points[a]}}
        };
        if self.enabled {v*self.depth}else{0.}
    }
    pub fn sanitize(&mut self){
        self.control=finite(self.control,0.5).clamp(0.,1.);
        for op in &mut self.program {*op=(*op).min(6);}
        self.hz=finite(self.hz,1.).clamp(0.01,20.);
        self.beats=self.beats.map(|v|finite(v,4.).clamp(0.0625,64.));
        self.depth=finite(self.depth,1.).clamp(0.,1.);
        self.phase=finite(self.phase,0.).rem_euclid(1.);
        for p in &mut self.points {*p=finite(*p,0.).clamp(-1.,1.);}
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub source:usize,
    pub parameter:u16,
    /// Unmodulated normalized value; kept for save/reopen and restored when unlinked.
    pub base:f64,
    pub amount:f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plugin {
    pub owner:Owner,
    pub shown:bool,
    pub dock:Dock,
    pub selected:usize,
    pub parameter_page:usize,
    pub sources:Vec<Source>,
    pub routes:Vec<Route>,
}
impl Default for Plugin {
    fn default()->Self {Self {owner:Owner::Channel(0),shown:false,dock:Dock::Bottom,selected:0,parameter_page:0,sources:Vec::new(),routes:Vec::new()}}
}
impl Plugin {
    pub fn new(owner:Owner)->Self {Self {owner,..Self::default()}}
    pub fn sanitize(&mut self){
        self.sources.truncate(MAX_SOURCES);for s in &mut self.sources{s.sanitize();}
        self.routes.truncate(MAX_ROUTES);
        self.routes.retain(|r|r.source<self.sources.len()&&r.parameter<0x8000&&r.base.is_finite()&&r.amount.is_finite());
        for r in &mut self.routes {r.base=r.base.clamp(0.,1.);r.amount=r.amount.clamp(-1.,1.);}
        let mut seen=std::collections::BTreeSet::new();self.routes.retain(|r|seen.insert((r.source,r.parameter)));
        self.selected=self.selected.min(self.sources.len().saturating_sub(1));self.parameter_page=self.parameter_page.min(4095);
    }
}
fn finite(v:f64,default:f64)->f64{if v.is_finite(){v}else{default}}

#[cfg(test)]mod tests {
    use super::*;
    #[test]fn sources_are_bounded_and_shape_and_steps_are_distinct(){
        let held=Source{kind:Kind::Hold,..Default::default()};
        assert_eq!(held.value(0.01),held.value(0.11));
        assert_ne!(held.value(0.01),held.value(1.01));
        let random=Source{kind:Kind::Random,..held.clone()};
        assert_ne!(random.value(0.01),random.value(0.11));
        let formula=Source{kind:Kind::Formula,program:[3,0,0],..Default::default()};
        assert_eq!(formula.value(0.25),0.5);
        for kind in Kind::ALL {let s=Source{kind,..Source::default()};for n in 0..1000{assert!((-1. ..=1.).contains(&s.value(n as f64/100.)));}}
        let mut s=Source{kind:Kind::Shape,points:[0.;16],..Source::default()};s.points[1]=1.;
        assert_eq!(s.value(0.03125),0.5);s.kind=Kind::Sequencer;assert_eq!(s.value(0.03125),0.);
        s.enabled=false;assert_eq!(s.value(0.1),0.);
        s.hz=f64::INFINITY;s.beats=Some(f64::NAN);s.points[0]=f64::NAN;s.depth=2.;s.sanitize();
        assert_eq!(s.hz,1.);assert_eq!(s.beats,Some(4.));assert_eq!(s.points[0],0.);assert_eq!(s.depth,1.);
    }
}
