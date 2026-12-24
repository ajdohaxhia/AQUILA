// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Host-side modulation sources. The panel never opens or changes a vendor editor itself.
use crate::{app::{App,State},playlist::{Cmd,PItem},plugins::{fx_key,fx_of}};
use os_model::modulation::{self as model,Dock,Kind,Owner,Plugin,Route,Source};
pub const VISIBILITY:&str="visible_plugin-modulation";
pub(crate) const DRAW_LFO_VISIBILITY: &str = "visible_plugin-modulation-draw-lfo";
pub(crate) const DRAG_DEPTH_VISIBILITY: &str = "visible_plugin-modulation-drag-depth";
pub const PARAMS_PER_PAGE:usize=8;
pub(crate) mod base;
mod panel;
pub(crate) use panel::{Picker, Part, Preview, command, graph_value, paint, panel_size, part_at, parts};

#[derive(Debug,Clone,Copy,PartialEq)]
pub enum Command {
 Show(bool),Dock(Dock),Add(Kind),Control(usize,i8),Program(usize,usize),Select(usize),Kind(usize,Kind),Enabled(usize),Remove(usize),
 Rate(usize,i8),Sync(usize),Depth(usize,i8),Points(usize,[f64;16]),DrawLfo(usize),
 Link(usize,u16),Unlink(usize,u16),Amount(usize,u16,i8),SetAmount(usize,u16,f64),Page(i8),LinkNew(u16),
}
#[derive(Debug,Clone,PartialEq)]
pub struct Parameter {pub index:u16,pub name:String,pub value:f64}
#[derive(Debug,Clone,PartialEq)]
pub struct View {pub picker:Option<Picker>,pub data:Plugin,pub parameters:Vec<Parameter>,pub count:usize}

pub fn owner(s:&State,key:usize)->Option<Owner>{
 Some(match fx_of(key){Some((t,k))=>Owner::Effect(t,k),None=>Owner::Channel(s.project.channels.get(key)?.index)})
}
pub fn key(s:&State,owner:Owner)->Option<usize>{match owner {Owner::Channel(c)=>s.project.channels.iter().position(|v|v.index==c),Owner::Effect(t,k)=>Some(fx_key(t,k))}}
pub fn view(s:&State,key:usize)->Option<View>{
 if !crate::workspace_visibility::shown(VISIBILITY){return None;}
 let owner=owner(s,key)?;
 let list=s.params.lists.get(&key)?;
 let mut data=s.project.plugin_modulation.iter().find(|p|p.owner==owner).cloned().unwrap_or_else(||Plugin::new(owner));data.sanitize();
 let eligible=|e:&&crate::params::Entry|e.automatable&&!e.hidden&&!e.read_only;
 let count=list.params.iter().filter(eligible).count();
 data.parameter_page=data.parameter_page.min(count.saturating_sub(1)/PARAMS_PER_PAGE);
 let parameters=list.params.iter().enumerate().filter(|(_,e)|eligible(e)).skip(data.parameter_page*PARAMS_PER_PAGE).take(PARAMS_PER_PAGE).filter_map(|(i,e)|{
  let index=u16::try_from(i).ok().filter(|i|*i<0x8000)?;
  let value=data.routes.iter().find(|r|r.parameter==index).map(|r|r.base)
   .or_else(||list.values.get(&e.id).copied()).unwrap_or(e.default).clamp(0.,1.);
  Some(Parameter{index,name:e.name.clone(),value})
 }).collect();
 Some(View{picker:None,data,parameters,count})
}
/// The generic parameter browser keeps its existing editor; a compact ordinary frame
/// supplies the same MIDI/sidechain/MOD controls when there is no vendor editor.
pub(crate) fn open_generic_frame(app:&mut App,key:usize){
 #[cfg(plugin_windows)]
 if !crate::transport::is_headless() {
  let info=if fx_of(key).is_some(){crate::mixer::fx_info(&app.state.project,&app.state.mixer,key)}else{crate::app::channel_info(&app.state.project,key)};
  if let Some(info)=info {match app.editors.open_window(&mut app.state.session.plugins,key,info){Ok(())=>{app.state.raise(crate::app::Win::Hosted(key));refresh(app);},Err(e)=>app.state.message=Some(format!("Plugin: {e}"))}}
 }
}
pub fn refresh(app:&mut App){
 #[cfg(plugin_windows)]
 for (&key,editor)in &app.editors.editors {if let Some(window)=&editor.window {window.set_modulation(view(&app.state,key));}}
}

