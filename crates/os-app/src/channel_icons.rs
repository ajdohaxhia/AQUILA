// SPDX-License-Identifier: GPL-3.0-or-later
//! Instrument pictures shared by Channel Rack and Mixer. Selection is project data; visibility is profile data.
use crate::{app::State, playlist::{Cmd, Mark, PItem}};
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
pub fn get(s:&State,target:Target)->Option<u16> {
 match target {Target::Channel(row)=>s.project.channels.get(row).and_then(|c|c.rack.icon),Target::Mixer(n)=>crate::mixer::track(s,n).and_then(|m|m.icon)}
}
pub fn put(s:&mut State,target:Target,icon:Option<u16>) {
 match target {Target::Channel(row)=>{if let Some(c)=s.project.channels.get_mut(row){c.rack.icon=icon;}},Target::Mixer(n)=>{if let Some(m)=crate::mixer::track_mut(s,n){m.icon=icon;}}}
}
pub fn set(s:&mut State,target:Target,icon:Option<u16>) {
 if icon.is_some_and(|id| index(id).is_none()) {return;}
 let track=match target {Target::Channel(row)=>s.project.channels.get(row).map(|c|c.mixer_track),Target::Mixer(n)=>crate::mixer::track(s,n).map(|m|m.index)};
 let Some(track)=track else{return};
 if crate::mixer::locked(s,track) {s.message=Some(crate::mixer::LOCK_MESSAGE.into());return;}
 let old=get(s,target);if old==icon{return;}
 crate::history::record(s,"Change channel icon",crate::history::Snap::InstrumentIcon(target,old));
 put(s,target,icon);
}
fn index(id:u16)->Option<usize>{os_model::channel_icons::is_native(id).then(||usize::from(id-FIRST))}
pub fn shown(id:Option<u16>)->Option<u16>{id.filter(|&id|index(id).is_some()&&crate::workspace_visibility::shown(VISIBILITY))}
pub fn menu(s:&State,target:Target)->Option<PItem>{
 if !crate::workspace_visibility::shown(VISIBILITY){return None;}
 let current=get(s,target);
 let mut items=vec![PItem::new("None",Cmd::InstrumentIcon(target,None)).mark(Mark::Radio(current.is_none()))];
 for (i,(label,_))in ART.iter().enumerate(){
  let id=FIRST+i as u16;
  let mut item=PItem::new(*label,Cmd::InstrumentIcon(target,Some(id))).mark(Mark::Radio(current==Some(id)));
  item.instrument_icon=Some(id);items.push(item);
 }
 Some(PItem::sub("Change icon",items))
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
 picture_label(c,crate::mixer::track(s,n).and_then(|m|m.icon),r,ink)
}
pub fn picture_label(c:&mut Canvas,icon:Option<u16>,r:Rect,ink:Color)->Rect {
 let Some(id)=shown(icon)else{return r};
 let size=r.h.min(18.).min(r.w/2.);if size<8.{return r;}
 draw(c,id,Rect::new(r.x,r.cy()-size/2.,size,size),ink);
 Rect::new(r.x+size+3.,r.y,(r.w-size-3.).max(0.),r.h)
}
pub fn vertical_label(c:&mut Canvas,s:&State,n:u16,r:Rect,ink:Color)->Rect {
 let Some(id)=shown(crate::mixer::track(s,n).and_then(|m|m.icon))else{return r};
 let size=18f32.min((r.w-2.).max(0.)).min((r.h-4.).max(0.));if size<8.{return r;}
 draw(c,id,Rect::new(r.cx()-size/2.,r.y,size,size),ink);
 Rect::new(r.x,r.y+size+3.,r.w,(r.h-size-3.).max(0.))
}

#[cfg(test)]
mod tests {
 use super::*;
 use crate::{app::{App,Win,Action,Scroll},mixer::{self,MCmd,MHit},history};

 fn app()->App {
  crate::transport::headless();
  let mut a=App::new(None);a.state.project=crate::app::test_project();a
 }
 fn submenu(items:&[PItem])->Option<&PItem>{
  items.iter().find(|i|i.label=="Change icon").or_else(||items.iter().find_map(|i|submenu(&i.children)))
 }
 #[test]
 fn channel_and_mixer_icon_menus_apply_clear_undo_and_preserve_project_data(){
  let mut a=app();let before=a.state.project.clone();
  let menu=crate::rack::channel_menu(&a.state,0,20.,20.);
  let pick=submenu(&menu.items).expect("Rack entry point");
  assert_eq!(pick.children.len(),ART.len()+1);
  assert_eq!(pick.children[1].instrument_icon,Some(FIRST));
  crate::playlist::run(&mut a,pick.children[1].cmd.clone());
  assert_eq!(get(&a.state,Target::Channel(0)),Some(FIRST));
  // An identical choice is not another history transaction.
  set(&mut a.state,Target::Channel(0),Some(FIRST));
  assert_eq!(history::undo(&mut a.state),Some("Change channel icon"));
  assert_eq!(a.state.project,before);
  assert_eq!(history::undo(&mut a.state),None);
  history::redo(&mut a.state).unwrap();
  let menu=mixer::track_menu(&a.state,1,20.,20.);
  let pick=submenu(&menu.items).expect("Mixer entry point");
  crate::playlist::run(&mut a,pick.children[2].cmd.clone());
  assert_eq!(get(&a.state,Target::Mixer(1)),Some(FIRST+1));
  let mut expected=before.clone();expected.channels[0].rack.icon=Some(FIRST);expected.mixer[1].icon=Some(FIRST+1);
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
  assert!(shown(Some(FIRST)).is_none());assert!(menu(&a.state,Target::Mixer(1)).is_none());assert_eq!(a.state.project,project);
  crate::workspace_visibility::toggle(VISIBILITY);assert_eq!(shown(Some(FIRST)),Some(FIRST));assert_eq!(a.state.project,project);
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
   let text=picture_label(&mut c,Some(FIRST),r,Color::rgb(0xe4e9ef));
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
