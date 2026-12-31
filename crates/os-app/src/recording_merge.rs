// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Commit a take as one editable curve per target. No work is done on the audio callback.
use crate::{app::State,playlist as pl,smart_recording::Gesture};
use os_model::{AutoMode,AutoPoint,Automation,Clip,ClipSource};

struct Layer { start:f64,end:f64,offset:f64,curve:Automation,trim:Option<crate::smart_recording::TrimBase> }
impl Layer {fn value(&self,at:f64)->f64 {self.curve.value_at(at-self.start+self.offset).unwrap_or(0.5)}}

/// Keep ordinary, complete segments in their original shape. Only clipped nonlinear segments
/// (and Smooth segments whose neighbour dependence could change) need local resampling.
fn piece(out:&mut Vec<AutoPoint>,layer:&Layer,a:f64,b:f64,origin:f64) {
    let from=a-layer.start+layer.offset;
    let to=b-layer.start+layer.offset;
    let points=&layer.curve.points;
    let i=points.partition_point(|p|p.beat<=from+1e-10);
    let start=layer.value(a);
    if out.last().is_none_or(|p|(p.value-start).abs()>1e-7) {
        out.push(AutoPoint{mode:AutoMode::Hold,..AutoPoint::new(a-origin,start)});
    }
    if let (Some(left),Some(right))=(i.checked_sub(1).and_then(|j|points.get(j)),points.get(i)) {
        if (left.beat-from).abs()<1e-9 && (right.beat-to).abs()<1e-9 && right.mode!=AutoMode::Smooth {
            out.push(AutoPoint{beat:b-origin,..*right});return;
        }
        let straight=right.tension==0. && matches!(right.mode,AutoMode::Single|AutoMode::Double|AutoMode::Single2|AutoMode::Double2|AutoMode::HalfSine|AutoMode::Single3|AutoMode::Double3);
        if straight || right.mode==AutoMode::Hold {
            out.push(AutoPoint{mode:if right.mode==AutoMode::Hold{AutoMode::Hold}else{AutoMode::Single},..AutoPoint::new(b-origin,layer.value(b))});return;
        }
        // Oscillating modes can contain up to 2,002 transitions per source segment.
        let oscillating=matches!(right.mode,AutoMode::Wave|AutoMode::Pulse|AutoMode::Stairs|AutoMode::SmoothStairs);
        let seeds=if oscillating {((8192.*(to-from)/(right.beat-left.beat).max(1e-9)).ceil() as usize).max(16)}else{8};
        for n in 0..seeds {
            let x=a+(b-a)*n as f64/seeds as f64;let y=a+(b-a)*(n+1) as f64/seeds as f64;
            refine(out,&|t|layer.value(t),x,y,layer.value(x),layer.value(y),origin,0);
        }
    }else{out.push(AutoPoint::new(b-origin,layer.value(b)));}
}
fn refine(out:&mut Vec<AutoPoint>,sample:&impl Fn(f64)->f64,a:f64,b:f64,va:f64,vb:f64,origin:f64,depth:u8) {
    let mid=(a+b)*0.5;let vm=sample(mid);
    let error=[0.25,0.5,0.75].into_iter().map(|t|(sample(a+(b-a)*t)-(va+(vb-va)*t)).abs()).fold(0.,f64::max);
    if error>0.000001 && depth<16 {
        refine(out,sample,a,mid,va,vm,origin,depth+1);refine(out,sample,mid,b,vm,vb,origin,depth+1);
    }else{out.push(AutoPoint::new(b-origin,vb));}
}

fn eval_layer(layers:&[Layer],idx:usize,mid:f64,t:f64,fallback:f64)->f64 {
    let layer=&layers[idx];
    if let Some(tb)=layer.trim {
        let base=(0..idx).rev().find(|&j|layers[j].start<=mid&&mid<layers[j].end)
            .map_or(fallback,|j|eval_layer(layers,j,mid,t,fallback));
        crate::smart_recording::apply_trim(base,layer.value(t),tb)
    } else {
        layer.value(t)
    }
}