pub fn restore_removed(s:&mut State,next:&[Plugin]){
 for old in s.project.plugin_modulation.clone() {
  let Some(key)=key(s,old.owner)else{continue};
  for route in &old.routes {
   let active=next.iter().find(|p|p.owner==old.owner).is_some_and(|p|p.routes.iter().any(|r|r.parameter==route.parameter&&p.sources.get(r.source).is_some_and(|v|v.enabled)));
   if !active {crate::params::set_param_value(s,key,usize::from(route.parameter),route.base);}
  }
 }
}
pub(crate) fn adjust(source:&mut Source,command:Command){
 match command{
 Command::Control(_,d)=>{   source.control=((source.control*20.).round()+f64::from(d)).clamp(0.,20.)/20.;}
 Command::Rate(_,d)=>{if let Some(beats)=&mut source.beats{*beats=(*beats*2f64.powi(i32::from(d))).clamp(0.0625,64.);}else{source.hz=(source.hz*2f64.powf(f64::from(d)/4.)).clamp(0.01,20.);}}
 Command::Depth(_,d)=>{source.depth=(source.depth+f64::from(d)*0.1).clamp(0.,1.);}
 _=>{}
 }
}

fn can_draw_lfo(kind: Kind) -> bool {
    !matches!(kind, Kind::Shape | Kind::Sequencer | Kind::Follower | Kind::Macro | Kind::Crossfade)
        && crate::workspace_visibility::shown(DRAW_LFO_VISIBILITY)
}

