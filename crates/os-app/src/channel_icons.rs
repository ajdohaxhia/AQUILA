// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Instrument pictures shared by Channel Rack and Mixer. Selection is project data; visibility is profile data.
use crate::{app::State, control::command::Region, icons::Icon, playlist::{self, Cmd, IconOwner, Mark, PItem}};
use os_ui::{Canvas, Color, Rect};
pub const VISIBILITY: &str = "visible_channel-instrument-icons";
use os_model::channel_icons::FIRST;
const ART: &[(&str,&str)] = &[
 ("Vocals",include_str!("../assets/channel-icons/vocals.svg")),
 ("Drums",include_str!("../assets/channel-icons/drums.svg")),
 ("Kick",include_str!("../assets/channel-icons/kick.svg")),
 ("Snare",include_str!("../assets/channel-icons/snare.svg")),
 ("Hi-hat",include_str!("../assets/channel-icons/hihat.svg")),
 ("Guitar",include_str!("../assets/channel-icons/guitar.svg")),
 ("Bass",include_str!("../assets/channel-icons/bass.svg")),
 ("Keys",include_str!("../assets/channel-icons/keys.svg")),
 ("Synth",include_str!("../assets/channel-icons/synth.svg")),
 ("Strings",include_str!("../assets/channel-icons/strings.svg")),
 ("Microphone",include_str!("../assets/channel-icons/microphone.svg")),
 ("Effects",include_str!("../assets/channel-icons/fx.svg")),
 ("Mallet",include_str!("../assets/channel-icons/mallet.svg")),
 ("Bells",include_str!("../assets/channel-icons/bells.svg")),
 ("Organ",include_str!("../assets/channel-icons/organ.svg")),
 ("Electric Piano",include_str!("../assets/channel-icons/electric-piano.svg")),
];
const _:()=assert!(ART.len()==os_model::channel_icons::COUNT);
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Target { Channel(usize), Mixer(u16) }
/// The undo step of a changed icon.
pub const CHANGE: &str = "Change channel icon";
/// The icon number the project holds, a picture of this list or one read from an FLP.
pub fn get(s:&State,target:Target)->Option<u16> {
 match target {Target::Channel(row)=>s.project.channels.get(row).and_then(|c|c.rack.native_icon),Target::Mixer(n)=>crate::mixer::track(s,n).and_then(|m|m.icon)}
}
fn put(s:&mut State,target:Target,icon:Option<u16>) {
 match target {Target::Channel(row)=>{if let Some(c)=s.project.channels.get_mut(row){c.rack.native_icon=icon;}},Target::Mixer(n)=>{if let Some(m)=crate::mixer::track_mut(s,n){m.icon=icon;}}}
}
/// Takes the instrument picture off, an FLP's own number stays.
pub fn drop_picture(s:&mut State,target:Target) {
 if get(s,target).is_some_and(|id|index(id).is_some()) {put(s,target,None);}
}
fn owner(s:&State,target:Target)->Option<IconOwner> {
 match target {Target::Channel(row)=>s.project.channels.get(row).map(|c|IconOwner::Channel(c.id.0)),Target::Mixer(n)=>Some(IconOwner::Track(n))}
}
/// Shows picture `icon` on `target` in place of the icon it had; `None` takes both off.
pub fn set(s:&mut State,target:Target,icon:Option<u16>) {
 if icon.is_some_and(|id| index(id).is_none()) {return;}
 let track=match target {Target::Channel(row)=>s.project.channels.get(row).map(|c|c.mixer_track),Target::Mixer(n)=>crate::mixer::track(s,n).map(|m|m.index)};
 let Some(track)=track else{return};
 if crate::mixer::locked(s,track) {s.message=Some(crate::mixer::LOCK_MESSAGE.into());return;}
 let region=match target {Target::Channel(row)=>Region::Channel(row),Target::Mixer(n)=>Region::Track(n)};
 crate::control::edit(s,CHANGE,region,|s|{
  if icon.is_some() {put(s,target,icon);}else{drop_picture(s,target);}
  if let Some(owner)=owner(s,target) {playlist::put_icon(s,owner,None);}
 });
}
fn index(id:u16)->Option<usize>{os_model::channel_icons::is_native(id).then(||usize::from(id-FIRST))}
/// What a channel or mixer strip draws before its name.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Shown { Picture(u16), Symbol(Icon) }
pub fn shown(s:&State,target:Target)->Option<Shown> {
 if !crate::workspace_visibility::shown(VISIBILITY){return None;}
 get(s,target).filter(|&id|index(id).is_some()).map(Shown::Picture)
  .or_else(||playlist::icon_of(&s.project,owner(s,target)?).map(Shown::Symbol))
}
/// Change icon... ▸: the instrument pictures, then the other symbols (`playlist::ICONS`).
pub fn menu(s:&State,target:Target)->PItem{
 let key=match target {Target::Channel(row)=>row,Target::Mixer(n)=>playlist::TRACK_ICON_KEY+usize::from(n)};
 let mut symbols=playlist::icon_items(s,key);
 if !crate::workspace_visibility::shown(VISIBILITY){return PItem::sub("Change icon...",symbols);}
 let current=get(s,target).filter(|&id|index(id).is_some());
 let none=symbols.remove(0);
 let bare=current.is_none()&&none.mark==Mark::Check(true);
 let mut items=vec![PItem::new("None",Cmd::InstrumentIcon(target,None)).mark(Mark::Radio(bare))];
 for (i,(label,_))in ART.iter().enumerate(){
  let id=FIRST+i as u16;
  let mut item=PItem::new(*label,Cmd::InstrumentIcon(target,Some(id))).mark(Mark::Radio(current==Some(id)));
  item.instrument_icon=Some(id);items.push(item);
 }
 // A symbol a picture stands for shows only while it is the one chosen.
 symbols.retain(|i|i.mark==Mark::Check(true)||!ART.iter().any(|(label,_)|i.label==*label));
 items.push(PItem::sep());
 items.extend(symbols);
 PItem::sub("Change icon...",items)
}
fn paint(c:&mut Canvas,icon:Shown,r:Rect,ink:Color){
 match icon {Shown::Picture(id)=>draw(c,id,r,ink),Shown::Symbol(i)=>crate::icons::draw(c,i,r,ink)}
}
pub fn draw(c:&mut Canvas,id:u16,r:Rect,ink:Color){
 let Some(i)=index(id)else{return};
 static PATHS:std::sync::OnceLock<Vec<String>>=std::sync::OnceLock::new();
 let paths=PATHS.get_or_init(||ART.iter().map(|(_,svg)|{
  let doc=roxmltree::Document::parse(svg).expect("bundled icon SVG");
  doc.descendants().find(|n|n.has_tag_name("path")).and_then(|n|n.attribute("d")).expect("bundled path").to_owned()
 }).collect());
 c.icon_stroke(&os_ui::tabler::TablerIcon{filled:false,d:paths[i].as_str()},r,ink,1.7);
}
pub fn label(c:&mut Canvas,s:&State,n:u16,r:Rect,ink:Color)->Rect {
 picture_label(c,shown(s,Target::Mixer(n)),r,ink)
}
pub fn picture_label(c:&mut Canvas,icon:Option<Shown>,r:Rect,ink:Color)->Rect {
 let Some(icon)=icon else{return r};
 let size=r.h.min(18.).min(r.w/2.);if size<8.{return r;}
 paint(c,icon,Rect::new(r.x,r.cy()-size/2.,size,size),ink);
 Rect::new(r.x+size+3.,r.y,(r.w-size-3.).max(0.),r.h)
}
pub fn vertical_label(c:&mut Canvas,s:&State,n:u16,r:Rect,ink:Color)->Rect {
 let Some(icon)=shown(s,Target::Mixer(n))else{return r};
 let size=18f32.min((r.w-2.).max(0.)).min((r.h-4.).max(0.));if size<8.{return r;}
 paint(c,icon,Rect::new(r.cx()-size/2.,r.y,size,size),ink);
 Rect::new(r.x,r.y+size+3.,r.w,(r.h-size-3.).max(0.))
}