fn trim_seeds(layers:&[Layer],idx:usize,a:f64,b:f64)->usize {
    let mid=(a+b)*0.5;
    let mut seeds=1usize;
    for j in 0..idx {
        let l=&layers[j];
        if !(l.start<=mid && mid<l.end) { continue; }
        let from=a-l.start+l.offset;
        let to=b-l.start+l.offset;
        let points=&l.curve.points;
        let i=points.partition_point(|p|p.beat<=from+1e-10);
        if let (Some(left),Some(right))=(i.checked_sub(1).and_then(|k|points.get(k)),points.get(i)) {
            if matches!(right.mode,AutoMode::Wave|AutoMode::Pulse|AutoMode::Stairs|AutoMode::SmoothStairs) {
                seeds=seeds.max(((8192.*(to-from)/(right.beat-left.beat).max(1e-9)).ceil() as usize).max(16));
            } else if right.tension!=0. || !matches!(right.mode,AutoMode::Single|AutoMode::Hold) {
                seeds=seeds.max(8);
            }
        }
    }
    seeds
}

fn curve(layers:&[Layer],recorded:usize,start:f64,end:f64,initial:f64)->Vec<AutoPoint> {
    let mut cuts=vec![start,end];
    for layer in layers {
        cuts.extend([layer.start,layer.end]);
        cuts.extend(layer.curve.points.iter().map(|p|p.beat+layer.start-layer.offset).filter(|&b|b>layer.start&&b<layer.end));
    }
    cuts.retain(|x|x.is_finite()&&*x>=start&&*x<=end);cuts.sort_by(f64::total_cmp);cuts.dedup_by(|a,b|(*a-*b).abs()<1e-10);
    let mut out:Vec<AutoPoint>=Vec::new();let mut held=initial;
    for span in cuts.windows(2) {
        let (a,b)=(span[0],span[1]);let mid=(a+b)*0.5;
        // Last recorded pass wins, including loop passes; otherwise the existing audible curve wins.
        let active_idx=(recorded..layers.len()).rev().find(|&i|layers[i].start<=mid&&mid<layers[i].end)
            .or_else(||(0..recorded).rev().find(|&i|layers[i].start<=mid&&mid<layers[i].end));
        if let Some(idx)=active_idx {
            let active=&layers[idx];
            if active.trim.is_some() {
                let sample=|t:f64| eval_layer(layers,idx,mid,t,held);
                let start_v=sample(a);
                if out.last().is_none_or(|p|(p.value-start_v).abs()>1e-7) {
                    out.push(AutoPoint{mode:AutoMode::Hold,..AutoPoint::new(a-start,start_v)});
                }
                let seeds=trim_seeds(layers,idx,a,b);
                for n in 0..seeds {
                    let x=a+(b-a)*n as f64/seeds as f64;let y=a+(b-a)*(n+1) as f64/seeds as f64;
                    refine(&mut out,&sample,x,y,sample(x),sample(y),start,0);
                }
                // Keep `held` on the pre-trim baseline when trimming over empty space.
                if let Some(under_idx)=(0..idx).rev().find(|&j|layers[j].start<=mid&&mid<layers[j].end&&layers[j].trim.is_none()) {
                    held=layers[under_idx].value(b);
                }
            } else {
                piece(&mut out,active,a,b,start);held=active.value(b);
            }
        }
        else {
            if out.is_empty(){out.push(AutoPoint::new(a-start,held));}
            out.push(AutoPoint{mode:AutoMode::Hold,..AutoPoint::new(b-start,held)});
        }
    }
    // Collapse only redundant flat points; never erase a step or reshape a curved segment.
    let mut compact:Vec<AutoPoint>=Vec::new();
    for point in out {
        let n=compact.len();
        if n>=2 && compact[n-2].value==point.value && compact[n-1].value==point.value
            && matches!(point.mode,AutoMode::Single|AutoMode::Hold) && compact[n-1].tension==0. && point.tension==0.
            && matches!(compact[n-1].mode,AutoMode::Single|AutoMode::Hold) {compact.pop();}
        compact.push(point);
    }
    compact
}

/// Selected placements arrive in timeline order, with file order breaking ties.
pub(crate) fn merge_placements(
    clips: &[(&Clip, &Automation)],
    ppq: u16,
    span: &Clip,
) -> Vec<AutoPoint> {
    let beats = |tick| f64::from(tick) / f64::from(ppq.max(1));
    let layers: Vec<_> = clips.iter().map(|&(clip, automation)| Layer {
        start: beats(clip.position),
        end: beats(clip.end()),
        offset: clip.window.map_or(0., |window| window.0),
        curve: automation.clone(),
        trim: None,
    }).collect();
    curve(&layers, 0, beats(span.position), beats(span.end()), 0.5)
}