pub fn run(app:&mut App,key:usize,command:Command){
 app.state.playlist.popup=None;
 let s=&mut app.state;
 let Some(owner)=owner(s,key)else{return};
 if !crate::workspace_visibility::shown(VISIBILITY){return;}
 let display=matches!(command,Command::Show(_)|Command::Dock(_)|Command::Select(_)|Command::Page(_));
 if !display&&(crate::mixer::locked_effect(s,key)||fx_of(key).is_none()&&s.project.channels.get(key).is_some_and(|c|crate::mixer::locked(s,c.mixer_track))){s.message=Some(crate::mixer::LOCK_MESSAGE.into());return;}
 let mut next=s.project.plugin_modulation.clone();
 let at=if let Some(at)=next.iter().position(|p|p.owner==owner){at}else{
  if next.len()>=model::MAX_PLUGINS{s.message=Some("The project modulation limit has been reached.".into());return;}
  next.push(Plugin::new(owner));next.len()-1
 };
 let bindings=s.project.plugin_modulation.iter().map(|p|p.routes.iter().map(|r|r.parameter).collect::<std::collections::BTreeSet<_>>().len()).sum::<usize>();
 let p=&mut next[at];
 match command {
  Command::Show(shown) => p.shown = shown,
  Command::Dock(d)=>p.dock=d,
  Command::Add(kind)=>if p.sources.len()<model::MAX_SOURCES{
   p.selected=p.sources.len();
   p.sources.push(Source{kind,..Source::default()});
  },
  Command::Control(i,_)|Command::Rate(i,_)|Command::Depth(i,_)=>if let Some(source)=p.sources.get_mut(i){adjust(source,command);},
  Command::Program(i,slot)=>if let Some(op)=p.sources.get_mut(i).and_then(|s|s.program.get_mut(slot)){
   *op=(*op+1)%7;
  },
  Command::Select(i)=>p.selected=i.min(p.sources.len().saturating_sub(1)),
  Command::Kind(i, kind) => if let Some(source) = p.sources.get_mut(i) { source.kind = kind; },
  Command::DrawLfo(i) => {
   let Some(source) = p.sources.get_mut(i).filter(|s| can_draw_lfo(s.kind)) else { return };
   // Sample one unscaled cycle. The drawn shape keeps the original playback phase and depth.
   let cycle = Source { enabled: true, phase: 0., depth: 1., ..source.clone() };
   source.points = std::array::from_fn(|i| cycle.value(i as f64 / cycle.points.len() as f64));
   source.kind = Kind::Shape;
  },
  Command::Enabled(i)=>if let Some(source)=p.sources.get_mut(i){source.enabled=!source.enabled;},
  Command::Remove(i)=>if i<p.sources.len(){p.sources.remove(i);p.routes.retain(|r|r.source!=i);for r in &mut p.routes{if r.source>i{r.source-=1;}}},
  Command::Sync(i)=>if let Some(source)=p.sources.get_mut(i){source.beats=if source.beats.is_some(){None}else{Some(4.)};},
  Command::Points(i,points)=>if let Some(source)=p.sources.get_mut(i){if matches!(source.kind,Kind::Shape|Kind::Sequencer){source.points=points;}},
  cmd @ (Command::Link(..)|Command::LinkNew(_))=>{
   let (source,parameter)=match cmd{Command::Link(source,parameter)=>(source,parameter),Command::LinkNew(parameter)=>{if p.sources.is_empty(){p.sources.push(Source::default());}(p.selected,parameter)},_=>unreachable!()};
   if source>=p.sources.len(){return;}
   let Some(entry)=s.params.lists.get(&key).and_then(|l|l.params.get(usize::from(parameter))).filter(|e|e.automatable&&!e.hidden&&!e.read_only)else{return};
   let old=p.routes.iter().find(|r|r.parameter==parameter).map(|r|r.base);
   let base=old.or_else(||s.params.lists.get(&key).and_then(|l|l.values.get(&entry.id).copied())).unwrap_or(entry.default).clamp(0.,1.);
   if old.is_none()&&bindings>=model::MAX_BINDINGS {s.message=Some("The project modulation parameter limit has been reached (128).".into());return;}
   if !p.routes.iter().any(|r|r.source==source&&r.parameter==parameter)&&p.routes.len()<model::MAX_ROUTES {
    let reverse=p.sources[source].kind==Kind::Crossfade && p.routes.iter().filter(|r|r.source==source).count()%2==1;
    p.routes.push(Route{source,parameter,base,amount:if reverse{-0.25}else{0.25}});
   }
   p.selected=source;
  },
  Command::Unlink(source,parameter)=>p.routes.retain(|r|r.source!=source||r.parameter!=parameter),
  Command::Amount(source,parameter,d)=>if let Some(route)=p.routes.iter_mut().find(|r|r.source==source&&r.parameter==parameter){route.amount=(route.amount+f64::from(d)*0.05).clamp(-1.,1.);},
  Command::SetAmount(source, parameter, amount) => {
   if let Some(route) = p.routes.iter_mut().find(|r| r.source == source && r.parameter == parameter) {
    route.amount = amount.clamp(-1., 1.);
   }
  }
  Command::Page(d)=>{let count=s.params.visible(key).filter(|(_,e)|e.automatable&&!e.read_only).count();let max=count.saturating_sub(1)/PARAMS_PER_PAGE;p.parameter_page=(p.parameter_page as isize+isize::from(d)).clamp(0,max as isize)as usize;},
 }
 p.sanitize();
 if next==s.project.plugin_modulation{return;}
 restore_removed(s,&next);
 crate::history::record(s,"Plugin modulation",crate::history::Snap::PluginModulation(s.project.plugin_modulation.clone()));
 s.project.plugin_modulation=next;
 if !display{s.piano.dirty=true;}
 app.invalidate();refresh(app);
}

pub fn parameter_item(s:&State,key:usize,index:usize)->Option<PItem>{
 if !crate::workspace_visibility::shown(VISIBILITY){return None;}
 let parameter=u16::try_from(index).ok().filter(|i|*i<0x8000)?;
 let view=view(s,key)?;
 let mut items=Vec::new();
 if view.data.sources.is_empty(){items.push(PItem::new("Add LFO and link",Cmd::PluginModulation(key,Command::LinkNew(parameter))));}
 for (i,source)in view.data.sources.iter().enumerate(){items.push(PItem::new(format!("Link source {}: {}",i+1,source.kind.label()),Cmd::PluginModulation(key,Command::Link(i,parameter))));}
 Some(PItem::sub("Modulation",items))
}