#[cfg(test)]
mod tests {
 use super::*;
 use crate::{app::{App,Win,Action,Scroll},mixer::{self,MCmd,MHit},history};

 fn app()->App {
  crate::transport::headless();
  let mut a=App::new(None);*a.state.project = crate::app::test_project();a
 }
 fn submenu(items:&[PItem])->Option<&PItem>{
  items.iter().find(|i|i.label=="Change icon...").or_else(||items.iter().find_map(|i|submenu(&i.children)))
 }
 #[test]
 fn channel_and_mixer_icon_menus_apply_clear_undo_and_preserve_project_data(){
  let mut a=app();let before=a.state.project.clone();
  let menu=crate::rack::channel_menu(&a.state,0,20.,20.);
  let pick=submenu(&menu.items).expect("Rack entry point");
  let shared=playlist::ICONS.iter().filter(|(n,_)|ART.iter().any(|(a,_)|a==n)).count();
  assert_eq!(pick.children.len(),1+ART.len()+1+playlist::ICONS.len()-shared,"None, the pictures, a line, the symbols no picture stands for");
  assert_eq!(pick.children[1].instrument_icon,Some(FIRST));
  crate::playlist::run(&mut a,pick.children[1].cmd.clone());
  assert_eq!(get(&a.state,Target::Channel(0)),Some(FIRST));
  // An identical choice is not another history transaction.
  set(&mut a.state,Target::Channel(0),Some(FIRST));
  assert_eq!(history::undo(&mut a.state).as_deref(),Some("Change channel icon"));
  assert_eq!(a.state.project,before);
  assert_eq!(history::undo(&mut a.state),None);
  history::redo(&mut a.state).unwrap();
  let menu=mixer::track_menu(&a.state,1,20.,20.);
  let pick=submenu(&menu.items).expect("Mixer entry point");
  crate::playlist::run(&mut a,pick.children[2].cmd.clone());
  assert_eq!(get(&a.state,Target::Mixer(1)),Some(FIRST+1));
  let mut expected=before.clone();expected.channels[0].rack.native_icon=Some(FIRST);expected.mixer[1].icon=Some(FIRST+1);
  assert_eq!(a.state.project,expected,"icons cannot change notes, routing, state or sound settings");
  set(&mut a.state,Target::Mixer(1),None);
  assert_eq!(get(&a.state,Target::Mixer(1)),None);
  history::undo(&mut a.state).unwrap();assert_eq!(get(&a.state,Target::Mixer(1)),Some(FIRST+1));
  mixer::track_mut(&mut a.state,1).unwrap().edit_locked=true;
  set(&mut a.state,Target::Mixer(1),None);set(&mut a.state,Target::Channel(0),None);
  assert_eq!(get(&a.state,Target::Mixer(1)),Some(FIRST+1));assert_eq!(get(&a.state,Target::Channel(0)),Some(FIRST));
 }
 #[test]
 fn instrument_icons_survive_native_formats_clone_reorder_and_visibility(){
  let mut a=app();set(&mut a.state,Target::Channel(0),Some(FIRST));set(&mut a.state,Target::Mixer(1),Some(FIRST+1));
  // Do not reinterpret a legacy icon number as one of the new instrument pictures.
  mixer::track_mut(&mut a.state,2).unwrap().icon=Some(73);
  let dir=tempfile::tempdir().unwrap();
  for ext in ["lmn","mls","flp"] {
   let path=dir.path().join(format!("icons.{ext}"));a.save_to(path.clone());
   let mut b=App::new(Some(path));
   assert_eq!(get(&b.state,Target::Channel(0)),Some(FIRST),"{ext}");
   assert_eq!(get(&b.state,Target::Mixer(1)),Some(FIRST+1),"{ext}");
   assert_eq!(get(&b.state,Target::Mixer(2)),Some(73),"legacy data {ext}");
   set(&mut b.state,Target::Channel(0),None);
   let p=b.state.path.clone().unwrap();b.save_to(p.clone());assert_eq!(get(&App::new(Some(p)).state,Target::Channel(0)),None);
  }
  crate::rack::clone_rows(&mut a,&[0]);
  let cloned=a.state.selected_channel;assert_eq!(cloned,1);
  assert_eq!(get(&a.state,Target::Channel(cloned)),Some(FIRST));
  a.state.rack.select_only(cloned);a.state.selected_channel=cloned;
  crate::rack::move_selected(&mut a,-1);
  assert_eq!(get(&a.state,Target::Channel(cloned-1)),Some(FIRST));
  let project=a.state.project.clone();crate::workspace_visibility::toggle(VISIBILITY);
  assert!(shown(&a.state,Target::Mixer(1)).is_none());assert_eq!(menu(&a.state,Target::Mixer(1)).children.len(),1+playlist::ICONS.len());assert_eq!(a.state.project,project);
  crate::workspace_visibility::toggle(VISIBILITY);assert_eq!(shown(&a.state,Target::Mixer(1)),Some(Shown::Picture(FIRST+1)));assert_eq!(a.state.project,project);
 }
 /// A channel shows one icon: a picture takes the symbol's place and the other way round, each one undo step.
 #[test]
 fn a_picture_and_a_symbol_take_each_others_place(){
  let mut a=app();{let s=&mut a.state.session;s.control.settle(&mut s.project);}
  let star=playlist::ICONS.iter().position(|(n,_)|*n=="Star").unwrap();
  for (target,key) in [(Target::Channel(0),0),(Target::Mixer(1),playlist::TRACK_ICON_KEY+1)] {
   set(&mut a.state,target,Some(FIRST));
   assert_eq!(shown(&a.state,target),Some(Shown::Picture(FIRST)));
   playlist::run(&mut a,Cmd::SetIcon(key,Some(star)));
   assert_eq!((get(&a.state,target),shown(&a.state,target)),(None,Some(Shown::Symbol(Icon::Star))));
   set(&mut a.state,target,Some(FIRST+1));
   assert_eq!((playlist::window_icon(&a.state.project,key),shown(&a.state,target)),(None,Some(Shown::Picture(FIRST+1))));
   assert_eq!(history::undo(&mut a.state).as_deref(),Some(CHANGE));
   assert_eq!(shown(&a.state,target),Some(Shown::Symbol(Icon::Star)));
   set(&mut a.state,target,None);
   assert_eq!(shown(&a.state,target),None);
  }
 }
 #[test]
 fn instrument_artwork_and_label_geometry_work_at_multiple_scales(){
  let a=app();
  for scale in [1.,1.5,2.] {
   let mut c=Canvas::new((96.*scale)as u32,(96.*scale)as u32,scale).unwrap();
   for i in 0..ART.len() {
    c.clear(Color::rgb(0x202830));let before=c.pixmap.pixels().to_vec();
    draw(&mut c,FIRST+i as u16,Rect::new(12.,12.,32.,32.),Color::rgb(0xe4e9ef));
    assert!(c.pixmap.pixels().iter().zip(before).any(|(x,y)|*x!=y),"{} {scale}",ART[i].0);
   }
   let r=Rect::new(10.,10.,60.,20.);
   let text=picture_label(&mut c,Some(Shown::Picture(FIRST)),r,Color::rgb(0xe4e9ef));
   assert!(text.x>r.x+18. && text.right()<=r.right()+0.01 && text.h==r.h);
   assert_eq!(label(&mut c,&a.state,1,r,Color::rgb(0xe4e9ef)),r);
  }
  if let Some(dir)=std::env::var_os("ML_STUDIO_ICON_GALLERY_DIR") {
   let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
   for (name,bg,ink) in [("dark",0x202830,0xe4e9ef),("light",0xedf0f3,0x22313d)] {
    let mut c=Canvas::new(660,252,1.5).unwrap();c.clear(Color::rgb(bg));
    for (i,(label,_))in ART.iter().enumerate(){
     let x=12.+(i%6)as f32*72.;let y=12.+(i/6)as f32*72.;
     draw(&mut c,FIRST+i as u16,Rect::new(x+15.,y,36.,36.),Color::rgb(ink));
     c.text_center(os_ui::Font::new(10),Rect::new(x,y+40.,66.,18.),Color::rgb(ink),label);
    }
    c.save_presented_png(dir.join(format!("channel-icons-{name}.png"))).unwrap();
   }
  }
 }
 #[test]
 fn mixer_effects_panel_toggle_reclaims_space_and_preserves_channel_controls(){
  let mut c=Canvas::new(1440,900,1.).unwrap();
  for vintage in [false,true] {for layout in [mixer::WIDE,mixer::TRADITIONAL,mixer::TRADITIONAL+9,crate::rack_mixer::VIEW] {
   let mut a=app();a.state.vintage_2005=vintage;
   a.state.z=vec![Win::Mixer];let slot=Win::Mixer.slot().unwrap();
   a.state.wins[slot].maxed=false;a.state.wins[slot].rect=Rect::new(80.,60.,560.,560.);
   mixer::set_regular_layout(&mut a.state,layout);
   if vintage {a.state.mixer.vintage_layout=if layout==mixer::WIDE {mixer::WIDE}else{mixer::TRADITIONAL};}
   crate::prefs::set_text("mixer_effects_panel_shown","true");
   a.paint(&mut c,None);
   let shown=a.bar(Scroll::MixerX).expect("narrow Mixer scroll area").view;
   assert!(a.hits.iter().any(|h|matches!(h.action,Action::Mix(MHit::SlotScroll))),"visible {vintage} {layout}");
   let project=a.state.project.clone();
   mixer::run(&mut a,MCmd::EffectsPanel);a.paint(&mut c,None);
   assert!(!mixer::effects_panel_shown());
   let hidden=a.bar(Scroll::MixerX).expect("expanded Mixer scroll area").view;
   assert!((hidden-shown-221.).abs()<1.1,"{vintage} {layout}: {shown} -> {hidden}");
   assert!(!a.hits.iter().any(|h|matches!(h.action,Action::Mix(MHit::SlotScroll))),"hidden {vintage} {layout}");
   assert!(a.hits.iter().any(|h|matches!(h.action,Action::Fader(0))));
   assert_eq!(a.state.project,project);
   let next=App::new(None);assert!(!mixer::effects_panel_shown());drop(next);
   mixer::run(&mut a,MCmd::EffectsPanel);a.paint(&mut c,None);
   assert!((a.bar(Scroll::MixerX).unwrap().view-shown).abs()<1.1);assert_eq!(a.state.project,project);
  }}
 }
 #[test]
 fn effects_panel_menu_visibility_keeps_saved_state_and_existing_layout_options(){
  fn has(items:&[PItem],label:&str)->bool {items.iter().any(|i|i.label==label||has(&i.children,label))}
  let mut a=app();
  crate::prefs::set_text("mixer_effects_panel_shown","false");
  let menu=mixer::options_menu(&a.state,20.,20.);
  assert!(has(&menu.items,"Show effects panel"));
  assert!(has(&menu.items,"Inspector on left"));
  crate::workspace_visibility::toggle(mixer::EFFECTS_PANEL_VISIBILITY);
  let menu=mixer::options_menu(&a.state,20.,20.);
  assert!(!has(&menu.items,"Show effects panel"));assert!(!mixer::effects_panel_shown());
  let before=a.state.project.clone();
  crate::workspace_visibility::toggle(mixer::EFFECTS_PANEL_VISIBILITY);
  mixer::run(&mut a,MCmd::EffectsPanel);
  assert!(mixer::effects_panel_shown());assert_eq!(a.state.project,before);
  for label in ["Alt 1", "Alt 2"] { assert!(mixer::TRADITIONAL_LAYOUTS.iter().any(|&(_, name)| name == label)); }
 }
 #[test]
 fn hiding_effects_panel_preserves_the_separate_selected_channel_inspector(){
  let mut a=app();a.state.z=vec![Win::Mixer];
  // This fixture tests panel geometry, not an intentionally overhanging window
  // clipped behind the docked Browser by Ui::clip_window_controls.
  a.state.show_browser=false;
  let slot=Win::Mixer.slot().unwrap();a.state.wins[slot].maxed=false;a.state.wins[slot].rect=Rect::new(40.,40.,820.,650.);
  mixer::set_regular_layout(&mut a.state,mixer::TRADITIONAL);
  crate::settings_file::set_flag(mixer::CONSOLE_INSPECTOR,true);
  let mut c=Canvas::new(1280,800,1.).unwrap();
  for shown in [true,false,true] {
   crate::prefs::set_text("mixer_effects_panel_shown",if shown{"true"}else{"false"});
   a.paint(&mut c,None);
   let inspector=a.hits.iter().find(|h|h.hint=="Selected channel inspector").expect("separate channel controls remain available");
   assert!((inspector.rect.w-108.).abs()<0.1,"shown={shown}: {:?}",inspector.rect);
   assert_eq!(a.hits.iter().any(|h|matches!(h.action,Action::Mix(MHit::SlotScroll))),shown);
  }
 }
}
