// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Host parameter modulation reuses the ordinary offset-aware automation delivery path.
use super::param_auto::{self, ParamAuto, ParamEvent, Dest};
use os_model::{Project, target::{self, Target}, modulation::{Owner, Source, MAX_BINDINGS}};

const MAX_STEPS:usize=128;
struct Binding {target:Target,dest:Dest,index:u32,base:f64,sources:Vec<(Source,f64)>}
pub(super) struct Runtime {
    bindings:Vec<Binding>,
    // One detector per release setting, shared by all routes.
    followers:[f64;21],
    active:[bool;21],
    events:Vec<ParamEvent>,
    values:Vec<(Target,f64)>,
}
fn release_index(s:&Source)->usize {(s.control*20.).round() as usize}
impl Runtime {
    // Read the finished master block for the following render quantum, avoiding a routing cycle.
    pub(super) fn follow(&mut self, audio:&[f32], rate:u32) {
        if !self.active.contains(&true) {return;}
        let attack=(-200./rate.max(1) as f64).exp();
        for (i,&active) in self.active.iter().enumerate() {
            if !active {continue;}
            let release=(-1000./((20.+24.*i as f64)*rate.max(1) as f64)).exp();
            let env=&mut self.followers[i];
            for frame in audio.chunks_exact(2) {
                let v=f64::from(frame[0].abs().max(frame[1].abs()).min(1.));
                *env=v+(*env-v)*if v>*env {attack}else{release};
            }
        }
    }

    pub fn new(project:&Project)->Self {
        let mut bindings:Vec<Binding>=Vec::new();
        for plugin in project.plugin_modulation.iter().take(os_model::modulation::MAX_PLUGINS) {
            if !plugin.owner.exists(project){continue;}
            let mut plugin=plugin.clone();plugin.sanitize();
            for route in &plugin.routes {
                let target=target::decode(plugin.owner.target(route.parameter));
                let existing=bindings.iter().position(|b|b.target==target);
                let at=if let Some(at)=existing {at}else{
                    if bindings.len()>=MAX_BINDINGS {continue;}
                    let dest=match plugin.owner {
                        Owner::Channel(c)=>{let Some(row)=project.channels.iter().position(|ch|ch.index==c)else{continue};Dest::Channel(row)},
                        Owner::Effect(t,s)=>Dest::Slot(usize::from(t),usize::from(s)),
                    };
                    bindings.push(Binding{target,dest,index:u32::from(route.parameter),base:route.base,sources:Vec::new()});bindings.len()-1
                };
                bindings[at].sources.push((plugin.sources[route.source].clone(),route.amount));
            }
        }
        let count=bindings.len();
        let mut active=[false;21];
        for (s,_) in bindings.iter().flat_map(|b|&b.sources) {
            if s.enabled && s.kind==os_model::modulation::Kind::Follower {active[release_index(s)]=true;}
        }
        Self {bindings,active,followers:[0.;21],events:Vec::with_capacity(count*MAX_STEPS),values:Vec::with_capacity(count)}
    }
    pub fn reserve(&self,params:&mut ParamAuto){if !self.bindings.is_empty(){params.events.reserve(params.events.capacity()+self.bindings.len()*MAX_STEPS);params.ticks.reserve(params.ticks.capacity()+self.bindings.len());}}
    pub fn values(&self,out:&mut Vec<(Target,f64)>){out.extend_from_slice(&self.values);}
    pub fn apply(&mut self,params:&mut ParamAuto,frames:usize,start:u64,rate:u32,tick:u64,ppq:u16,writing:&[(Target,f64)]) {
        self.events.clear();self.values.clear();if self.bindings.is_empty(){return;}
        let step=param_auto::PARAM_STEP.max(frames.div_ceil(MAX_STEPS));
        // Automation is emitted in frame order; peak links may append offset-zero values.
        // Walk each target's original events once, never search the full list at every LFO sample.
        params.events.sort_unstable_by_key(|e|e.offset);
        for binding in &mut self.bindings {
            if let Some((_,value))=writing.iter().find(|w|w.0==binding.target){binding.base=*value;continue;}
            let mut base=binding.base;
            if let Some(e)=params.ticks.iter().rev().find(|e|e.dest==binding.dest&&e.index==binding.index){base=e.value;}
            let mut original=params.events.iter().filter(|e|e.dest==binding.dest&&e.index==binding.index).peekable();
            let mut newest=None;
            for offset in (0..frames).step_by(step) {
                while original.peek().is_some_and(|e|e.offset<=offset as u32){base=original.next().unwrap().value;}
                let seconds=(start as f64+offset as f64)/f64::from(rate.max(1));
                let beats=(tick as f64+offset as f64/frames.max(1)as f64)/f64::from(ppq.max(1));
                let delta=binding.sources.iter().map(|(source,amount)|{
                    let phase=source.beats.map_or(seconds*source.hz,|cycle|beats/cycle);
                    if source.enabled && source.kind==os_model::modulation::Kind::Follower {
                        self.followers[release_index(source)]*source.depth*amount
                    } else {source.value(phase)*amount}
                }).sum::<f64>();
                let value=(base+delta).clamp(0.,1.);
                self.events.push(ParamEvent{dest:binding.dest,index:binding.index,offset:offset as u32,value});
                newest=Some(value);
            }
            for e in original {base=e.value;}
            // This is the unmodulated value at the end of the block. The automation cache
            // already contains the end value before apply, so reading it at offset zero would
            // anticipate a later change in the current block.
            binding.base=base;
            if let Some(value)=newest {self.values.push((binding.target,value));}
        }
        // Keep touch-written targets and unrelated automation intact.
        let active=|e:&ParamEvent|self.bindings.iter().any(|b|b.dest==e.dest&&b.index==e.index&&!writing.iter().any(|w|w.0==b.target));
        params.events.retain(|e|!active(e));
        params.ticks.retain(|e|!active(e));
        for e in self.events.iter().filter(|e|e.offset==0){params.ticks.push(*e);}
        params.events.extend_from_slice(&self.events);
        params.events.sort_unstable_by_key(|e|e.offset);
    }
}