pub(crate) const CAPACITY_MESSAGE:&str="This operation would exceed the project's modulation limit (64 plugins / 128 parameters).";
pub(crate) fn fits(configs:&[Plugin])->bool{
 configs.len()<=model::MAX_PLUGINS&&configs.iter().map(|p|p.routes.iter().map(|r|r.parameter).collect::<std::collections::BTreeSet<_>>().len()).sum::<usize>()<=model::MAX_BINDINGS
}
pub(crate) fn copies_fit(project:&os_model::Project,owners:impl IntoIterator<Item=Owner>)->bool{
 let mut next=project.plugin_modulation.clone();for owner in owners {if let Some(p)=project.plugin_modulation.iter().find(|p|p.owner==owner){next.push(p.clone());}}
 fits(&next)
}
pub(crate) fn replacements_fit(project:&os_model::Project,replacements:impl IntoIterator<Item=(Owner,Option<Plugin>)>)->bool{
 let mut next=project.plugin_modulation.clone();for (owner,config)in replacements {next.retain(|p|p.owner!=owner);if let Some(mut p)=config{p.owner=owner;next.push(p);}}fits(&next)
}
pub(crate) fn tracks_fit(project:&os_model::Project,copies:&[crate::mixer::ChannelCopy])->bool{
 let mut next=project.plugin_modulation.clone();for c in copies{let n=c.track.index;next.retain(|p|!matches!(p.owner,Owner::Effect(t,_)if t==n));next.extend(c.modulation.clone());}fits(&next)
}

/// Copy an instrument configuration to an independent instance, before any rack reordering.
pub(crate) fn clone_owner(project:&mut os_model::Project,from:Owner,to:Owner){
 if project.plugin_modulation.len()>=model::MAX_PLUGINS{return;}
 if let Some(mut p)=project.plugin_modulation.iter().find(|p|p.owner==from).cloned(){p.owner=to;project.plugin_modulation.push(p);}
}

/// Packaged candidate check: the ordinary command, history and project persistence paths,
/// with a built-in hosted effect. It creates no native windows and opens no audio devices.
pub(crate) fn verify_workflow(){
 let mut app=App::new(None);app.plugins=crate::plugins::Plugins::builtins();
 let t=app.state.project.mixer.iter().find(|t|t.index==1).expect("factory insert").index;
 crate::mixer::track_mut(&mut app.state,t).unwrap().slots[0]=Some(os_model::SlotPlugin{ id: os_model::Id::NONE,midi:Default::default(),name:crate::plugins::EQ_FILE_NAME.into(),state:lemon_parametric_eq_2::params::default_state()});
 app.sync_effects();app.params_tick();let key=fx_key(t,0);
 crate::playlist::run(&mut app,Cmd::PluginModulation(key,Command::Show(true)));run(&mut app,key,Command::Add(Kind::Random));crate::playlist::run(&mut app,Cmd::PluginModulation(key,Command::Link(0,0)));
 let original=app.state.project.plugin_modulation.clone();assert!(original.iter().any(|p|p.owner==Owner::Effect(t,0)&&p.shown&&p.routes.len()==1));
 let shown = view(&app.state, key).unwrap();
 let button = parts(&shown, os_ui::Rect::new(0., 0., 646., 322.)).into_iter()
  .find(|(_, part)| *part == Part::DrawLfo).expect("Draw LFO button").1;
 run(&mut app, key, command(&shown, button).expect("Draw LFO action"));
 assert_eq!(app.state.project.plugin_modulation[0].sources[0].kind, Kind::Shape);
 assert_eq!(app.state.project.plugin_modulation[0].routes, original[0].routes);
 println!("Draw LFO and its parameter links verified");
 run(&mut app,key,Command::Show(false));assert!(!view(&app.state,key).unwrap().data.shown);assert_eq!(app.state.project.plugin_modulation[0].routes,original[0].routes);
 let temp=tempfile::tempdir().unwrap();let path=temp.path().join("Modulation verification.lmn");app.save_to(path.clone());assert!(path.is_file(),"{:?}",app.state.message);
 let reopened=os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(path).unwrap()).unwrap()).unwrap();assert_eq!(reopened.plugin_modulation,app.state.project.plugin_modulation);
 run(&mut app,key,Command::Unlink(0,0));assert!(app.state.project.plugin_modulation[0].routes.is_empty());crate::history::undo(&mut app.state);assert_eq!(app.state.project.plugin_modulation[0].routes,original[0].routes);crate::history::redo(&mut app.state);assert!(app.state.project.plugin_modulation[0].routes.is_empty());
 // Hosted instances retire to main-thread TLS. Destroy them while Windows and
 // their native workers are still alive, rather than at process TLS teardown.
 app.transport.shutdown();drop(app);crate::plugins::sweep_retired();
}