pub(super) fn commit(s:&mut State,target:u32,gestures:&[Gesture],initial:f64)->bool {
    let ppq=f64::from(s.project.ppq.max(1));
    let mut old:Vec<(usize,Clip,Automation)>=pl::clips(s).iter().enumerate().filter_map(|(i,c)|{
        let ClipSource::Channel(ch)=c.source else{return None;};
        let a=s.project.automation(ch)?;
        (!c.muted && pl::track_on(s,c.track) && a.targets.contains(&target)).then(||(i,c.clone(),a.clone()))
    }).collect();
    old.sort_by_key(|(i,c,_)|(c.position,*i));
    let start=gestures.iter().map(|g|g.start).chain(old.iter().map(|(_,c,_)|c.position)).min().unwrap();
    let end=gestures.iter().map(|g|g.end).chain(old.iter().map(|(_,c,_)|c.end())).max().unwrap();
    if old.iter().any(|(_,c,_)|pl::track_info(s,c.track).is_some_and(|r|r.locked||r.frozen.is_some()||r.folder)) {return false;}
    if old.is_empty() && pl::recording_destination(s,target,start,end).is_none(){return false;}
    let mut layers=Vec::new();
    // Pattern event lanes are lower-priority automation, and Touch restores their latest value.
    let has_events=matches!(os_model::target::decode(target),os_model::target::Target::ChannelVolume(_)|os_model::target::Target::ChannelPan(_)|os_model::target::Target::ChannelPitch(_));
    let schedule=if has_events{os_engine::engine::schedule_controls(&s.project,os_engine::PlayMode::Song)}else{Vec::new()};
    let mut events:Vec<_>=schedule.into_iter()
        .filter(|&(tick,kind,_)|tick<u64::from(end)&&kind==target)
        .filter_map(|(tick,_,value)|os_model::InitControl{head:0,target,value}.unit().map(|value|(tick,value))).collect();
    events.sort_by_key(|e|e.0);
    if let Some(&(first,_))=events.first() {
        let mut points=Vec::new();
        for (tick,value) in events {points.push(AutoPoint{mode:AutoMode::Hold,..AutoPoint::new((tick-first) as f64/ppq,value)});}
        layers.push(Layer{start:first as f64/ppq,end:f64::from(end)/ppq,offset:0.,curve:Automation{channel:0,targets:vec![target],points,header:Vec::new(),tail:Vec::new(),lfo:Default::default()},trim:None});
    }
    layers.extend(old.iter().map(|(_,c,a)|Layer{start:f64::from(c.position)/ppq,end:f64::from(c.end())/ppq,offset:c.window.map_or(0.,|w|w.0),curve:a.clone(),trim:None}));
    let recorded=layers.len();
    for g in gestures {
        layers.push(Layer{start:f64::from(g.start)/ppq,end:f64::from(g.end)/ppq,offset:0.,
            curve:Automation{channel:0,targets:vec![target],points:g.points.clone(),header:Vec::new(),tail:Vec::new(),lfo:Default::default()},trim:g.trim});
    }
    let points=curve(&layers,recorded,f64::from(start)/ppq,f64::from(end)/ppq,initial);
    let reusable=old.iter().find(|(_,_,a)|a.targets==[target] && s.project.arrangements.iter().flat_map(|a|&a.clips).filter(|c|c.source==ClipSource::Channel(a.channel)).count()==1);
    // Tail plus Playlist includes any independent copies needed for shared/multi-target curves.
    let tail=crate::history::Snap::Tail(Box::new(crate::history::Tail::now(s,s.project.channels.len())));
    pl::snapshot_with(s,"Record automation",tail);
    let (ch,mut clip)=if let Some((_,clip,a))=reusable {(a.channel,clip.clone())}else {
        let ch=if let Some((_,clip,_))=old.first(){pl::recorded_automation_on_row(s,target,&gestures[0].name,start,end,initial,clip.track)}
            else{pl::recorded_automation(s,target,&gestures[0].name,start,end,initial).unwrap()};
        (ch,pl::clips(s).last().unwrap().clone())
    };
    // Remove only current-arrangement instances of this target. Shared source curves and other
    // arrangements remain intact. Multi-target clips get an independent copy of their other links.
    let mut replacements=std::collections::HashMap::new();
    for (index,original,a) in &old {
        if a.targets.len()>1 {
            let id=s.project.channels.iter().map(|c|c.index).max().unwrap_or(0)+1;
            let mut channel=s.project.channel(a.channel).unwrap().clone();channel.index=id;s.project.channels.push(channel);
            let mut other=a.clone();other.channel=id;other.targets.retain(|&t|t!=target);s.project.automations.push(other);
            let mut c=original.clone();c.source=ClipSource::Channel(id);replacements.insert(*index,c);
            if s.playlist.automation_owners.contains_key(&a.channel){s.playlist.automation_owners.insert(id,original.track);}
        }
    }
    let indexes:std::collections::HashSet<_>=old.iter().map(|(i,_,_)|*i).collect();
    let clips=std::mem::take(&mut pl::arr_mut(s).clips);
    pl::arr_mut(s).clips=clips.into_iter().enumerate().filter_map(|(i,c)|{
        if indexes.contains(&i){replacements.remove(&i)}else if c.source==ClipSource::Channel(ch){None}else{Some(c)}
    }).collect();
    clip.position=start;clip.length=end-start;clip.window=None;clip.source=ClipSource::Channel(ch);
    s.project.automation_mut(ch).unwrap().points=points;
    let row=clip.track;pl::arr_mut(s).clips.push(clip);
    if old.iter().any(|(_,_,a)|s.playlist.automation_owners.contains_key(&a.channel)) || s.playlist.automation_owners.contains_key(&ch)
        || pl::clips(s).iter().any(|c|c.track==row&&matches!(c.source,ClipSource::Pattern(_))) {
        s.playlist.automation_owners.insert(ch,row);s.playlist.automation_views.insert(row,ch);s.playlist.automation_last.insert(row,ch);
    }
    s.playlist.sel=vec![pl::clips(s).len()-1];s.playlist.track=row;s.playlist.source=Some(ClipSource::Channel(ch));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use os_model::target;
    fn app()->App {
        crate::settings_file::set_flag("rec_automation",true);crate::settings_file::set_flag("rec_filter_explicit",true);
        crate::settings_file::set_flag("automation_record_latch",false);crate::settings_file::set_flag("automation_record_trim",false);crate::settings_file::set_flag("automation_record_separate_clips",false);
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        app.state.project.patterns[0].notes.push(os_model::Note::step(0,0));
        pl::arr_mut(&mut app.state).clips=vec![Clip::new(0,768,3,ClipSource::Pattern(1))];
        app.state.rec.armed=true;app
    }
    fn gesture(app:&mut App,t:u32,start:u32,end:u32,v:f64) {
        app.transport.pretend_at(f64::from(start),true);app.smart_begin_parameter(t,0.5,true);
        app.smart_record_value(t,"Volume".into(),v);
        app.transport.pretend_at(f64::from(end),true);app.smart_end_parameter(t);
    }
    fn finish(app:&mut App){app.transport.stop();app.smart_record_tick();}
    fn placed(s:&State,t:u32)->Vec<&Clip>{pl::clips(s).iter().filter(|c|matches!(c.source,ClipSource::Channel(ch) if s.project.automation(ch).is_some_and(|a|a.targets.contains(&t)))).collect()}
    #[test]
    fn repeated_gestures_and_later_takes_reuse_one_clip_without_gap_ramps() {
        let mut app=app();let t=target::channel(0,target::CHANNEL_VOLUME);
        gesture(&mut app,t,96,144,0.2);gesture(&mut app,t,240,288,0.8);finish(&mut app);
        let clips=placed(&app.state,t);assert_eq!(clips.len(),1);assert_eq!((clips[0].track,clips[0].position,clips[0].end()),(3,96,288));
        let ClipSource::Channel(ch)=clips[0].source else{panic!()};
        assert!((app.state.project.automation(ch).unwrap().value_at(1.).unwrap()-0.2).abs()<1e-6);
        let before=app.state.project.automation(ch).unwrap().clone();
        gesture(&mut app,t,336,384,0.4);finish(&mut app);
        assert_eq!(placed(&app.state,t).len(),1);assert_eq!(placed(&app.state,t)[0].source,ClipSource::Channel(ch));
        assert_eq!(placed(&app.state,t)[0].end(),384);
        assert_eq!(crate::history::undo(&mut app.state).as_deref(),Some("Record automation"));
        assert_eq!(app.state.project.automation(ch),Some(&before));assert_eq!(placed(&app.state,t)[0].end(),288);
        crate::history::redo(&mut app.state);assert_eq!(placed(&app.state,t)[0].end(),384);
        let bytes=os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
        app.state.session.project=crate::locked::Locked::new(os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap());
        gesture(&mut app,t,480,528,0.6);finish(&mut app);
        assert_eq!(placed(&app.state,t).len(),1);assert_eq!(placed(&app.state,t)[0].end(),528);
    }
    #[test]
    fn untouched_curves_and_later_clips_survive_recording_and_loop_overwrites() {
        let mut app=app();let t=target::channel(0,target::CHANNEL_VOLUME);
        let ch=pl::create_automation(&mut app.state,t,"Existing",0.1);
        let points=vec![AutoPoint::new(0.,0.1),AutoPoint{tension:0.6,..AutoPoint::new(2.,0.9)},AutoPoint::new(8.,0.3)];
        app.state.project.automation_mut(ch).unwrap().points=points;
        let original=app.state.project.automation(ch).unwrap().clone();
        gesture(&mut app,t,96,144,0.25);gesture(&mut app,t,288,336,0.75);
        // Another loop pass replaces only its touched part of the earlier take.
        gesture(&mut app,t,108,120,0.6);finish(&mut app);
        assert_eq!(placed(&app.state,t).len(),1);
        let merged=app.state.project.automation(ch).unwrap();
        for tick in [24.,72.,150.,180.,240.,350.,600.] {
            assert!((merged.value_at(tick/96.).unwrap()-original.value_at(tick/96.).unwrap()).abs()<0.00001,"untouched tick {tick}");
        }
        for (tick,want) in [(100.,0.25),(110.,0.6),(130.,0.25),(300.,0.75)] {
            assert!((merged.value_at(tick/96.).unwrap()-want).abs()<1e-6);
        }
    }
    #[test]
    fn shared_sources_and_other_parameter_links_are_not_overwritten() {
        let mut app=app();let t=target::channel(0,target::CHANNEL_VOLUME);let other=target::channel(0,target::CHANNEL_PAN);
        let ch=pl::create_automation(&mut app.state,t,"Shared",0.3);
        app.state.project.automation_mut(ch).unwrap().targets.push(other);
        let original=app.state.project.automation(ch).unwrap().clone();
        let mut another=app.state.project.arrangement().unwrap().clone();another.number+=1;
        app.state.project.arrangements.push(another.clone());app.state.history.reset();
        gesture(&mut app,t,96,192,0.8);finish(&mut app);
        assert_eq!(placed(&app.state,t).len(),1);assert_eq!(placed(&app.state,other).len(),1);
        assert_eq!(app.state.project.automation(ch),Some(&original));
        assert_eq!(app.state.project.arrangements.last(),Some(&another));
        crate::history::undo(&mut app.state);assert_eq!(placed(&app.state,t)[0].source,ClipSource::Channel(ch));
        crate::history::redo(&mut app.state);assert_eq!(placed(&app.state,t).len(),1);assert_eq!(placed(&app.state,other).len(),1);
    }
    #[test]
    fn checkpoint_and_cancel_keep_one_clip_and_separate_mode_is_optional() {
        let mut app=app();let t=target::channel(0,target::CHANNEL_VOLUME);
        gesture(&mut app,t,96,144,0.2);app.smart_checkpoint();
        gesture(&mut app,t,240,288,0.8);app.smart_checkpoint();assert_eq!(placed(&app.state,t).len(),1);
        let saved=app.state.project.automation(app.state.project.automations[0].channel).unwrap().clone();
        gesture(&mut app,t,336,384,0.4);app.smart_cancel();assert_eq!(app.state.project.automations[0],saved);
        app.rec_cmd(crate::record::RecCmd::SeparateAutomationClips(true));
        gesture(&mut app,t,480,528,0.6);gesture(&mut app,t,576,624,0.7);finish(&mut app);
        assert_eq!(placed(&app.state,t).len(),3);
    }
    #[test]
    fn one_clip_is_default_and_visibility_does_not_change_the_setting() {
        assert!(!crate::smart_recording::separate_clips());
        let mut app=App::new(None);app.record_menu(10.,10.);
        let shows_separate = |app: &App| app.state.playlist.popup.as_ref().unwrap().items.iter()
            .flat_map(|group| &group.children).any(|i| i.label == "Record as separate clips");
        assert!(shows_separate(&app));
        app.rec_cmd(crate::record::RecCmd::SeparateAutomationClips(true));
        crate::settings_file::set_flag(crate::smart_recording::CLIPS_VISIBILITY,false);app.record_menu(10.,10.);
        assert!(!shows_separate(&app));
        assert!(crate::smart_recording::separate_clips());
    }
    #[test]
    fn overlapping_windowed_clips_and_pattern_events_keep_their_gap_values() {
        let mut app=app();let t=target::channel(0,target::CHANNEL_VOLUME);
        app.state.project.patterns[0].controls=vec![os_model::ControlPoint::new(0,0,0,3840),os_model::ControlPoint::new(180,0,0,7680)];
        gesture(&mut app,t,96,144,0.2);gesture(&mut app,t,240,288,0.8);finish(&mut app);
        let ClipSource::Channel(ch)=placed(&app.state,t)[0].source else{panic!()};
        let curve=app.state.project.automation(ch).unwrap();
        assert!((curve.value_at(60./96.).unwrap()-0.3).abs()<1e-6);
        assert!((curve.value_at(110./96.).unwrap()-0.6).abs()<1e-6);
        let later=pl::recorded_automation(&mut app.state,t,"Later",192,384,0.1).unwrap();
        app.state.project.automation_mut(later).unwrap().points=vec![AutoPoint::new(0.,0.),AutoPoint::new(4.,1.)];
        pl::arr_mut(&mut app.state).clips.last_mut().unwrap().window=Some((1.,3.));
        gesture(&mut app,t,216,240,0.9);finish(&mut app);
        assert_eq!(placed(&app.state,t).len(),1);
        let ClipSource::Channel(ch)=placed(&app.state,t)[0].source else{panic!()};
        let p=app.state.project.automation(ch).unwrap();
        assert!((p.value_at((228.-96.)/96.).unwrap()-0.9).abs()<1e-6);
        assert!((p.value_at((300.-96.)/96.).unwrap()-(1.+108./96.)/4.).abs()<1e-6);
        let mut e=os_engine::Engine::new(&app.state.project,&mut os_engine::SampleLibrary::default(),48000,os_engine::PlayMode::Song);
        e.seek_tick(228);e.next_tick();let mut values=Vec::new();e.automation_values(&mut values);
        assert!(values.iter().any(|(target,value)|*target==os_model::target::Target::ChannelVolume(0)&&(*value-0.9).abs()<1e-6));
    }
    #[test]
    fn latch_checkpoints_extend_one_curve_and_locked_takes_keep_their_mode() {
        let mut app=app();let t=target::channel(0,target::CHANNEL_VOLUME);
        crate::settings_file::set_flag("automation_record_latch",true);
        gesture(&mut app,t,96,144,0.2);app.transport.pretend_at(192.,true);app.smart_checkpoint();
        app.transport.pretend_at(288.,true);app.smart_record_tick();finish(&mut app);
        assert_eq!(placed(&app.state,t).len(),1);assert_eq!(placed(&app.state,t)[0].end(),288);
        pl::arr_mut(&mut app.state).tracks[3].locked=true;
        gesture(&mut app,t,336,384,0.7);finish(&mut app);assert!(app.smart_pending());
        assert!(app.rec_cmd(crate::record::RecCmd::SeparateAutomationClips(true)).is_some());
        assert!(!crate::smart_recording::separate_clips());
        pl::arr_mut(&mut app.state).tracks[3].locked=false;app.smart_finish();
        assert!(!app.smart_pending());assert_eq!(placed(&app.state,t).len(),1);assert_eq!(placed(&app.state,t)[0].end(),384);
    }

    #[test]
    fn trim_raises_volume_curve_in_db_preserves_outside_clamps_and_undoes_in_one_step() {
        let mut app = app();
        app.state.project.playlist_loop = Some((0, 768));
        // Reset flags cleanly around this test.
        let _saved_mode = crate::smart_recording::mode();
        crate::settings_file::set_flag("automation_record_separate_clips", false);
        let t = os_model::target::mixer(1, os_model::target::MIXER_VOLUME);
        let ch = pl::create_automation(&mut app.state, t, "Mixer Vol", 0.5);
        // Ramping curve spanning beats 0..8 (0..768 ticks): 0.4 -> 0.7 -> 0.95 -> 0.5.
        app.state.project.automation_mut(ch).unwrap().points = vec![
            AutoPoint::new(0.0, 0.4),
            AutoPoint::new(2.0, 0.7),
            AutoPoint::new(4.0, 0.95),
            AutoPoint::new(8.0, 0.5),
        ];
        let original = app.state.project.automation(ch).unwrap().clone();
        // Menu lists exactly "Trim" alongside Touch and Latch.
        crate::settings_file::set_flag(crate::smart_recording::MODE_VISIBILITY, true);
        app.record_menu(10.0, 10.0);
        let auto_mode = app.state.playlist.popup.as_ref().unwrap().items.iter()
            .flat_map(|g| &g.children).find(|i| i.label == "Automation mode").unwrap();
        assert!(auto_mode.children.iter().any(|i| i.label == "Trim"), "menu must offer plain 'Trim'");

        app.rec_cmd(crate::record::RecCmd::AutomationTrim);
        assert_eq!(crate::smart_recording::mode(), crate::smart_recording::Mode::Trim);
        // Move fader from unity (0.8, 0 dB) up by +3 dB during ticks 144..432.
        let base0 = 0.8;
        let plus3_gain = os_engine::laws::fader_gain(base0) * 10f64.powf(3.0 / 20.0);
        let plus3 = os_engine::laws::fader_of_gain(plus3_gain);
        app.transport.pretend_at(144.0, true);
        app.smart_begin_parameter(t, base0, true);
        app.smart_record_value(t, "Mixer Vol".into(), plus3);
        app.transport.pretend_at(432.0, true);
        app.smart_end_parameter(t);
        finish(&mut app);

        let merged = app.state.project.automation(ch).unwrap();
        // Outside the touched span [144, 432] ticks (1.5..4.5 beats): completely unchanged.
        for tick in [0.0, 48.0, 96.0, 120.0, 480.0, 600.0, 720.0] {
            assert!(
                (merged.value_at(tick / 96.0).unwrap() - original.value_at(tick / 96.0).unwrap()).abs() < 1e-5,
                "untouched tick {tick}"
            );
        }
        // Inside the touched span: every point rises by +3 dB, clamped at 1.0 (+5.6 dB ceiling).
        for tick in [192.0, 240.0, 300.0] {
            let base = original.value_at(tick / 96.0).unwrap();
            let want = os_engine::laws::fader_of_gain(os_engine::laws::fader_gain(base) * 10f64.powf(3.0 / 20.0)).clamp(0.0, 1.0);
            let got = merged.value_at(tick / 96.0).unwrap();
            assert!((got - want).abs() < 0.002, "tick {tick}: got {got}, want {want} (base {base})");
        }
        assert!((merged.value_at(384.0 / 96.0).unwrap() - 1.0).abs() < 1e-5, "0.95 + 3 dB clamps at 1.0");

        // Single Undo restores original curve completely.
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Record automation"));
        assert_eq!(app.state.project.automation(ch), Some(&original));

        // Non-volume control (Pan): linear value delta, clamped to [0, 1].
        let pan = os_model::target::mixer(1, os_model::target::MIXER_PAN);
        let pch = pl::create_automation(&mut app.state, pan, "Pan", 0.5);
        app.state.project.automation_mut(pch).unwrap().points = vec![
            AutoPoint::new(0.0, 0.3),
            AutoPoint::new(4.0, 0.9),
            AutoPoint::new(8.0, 0.5),
        ];
        let porig = app.state.project.automation(pch).unwrap().clone();
        app.transport.pretend_at(96.0, true);
        app.smart_begin_parameter(pan, 0.5, true);
        app.smart_record_value(pan, "Pan".into(), 0.7); // +0.2 delta
        app.transport.pretend_at(480.0, true);
        app.smart_end_parameter(pan);
        finish(&mut app);
        let pmerged = app.state.project.automation(pch).unwrap();
        assert!((pmerged.value_at(48.0 / 96.0).unwrap() - porig.value_at(48.0 / 96.0).unwrap()).abs() < 1e-5);
        assert!((pmerged.value_at(192.0 / 96.0).unwrap() - (porig.value_at(192.0 / 96.0).unwrap() + 0.2)).abs() < 0.002);
        assert!((pmerged.value_at(384.0 / 96.0).unwrap() - 1.0).abs() < 1e-5, "0.9 + 0.2 clamps at 1.0");
        assert!((pmerged.value_at(600.0 / 96.0).unwrap() - porig.value_at(600.0 / 96.0).unwrap()).abs() < 1e-5);

        // Switching back to Touch/Latch clears Trim.
        app.rec_cmd(crate::record::RecCmd::AutomationMode(false));
        assert_eq!(crate::smart_recording::mode(), crate::smart_recording::Mode::Touch);
        app.rec_cmd(crate::record::RecCmd::AutomationMode(true));
        assert_eq!(crate::smart_recording::mode(), crate::smart_recording::Mode::Latch);
        crate::smart_recording::set_mode(_saved_mode);
    }

    #[test]
    fn trim_second_gesture_uses_fresh_base_and_stacks_on_prior_trim_pass() {
        let mut app = app();
        app.state.project.playlist_loop = Some((0, 768));
        let _saved_mode = crate::smart_recording::mode();
        crate::settings_file::set_flag("automation_record_separate_clips", false);
        let t = os_model::target::mixer(1, os_model::target::MIXER_VOLUME);
        let ch = pl::create_automation(&mut app.state, t, "Mixer Vol", 0.8);
        app.state.project.automation_mut(ch).unwrap().points = vec![
            AutoPoint::new(0.0, 0.6),
            AutoPoint::new(8.0, 0.6),
        ];
        app.rec_cmd(crate::record::RecCmd::AutomationTrim);
        // Gesture 1: grab at 0.8, raise +3 dB during ticks 96..288.
        let p3 = os_engine::laws::fader_of_gain(os_engine::laws::fader_gain(0.8) * 10f64.powf(3.0 / 20.0));
        app.transport.pretend_at(96.0, true);
        app.smart_begin_parameter(t, 0.8, true);
        app.smart_record_value(t, "Mixer Vol".into(), p3);
        app.transport.pretend_at(288.0, true);
        app.smart_end_parameter(t);
        // Gesture 2 (SAME recording pass!): grab at 0.4 and hold 0.4 (0 dB delta!) during ticks 384..576.
        // Bug: if smart.initial stays stuck at 0.8, holding 0.4 drops the curve drastically instead of leaving 0.6!
        app.transport.pretend_at(384.0, true);
        app.smart_begin_parameter(t, 0.4, true);
        app.smart_record_value(t, "Mixer Vol".into(), 0.4);
        app.transport.pretend_at(576.0, true);
        app.smart_end_parameter(t);
        // Gesture 3 (overlapping gesture 1 — e.g. pass 2 in a loop): grab at 0.8, raise +2 dB during ticks 144..240.
        let p2 = os_engine::laws::fader_of_gain(os_engine::laws::fader_gain(0.8) * 10f64.powf(2.0 / 20.0));
        app.transport.pretend_at(144.0, true);
        app.smart_begin_parameter(t, 0.8, true);
        app.smart_record_value(t, "Mixer Vol".into(), p2);
        app.transport.pretend_at(240.0, true);
        app.smart_end_parameter(t);
        finish(&mut app);

        let merged = app.state.project.automation(ch).unwrap();
        let at_g2 = merged.value_at(480.0 / 96.0).unwrap();
        assert!((at_g2 - 0.6).abs() < 0.002, "second gesture with 0 dB delta jumped to {at_g2} (expected 0.6)");
        // Overlapping pass should stack +3 dB + +2 dB = +5 dB onto 0.6, not replace +3 dB with +2 dB.
        let want_p5 = os_engine::laws::fader_of_gain(os_engine::laws::fader_gain(0.6) * 10f64.powf(5.0 / 20.0)).clamp(0.0, 1.0);
        let at_p5 = merged.value_at(192.0 / 96.0).unwrap();
        assert!((at_p5 - want_p5).abs() < 0.005, "stacked trim passes: got {at_p5}, want {want_p5}");
        crate::smart_recording::set_mode(_saved_mode);
    }

    #[test]
    fn trim_preserves_oscillating_wave_segment_under_trimmed_span() {
        let mut app = app();
        app.state.project.playlist_loop = Some((0, 768));
        let _saved_mode = crate::smart_recording::mode();
        crate::settings_file::set_flag("automation_record_separate_clips", false);
        let t = os_model::target::mixer(1, os_model::target::MIXER_PAN);
        let ch = pl::create_automation(&mut app.state, t, "Pan", 0.5);
        app.state.project.automation_mut(ch).unwrap().points = vec![
            AutoPoint::new(0.0, 0.2),
            AutoPoint { mode: AutoMode::Wave, tension: 0.8, ..AutoPoint::new(8.0, 0.8) },
        ];
        let original = app.state.project.automation(ch).unwrap().clone();
        app.rec_cmd(crate::record::RecCmd::AutomationTrim);
        app.transport.pretend_at(96.0, true);
        app.smart_begin_parameter(t, 0.5, true);
        app.smart_record_value(t, "Pan".into(), 0.55); // +0.05 linear delta
        app.transport.pretend_at(480.0, true);
        app.smart_end_parameter(t);
        finish(&mut app);

        let merged = app.state.project.automation(ch).unwrap();
        // Sample across many points inside the trimmed Wave segment: peak-to-trough must stay close to original!
        let mut max_err = 0.0_f64;
        for step in 20..=80 {
            let beat = step as f64 * 0.05; // 1.0..=4.0 beats inside trimmed span
            let want = (original.value_at(beat).unwrap() + 0.05).clamp(0.0, 1.0);
            let got = merged.value_at(beat).unwrap();
            max_err = max_err.max((got - want).abs());
        }
        assert!(max_err < 0.02, "wave segment flattened under Trim: max_err={max_err}");
        crate::smart_recording::set_mode(_saved_mode);
    }
}