#[cfg(test)]mod tests {
    use super::*;
    use os_model::modulation::{Plugin,Route,Kind};
    #[test]fn master_follower_tracks_audio_and_releases_into_linked_parameter(){
        let mut p=Project::default();
        let mut t=os_model::MixerTrack::new(1);
        t.slots[0]=Some(os_model::SlotPlugin{id:os_model::Id::NONE,name:"Probe".into(),state:vec![],midi:Default::default()});p.mixer.push(t);
        p.plugin_modulation.push(Plugin{owner:Owner::Effect(1,0),sources:vec![Source{kind:Kind::Follower,..Default::default()}],routes:vec![Route{source:0,parameter:3,base:0.4,amount:-0.2}],..Default::default()});
        let mut rt=Runtime::new(&p);let mut pa=ParamAuto::new(true);rt.reserve(&mut pa);
        for (peak,expected) in [(0.,0.4),(1.,0.2),(0.,0.4)] {
            rt.follow(&vec![peak;192000],48000);
            pa.events.clear();pa.ticks.clear();rt.apply(&mut pa,128,0,48000,0,96,&[]);
            assert!((pa.events[0].value-expected).abs()<0.01);
        }
    }
    #[test]fn later_automation_does_not_change_the_earlier_modulation_base(){
        let mut p=Project::default();let mut t=os_model::MixerTrack::new(1);t.slots[0]=Some(os_model::SlotPlugin{id:os_model::Id::NONE,name:"Probe".into(),state:vec![],midi:Default::default()});p.mixer.push(t);
        let owner=Owner::Effect(1,0);p.plugin_modulation.push(Plugin{owner,sources:vec![Source{kind:Kind::Square,..Source::default()}],routes:vec![Route{source:0,parameter:3,base:0.4,amount:0.1}],..Plugin::default()});
        let mut rt=Runtime::new(&p);let mut pa=ParamAuto::new(true);rt.reserve(&mut pa);
        // Simulates a previous unchanged 0.4 and a first changed event at frame 64.
        pa.events.push(ParamEvent{dest:Dest::Slot(1,0),index:3,offset:64,value:0.8});
        rt.apply(&mut pa,128,0,48000,0,96,&[]);
        assert!((pa.events[0].value-0.5).abs()<1e-8);assert!((pa.events[1].value-0.9).abs()<1e-8);
        pa.events.clear();pa.ticks.clear();rt.apply(&mut pa,128,128,48000,1,96,&[]);assert!((pa.events[0].value-0.9).abs()<1e-8);
    }
    struct AudioProbe {value:f64,pending:Vec<(u32,f64)>,seen:usize}
    impl AudioProbe {fn new(value:f64)->Self{Self{value,pending:vec![],seen:0}}fn render(&mut self,l:&mut[f32],r:&mut[f32],effect:bool){
        let mut at=0;for i in 0..l.len(){while at<self.pending.len()&&self.pending[at].0 as usize<=i{self.value=self.pending[at].1;at+=1;}if effect{l[i]*=self.value as f32;r[i]*=self.value as f32;}else{l[i]=self.value as f32;r[i]=self.value as f32;}}
        self.seen+=self.pending.len();self.pending.clear();
    }}
    impl crate::Instrument for AudioProbe {fn note_on(&mut self,_:u32,_:u8,_:f32){}fn note_off(&mut self,_:u32,_:u8){}fn param(&mut self,o:u32,_:u32,v:f64){self.pending.push((o,v));}fn process(&mut self,_:u32,l:&mut[f32],r:&mut[f32]){self.render(l,r,false);}}
    impl crate::HostedEffect for AudioProbe {fn param_fx(&mut self,o:u32,_:u32,v:f64){self.pending.push((o,v));}fn process_fx(&mut self,_:u32,l:&mut[f32],r:&mut[f32]){self.render(l,r,true);}}
    fn audio_project(effect:bool)->Project{
        let ch=os_model::Channel{id:os_model::Id::NONE,lemon_icon:None,index:0,kind:os_model::ChannelKind::Plugin,name:None,plugin:None,midi_out_cc_map: None, plugin_state:None,color:None,enabled:true,volume:0.78125,pan:0.,pitch_cents:0,mixer_track:1,sample_path:None,layer_children:vec![],envelopes:Default::default(),rack:Default::default(),misc:Default::default(),sound:Default::default()};
        let mut p=Project{ppq:96,tempo:Some(120.),channels:vec![ch],patterns:vec![os_model::Pattern{number:1,..Default::default()}],mixer:(0..3).map(os_model::MixerTrack::new).collect(),..Project::default()};
        p.mixer[1].slots[0]=Some(os_model::SlotPlugin{id:os_model::Id::NONE,name:"Probe".into(),state:vec![],midi:Default::default()});
        p.plugin_modulation.push(Plugin{owner:if effect{Owner::Effect(1,0)}else{Owner::Channel(0)},shown:false,sources:vec![Source{beats:None,hz:10.,..Source::default()}],routes:vec![Route{source:0,parameter:0,base:0.4,amount:0.25}],..Plugin::default()});p
    }
    fn audio_render(p:&Project,effect:bool,block:usize)->(Vec<f32>,usize){
        use std::sync::{Arc,Mutex};let mut e=crate::Engine::new(p,&mut crate::SampleLibrary::default(),48000,crate::PlayMode::Pattern(1));
        let target=Arc::new(Mutex::new(AudioProbe::new(0.9))); // opaque saved value may be modulated; Route.base wins on first tick.
        if effect{e.set_instrument(0,Arc::new(Mutex::new(AudioProbe::new(0.5))));e.set_effect(1,0,target.clone());}else{e.set_instrument(0,target.clone());}
        e.note_on(0,60,100);let mut out=vec![];while out.len()<19200{let frames=block.min((19200-out.len())/2);let mut b=vec![0.;frames*2];e.process(&mut b);out.extend(b);}
        let seen=target.lock().unwrap().seen;(out,seen)
    }
    #[test]fn normal_engine_instrument_and_effect_modulation_change_audio_and_match_export_blocks(){
        for effect in [false,true]{let p=audio_project(effect);let (live,seen)=audio_render(&p,effect,64);let (offline,_)=audio_render(&p,effect,1024);
            assert!(seen>100);assert_eq!(live,offline,"live/export partitions differ, effect={effect}");assert!(live.iter().any(|v|v.abs()>0.01));
            let mut bypass=p.clone();bypass.plugin_modulation[0].sources[0].enabled=false;let (base,_)=audio_render(&bypass,effect,256);
            assert!(live.iter().zip(&base).any(|(a,b)|(a-b).abs()>0.01),"modulation must change rendered audio");
            let mut hidden=p.clone();hidden.plugin_modulation[0].shown=true;assert_eq!(audio_render(&hidden,effect,256).0,live,"panel visibility cannot bypass audio");
            assert!(base[1000..].iter().all(|v|v.is_finite()));
        }
    }
    #[test]fn offset_modulation_uses_automation_as_base_and_yields_to_touch(){
        let mut p=Project::default();
        let mut track=os_model::MixerTrack::new(1);track.slots[0]=Some(os_model::SlotPlugin{id:os_model::Id::NONE,name:"Probe".into(),state:Vec::new(),midi:Default::default()});p.mixer.push(track);
        let owner=Owner::Effect(1,0);let target=target::decode(owner.target(3));
        p.plugin_modulation.push(Plugin{owner,sources:vec![Source{kind:Kind::Square,beats:None,hz:1.,..Source::default()}],routes:vec![Route{source:0,parameter:3,base:0.4,amount:0.2}],..Plugin::default()});
        let mut rt=Runtime::new(&p);let mut pa=ParamAuto::new(false);rt.reserve(&mut pa);
        pa.events.push(ParamEvent{dest:Dest::Slot(1,0),offset:0,index:3,value:0.6});
        rt.apply(&mut pa,256,0,48000,0,96,&[]);
        assert_eq!(pa.events.len(),4);assert!(pa.events.iter().all(|e|(e.value-0.8).abs()<1e-8));
        pa.events.clear();pa.ticks.clear();pa.events.push(ParamEvent{dest:Dest::Slot(1,0),offset:0,index:3,value:0.7});
        rt.apply(&mut pa,256,0,48000,0,96,&[(target,0.7)]);
        assert_eq!(pa.events.len(),1);assert_eq!(pa.events[0].value,0.7);
        p.plugin_modulation[0].sources[0].enabled=false;let mut rt=Runtime::new(&p);pa.events.clear();pa.ticks.clear();
        rt.apply(&mut pa,256,0,48000,0,96,&[]);assert!(pa.events.iter().all(|e|e.value==0.4));
    }
}