#[cfg(test)]mod tests {
 use super::*;
 fn config(owner:Owner)->Plugin {Plugin{owner,shown:false,sources:vec![Source::default()],routes:vec![Route{source:0,parameter:0,base:0.5,amount:0.25}],..Plugin::default()}}
 fn eq_app()->(App,usize){
  let mut app=App::new(None);*app.state.project = crate::app::test_project();app.reset_hosted();app.plugins=crate::plugins::Plugins::builtins();
  app.state.project.mixer[2].slots[1]=Some(os_model::SlotPlugin{ id: os_model::Id::NONE,midi:Default::default(),name:crate::plugins::EQ_FILE_NAME.into(),state:lemon_parametric_eq_2::params::default_state()});
  app.sync_effects();app.params_tick();(app,fx_key(2,1))
 }
 #[test]fn packaged_modulation_verifier_releases_native_instances_before_tls_exit(){
  crate::plugins::sweep_retired();assert_eq!(crate::plugins::retired_count(),0);
  verify_workflow();assert_eq!(crate::plugins::retired_count(),0,"native plugins must be destroyed before process TLS teardown");
 }
 #[test]fn cloning_at_global_capacity_is_atomic_and_replacements_keep_their_budget(){
  let mut app=App::new(None);*app.state.project = crate::app::test_project();
  while app.state.project.channels.len()<8 {crate::app::add_plugin_channel(&mut app.state.project,"Budget fixture");}
  for i in 0..8 {let mut p=config(Owner::Channel(i));p.routes=(0..16).map(|parameter|Route{source:0,parameter,base:0.5,amount:0.25}).collect();app.state.project.plugin_modulation.push(p);}
  let before=app.state.project.clone();let history=app.state.history.len();crate::rack::clone_rows(&mut app,&[0]);assert_eq!(app.state.project,before);assert_eq!(app.state.history.len(),history);assert!(app.state.message.as_ref().unwrap().contains("modulation limit"));
  assert!(replacements_fit(&app.state.project,[(Owner::Channel(0),Some(app.state.project.plugin_modulation[0].clone()))]));
  assert!(!copies_fit(&app.state.project,[Owner::Channel(0)]));
 }
 #[test]fn rack_modules_keep_links_and_programs_across_save_remove_and_undo(){
  let (mut app,key)=eq_app();
  run(&mut app,key,Command::Show(true));
  assert!(view(&app.state,key).unwrap().data.sources.is_empty());
  for kind in [Kind::Follower,Kind::Random,Kind::Crossfade,Kind::Fold,Kind::Hold,Kind::Formula] {
   run(&mut app,key,Command::Add(kind));
  }
  run(&mut app,key,Command::Add(Kind::Macro));
  run(&mut app,key,Command::Program(5,2));
  run(&mut app,key,Command::Control(5,4));
  for parameter in [0,1] {run(&mut app,key,Command::Link(2,parameter));}
  run(&mut app,key,Command::Link(5,0));
  let saved=app.state.project.plugin_modulation.clone();
  assert_eq!(saved[0].sources.len(),6);
  assert_eq!(saved[0].sources[5].program,[1,2,1]);
  assert_eq!(saved[0].sources[5].control,0.7);
  assert_eq!(saved[0].routes[1].amount,-0.25);
  let temp=tempfile::tempdir().unwrap();let path=temp.path().join("Rack.lmn");
  app.save_to(path.clone());
  let loaded=os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(path).unwrap()).unwrap()).unwrap();
  assert_eq!(loaded.plugin_modulation,saved);
  run(&mut app,key,Command::Remove(2));
  assert_eq!(app.state.project.plugin_modulation[0].routes[0].source,4);
  crate::history::undo(&mut app.state);
  assert_eq!(app.state.project.plugin_modulation,saved);
 }
 #[test]
 fn drawn_lfo_seeds_one_cycle_preserves_routes_and_reopens() {
     let (mut app, key) = eq_app();
     run(&mut app, key, Command::Add(Kind::Hold));
     run(&mut app, key, Command::Depth(0, -4));
     run(&mut app, key, Command::Link(0, 0));
     run(&mut app, key, Command::Link(0, 1));
     let original = app.state.project.plugin_modulation[0].clone();
     let wave = Source { depth: 1., ..original.sources[0].clone() };
     run(&mut app, key, Command::DrawLfo(0));
     let drawn = &app.state.project.plugin_modulation[0];
     let source = &drawn.sources[0];
     assert_eq!(source.kind, Kind::Shape);
     assert_eq!(source.depth, original.sources[0].depth);
     assert_eq!(source.beats, original.sources[0].beats);
     assert_eq!(drawn.routes, original.routes);
     for (i, &v) in source.points.iter().enumerate() {
         let phase = i as f64 / 16.;
         assert_eq!(v, wave.value(phase));
         assert!((source.value(phase + 2.) - v * source.depth).abs() < 1e-12);
     }
     let drawn = drawn.clone();
     let mut points = drawn.sources[0].points;
     points[3] = 0.875;
     run(&mut app, key, Command::Points(0, points));
     let edited = app.state.project.plugin_modulation[0].clone();
     crate::history::undo(&mut app.state);
     assert_eq!(app.state.project.plugin_modulation[0], drawn);
     crate::history::undo(&mut app.state);
     assert_eq!(app.state.project.plugin_modulation[0], original);
     crate::history::redo(&mut app.state);
     crate::history::redo(&mut app.state);
     assert_eq!(app.state.project.plugin_modulation[0], edited);
     let dir = tempfile::tempdir().unwrap();
     let path = dir.path().join("Drawn LFO.mls");
     app.save_to(path.clone());
     let loaded = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(path).unwrap()).unwrap()).unwrap();
     assert_eq!(loaded.plugin_modulation[0], edited);
 }

 #[test]fn normal_commands_link_bypass_unlink_undo_and_save_preserve_unmodulated_values(){
  let (mut app,key)=eq_app();
  crate::playlist::run(&mut app,Cmd::PluginModulation(key,Command::Show(true)));assert!(view(&app.state,key).unwrap().data.shown);
  run(&mut app,key,Command::Add(Kind::Random));crate::playlist::run(&mut app,Cmd::PluginModulation(key,Command::Link(0,0)));
  let saved=app.state.project.plugin_modulation.clone();assert_eq!(saved[0].routes[0].base,0.5);
  run(&mut app,key,Command::Show(false));assert!(!app.state.project.plugin_modulation[0].shown);assert_eq!(app.state.project.plugin_modulation[0].routes,saved[0].routes);
  let temp=tempfile::tempdir().unwrap();let path=temp.path().join("Modulation workflow.lmn");app.save_to(path.clone());assert!(path.is_file(),"{:?}",app.state.message);
  let loaded=os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(path).unwrap()).unwrap()).unwrap();assert_eq!(loaded.plugin_modulation,app.state.project.plugin_modulation);
  assert!(crate::params::set_param_value(&mut app.state,key,0,0.9));run(&mut app,key,Command::Enabled(0));assert_eq!(crate::params::param_value(&app.state,key,0),Some(0.5));
  crate::history::undo(&mut app.state);assert!(app.state.project.plugin_modulation[0].sources[0].enabled);
  run(&mut app,key,Command::Unlink(0,0));assert!(app.state.project.plugin_modulation[0].routes.is_empty());crate::history::undo(&mut app.state);assert_eq!(app.state.project.plugin_modulation[0].routes,saved[0].routes);crate::history::redo(&mut app.state);assert!(app.state.project.plugin_modulation[0].routes.is_empty());
  let before=app.state.project.plugin_modulation.clone();crate::mixer::track_mut(&mut app.state,2).unwrap().edit_locked=true;run(&mut app,key,Command::Add(Kind::Sine));assert_eq!(app.state.project.plugin_modulation,before);
  app.state.project.plugin_modulation.push(config(Owner::Channel(0)));let routed=app.state.project.channels[0].mixer_track;crate::mixer::track_mut(&mut app.state,routed).unwrap().edit_locked=true;let before=app.state.project.plugin_modulation.clone();run(&mut app,0,Command::Add(Kind::Sine));assert_eq!(app.state.project.plugin_modulation,before,"instrument source edits respect its routed track lock");
 }
 #[test]
 fn signed_modulation_depth_survives_undo_and_save() {
     let (mut app, key) = eq_app();
     run(&mut app, key, Command::Add(Kind::Sine));
     run(&mut app, key, Command::Link(0, 0));
     run(&mut app, key, Command::SetAmount(0, 0, -0.45));
     let route = |app: &App| app.state.project.plugin_modulation[0].routes[0].clone();
     assert_eq!(route(&app).amount, -0.45);
     assert_eq!(route(&app).base, 0.5);
     crate::history::undo(&mut app.state);
     assert_eq!(route(&app).amount, 0.25);
     crate::history::redo(&mut app.state);
     assert_eq!(route(&app).amount, -0.45);
     let dir = tempfile::tempdir().unwrap();
     let path = dir.path().join("Signed modulation.lmn");
     app.save_to(path.clone());
     let bytes = std::fs::read(path).unwrap();
     let file = os_flp::FlpFile::parse(&bytes).unwrap();
     let saved = os_flp::project::load(&file).unwrap();
     assert_eq!(saved.plugin_modulation[0].routes[0], route(&app));
 }

 #[test]fn structural_lifecycle_keeps_routes_with_instances_and_undo_restores_them(){
  let mut app=App::new(None);*app.state.project = crate::app::test_project();app.state.project.plugin_modulation=vec![config(Owner::Channel(2))];
  crate::rack::clone_rows(&mut app,&[2]);assert_eq!(app.state.project.plugin_modulation.iter().map(|p|p.owner).collect::<Vec<_>>(),[Owner::Channel(2),Owner::Channel(3)]);
  crate::history::undo(&mut app.state);assert_eq!(app.state.project.plugin_modulation,[config(Owner::Channel(2))]);crate::history::redo(&mut app.state);assert_eq!(app.state.project.plugin_modulation.len(),2);
  crate::rack::delete_step(&mut app,&[2]);assert_eq!(app.state.project.plugin_modulation,[config(Owner::Channel(2))]);crate::history::undo(&mut app.state);assert_eq!(app.state.project.plugin_modulation.len(),2);
  let slot=||Some(os_model::SlotPlugin{ id: os_model::Id::NONE,midi:Default::default(),name:crate::plugins::EQ_FILE_NAME.into(),state:lemon_parametric_eq_2::params::default_state()});
  app.state.project.mixer[2].slots[1]=slot();app.state.project.plugin_modulation.push(config(Owner::Effect(2,1)));app.state.selected_mixer=2;
  crate::mixer::run(&mut app,crate::mixer::MCmd::SlotMove(1,1));assert!(app.state.project.plugin_modulation.iter().any(|p|p.owner==Owner::Effect(2,2)));
  crate::history::undo(&mut app.state);assert!(app.state.project.plugin_modulation.iter().any(|p|p.owner==Owner::Effect(2,1)));
  crate::mixer::run(&mut app,crate::mixer::MCmd::SlotDelete(1));assert!(!app.state.project.plugin_modulation.iter().any(|p|matches!(p.owner,Owner::Effect(..))));crate::history::undo(&mut app.state);assert!(app.state.project.plugin_modulation.iter().any(|p|p.owner==Owner::Effect(2,1)));
  let mut copy=crate::mixer::channel_copy(&app.state,2).unwrap();copy.track.index=3;crate::mixer::put_channel(&mut app.state,copy);assert!(app.state.project.plugin_modulation.iter().any(|p|p.owner==Owner::Effect(3,1)));
  app.state.selected_mixer=2;app.state.mixer.sel.clear();crate::mixer::run(&mut app,crate::mixer::MCmd::Delete(2));assert!(app.state.project.plugin_modulation.iter().any(|p|p.owner==Owner::Effect(2,1)),"remaining track's effect follows its new insert number");crate::history::undo(&mut app.state);assert!(app.state.project.plugin_modulation.iter().any(|p|p.owner==Owner::Effect(3,1)));
  app.state.project.plugin_modulation.push(config(Owner::Channel(0)));crate::history::replace_channel(&mut app.state,0,None,None);assert!(!app.state.project.plugin_modulation.iter().any(|p|p.owner==Owner::Channel(0)));crate::history::undo(&mut app.state);assert!(app.state.project.plugin_modulation.iter().any(|p|p.owner==Owner::Channel(0)));
 }
}
