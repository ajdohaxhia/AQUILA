// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Cached real editor previews; never open a hosted plugin to paint the picker.
use std::{collections::HashMap,sync::{Arc,OnceLock},path::{Path,PathBuf},io::Read};
use crate::{app::{App,Ui},plugin_db::Entry};
use os_ui::{Canvas,Rect};
pub type Image=(usize,usize,Vec<u32>);
pub type Images=HashMap<String,Arc<Image>>;
fn key(name:&str)->String{crate::plugin_menu::normalized(name)}
fn native()->&'static Images{
    static DATA:OnceLock<Images>=OnceLock::new();
    DATA.get_or_init(||[
        (crate::master_assistant::NAME,include_bytes!("../assets/plugin-picker/master-assistant.png") as &[u8]),
        (ml_plasma::NAME,include_bytes!("../assets/plugin-picker/ml-plasma.png") as &[u8]),
        ("ML Wave",include_bytes!("../assets/plugin-picker/lemon-wave.png") as &[u8]),
        (crate::ml_patch::core::NAME, include_bytes!("../assets/plugin-picker/ml-patch.png") as &[u8]),
        ("ML Chop", include_bytes!("../assets/plugin-picker/chop.png") as &[u8]),
        ("ML Sampler", include_bytes!("../assets/plugin-picker/sampler.png") as &[u8]),
        ("ML Trio", include_bytes!("../assets/plugin-picker/trio.png") as &[u8]),
        ("ML Citrus", include_bytes!("../assets/plugin-picker/citrus_default.png") as &[u8]),
        ("ML EQ", include_bytes!("../assets/plugin-picker/eq.png") as &[u8]),
        ("ML Limiter", include_bytes!("../assets/plugin-picker/limiter_0.png") as &[u8]),
        ("ML Reverb", include_bytes!("../assets/plugin-picker/reverb_default.png") as &[u8]),
        ("ML Delay", include_bytes!("../assets/plugin-picker/delay_default.png") as &[u8]),
        ("ML Balance", include_bytes!("../assets/plugin-picker/balance_default.png") as &[u8]),
        ("ML Chorus", include_bytes!("../assets/plugin-picker/chorus_default.png") as &[u8]),
        ("ML Fast Distortion", include_bytes!("../assets/plugin-picker/fast_distortion_default.png") as &[u8]),
        ("ML Soft Clipper", include_bytes!("../assets/plugin-picker/soft_clipper_default.png") as &[u8]),
        ("ML Stereo Enhancer", include_bytes!("../assets/plugin-picker/stereo_enhancer_default.png") as &[u8]),
        ("ML Stereo Shaper", include_bytes!("../assets/plugin-picker/stereo_shaper_default.png") as &[u8]),
        ("ML Transient Processor", include_bytes!("../assets/plugin-picker/transient_processor_default.png") as &[u8]),
        ("ML Press", include_bytes!("../assets/plugin-picker/press_default.png") as &[u8]),
        ("ML Filter", include_bytes!("../assets/plugin-picker/pulp_default.png") as &[u8]),
        ("ML Tesla", include_bytes!("../assets/plugin-picker/tesla_empty.png") as &[u8]),
        ("ML Pedals", include_bytes!("../assets/plugin-picker/pedals.png") as &[u8]),
        ("ML Denoise", include_bytes!("../assets/plugin-picker/denoise.png") as &[u8]),
        ("ML Gate", include_bytes!("../assets/plugin-picker/gate.png") as &[u8]),
        ("ML Bus Comp", include_bytes!("../assets/plugin-picker/bus_comp.png") as &[u8]),
        ("ML Saturator", include_bytes!("../assets/plugin-picker/saturator.png") as &[u8]),
        ("ML Low End", include_bytes!("../assets/plugin-picker/low_end.png") as &[u8]),
        ("ML Width", include_bytes!("../assets/plugin-picker/width.png") as &[u8]),
        ("ML Rotor", include_bytes!("../assets/plugin-picker/rotor.png") as &[u8]),
        ("ML Vocal Rider", include_bytes!("../assets/plugin-picker/vocal_rider.png") as &[u8]),
        ("ML Air", include_bytes!("../assets/plugin-picker/air.png") as &[u8]),
        ("ML Breath", include_bytes!("../assets/plugin-picker/breath.png") as &[u8]),
        ("ML Doubler", include_bytes!("../assets/plugin-picker/doubler.png") as &[u8]),
        ("AQ Tremolo", include_bytes!("../assets/plugin-picker/aq-tremolo.png") as &[u8]),
        ("ML Analog", include_bytes!("../assets/plugin-picker/analog.png") as &[u8]),
        ("ML Keys", include_bytes!("../assets/plugin-picker/keys.png") as &[u8]),
        ("ML Organ", include_bytes!("../assets/plugin-picker/organ.png") as &[u8]),
        ("ML Pluck", include_bytes!("../assets/plugin-picker/pluck.png") as &[u8]),
        ("ML Mallet", include_bytes!("../assets/plugin-picker/mallet.png") as &[u8]),
        ("ML Drum Synth", include_bytes!("../assets/plugin-picker/drum_synth.png") as &[u8]),
        ("AQ Grand Piano", include_bytes!("../assets/plugin-picker/aq-grand-piano.png") as &[u8]),
        ("AQ Studio Drums", include_bytes!("../assets/plugin-picker/aq-studio-drums.png") as &[u8]),
        ("AQ Electric Bass", include_bytes!("../assets/plugin-picker/aq-electric-bass.png") as &[u8]),
        ("AQ Strings", include_bytes!("../assets/plugin-picker/aq-strings.png") as &[u8]),
        ("AQ Workstation", include_bytes!("../assets/plugin-picker/aq-workstation.png") as &[u8]),
        ("AQ Mello", include_bytes!("../assets/plugin-picker/aq-mello.png") as &[u8]),
        ("AQ Wavetable", include_bytes!("../assets/plugin-picker/aq-wavetable.png") as &[u8]),
        ("AQ Poly Analog", include_bytes!("../assets/plugin-picker/aq-poly-analog.png") as &[u8]),
        ("AQ Club Synth", include_bytes!("../assets/plugin-picker/aq-club-synth.png") as &[u8]),
        ("AQ Sub Bass", include_bytes!("../assets/plugin-picker/aq-sub-bass.png") as &[u8]),
        ("AQ Lo-Fi Keys", include_bytes!("../assets/plugin-picker/aq-lo-fi-keys.png") as &[u8]),
        ("AQ Chord Synth", include_bytes!("../assets/plugin-picker/aq-chord-synth.png") as &[u8]),
        ("AQ HalfTime", include_bytes!("../assets/plugin-picker/aq-halftime.png") as &[u8]),
        ("AQ Beat Shaper", include_bytes!("../assets/plugin-picker/aq-beat-shaper.png") as &[u8]),
        ("AQ Dynamic EQ", include_bytes!("../assets/plugin-picker/aq-dynamic-eq.png") as &[u8]),
        ("AQ Maximizer", include_bytes!("../assets/plugin-picker/aq-maximizer.png") as &[u8]),
        ("AQ Multiband Comp", include_bytes!("../assets/plugin-picker/aq-multiband-comp.png") as &[u8]),
        ("AQ Analog Drive", include_bytes!("../assets/plugin-picker/aq-analog-drive.png") as &[u8]),
        ("AQ Multi Echo", include_bytes!("../assets/plugin-picker/aq-multi-echo.png") as &[u8]),
        ("AQ Lo-Fi Box", include_bytes!("../assets/plugin-picker/aq-lo-fi-box.png") as &[u8]),
        ("AQ Resonator", include_bytes!("../assets/plugin-picker/aq-resonator.png") as &[u8]),
        ("AQ Resonance", include_bytes!("../assets/plugin-picker/aq-resonance.png") as &[u8]),
        ("AQ Upright", include_bytes!("../assets/plugin-picker/aq-upright.png") as &[u8]),
        ("AQ Electric Piano", include_bytes!("../assets/plugin-picker/aq-electric-piano.png") as &[u8]),
        ("AQ Toy Keys", include_bytes!("../assets/plugin-picker/aq-toy-keys.png") as &[u8]),
        ("AQ Acoustic Bass", include_bytes!("../assets/plugin-picker/aq-acoustic-bass.png") as &[u8]),
        ("AQ Acoustic Guitar", include_bytes!("../assets/plugin-picker/aq-acoustic-guitar.png") as &[u8]),
        ("AQ Electric Guitar", include_bytes!("../assets/plugin-picker/aq-electric-guitar.png") as &[u8]),
        ("AQ Tilt EQ", include_bytes!("../assets/plugin-picker/aq-tilt-eq.png") as &[u8]),
        ("AQ Tube Program EQ", include_bytes!("../assets/plugin-picker/aq-tube-program-eq.png") as &[u8]),
        ("AQ Console EQ", include_bytes!("../assets/plugin-picker/aq-console-eq.png") as &[u8]),
        ("AQ Graphic 31", include_bytes!("../assets/plugin-picker/aq-graphic-31.png") as &[u8]),
        ("AQ Tube Comp", include_bytes!("../assets/plugin-picker/aq-tube-comp.png") as &[u8]),
        ("AQ Diode Comp", include_bytes!("../assets/plugin-picker/aq-diode-comp.png") as &[u8]),
        ("AQ Expander", include_bytes!("../assets/plugin-picker/aq-expander.png") as &[u8]),
        ("AQ Glue VCA", include_bytes!("../assets/plugin-picker/aq-glue-vca.png") as &[u8]),
        ("AQ Clip Pro", include_bytes!("../assets/plugin-picker/aq-clip-pro.png") as &[u8]),
        ("AQ Preamp", include_bytes!("../assets/plugin-picker/aq-preamp.png") as &[u8]),
        ("AQ Tube Warmth", include_bytes!("../assets/plugin-picker/aq-tube-warmth.png") as &[u8]),
        ("AQ Bitcrush Pro", include_bytes!("../assets/plugin-picker/aq-bitcrush-pro.png") as &[u8]),
        ("AQ Plate", include_bytes!("../assets/plugin-picker/aq-plate.png") as &[u8]),
        ("AQ Room Verb", include_bytes!("../assets/plugin-picker/aq-room-verb.png") as &[u8]),
        ("AQ Auto Pan", include_bytes!("../assets/plugin-picker/aq-auto-pan.png") as &[u8]),
        ("AQ Vibrato", include_bytes!("../assets/plugin-picker/aq-vibrato.png") as &[u8]),
        ("AQ Better 1 or 2", include_bytes!("../assets/plugin-picker/aq-better.png") as &[u8]),
        ("AQ Linear EQ", include_bytes!("../assets/plugin-picker/aq-linear-eq.png") as &[u8]),
        ("AQ Formant Filter", include_bytes!("../assets/plugin-picker/aq-formant-filter.png") as &[u8]),
        ("AQ Envelope Shaper", include_bytes!("../assets/plugin-picker/aq-envelope-shaper.png") as &[u8]),
        ("AQ Loudness Rider", include_bytes!("../assets/plugin-picker/aq-loudness-rider.png") as &[u8]),
        ("AQ Multiband Sat", include_bytes!("../assets/plugin-picker/aq-multiband-sat.png") as &[u8]),
        ("AQ Console Bus", include_bytes!("../assets/plugin-picker/aq-console-bus.png") as &[u8]),
        ("AQ Reel Tape", include_bytes!("../assets/plugin-picker/aq-reel-tape.png") as &[u8]),
        ("AQ Cassette", include_bytes!("../assets/plugin-picker/aq-cassette.png") as &[u8]),
        ("AQ Vinyl", include_bytes!("../assets/plugin-picker/aq-vinyl.png") as &[u8]),
        ("AQ Cabinet", include_bytes!("../assets/plugin-picker/aq-cabinet.png") as &[u8]),
        ("AQ Sub Harm", include_bytes!("../assets/plugin-picker/aq-sub-harm.png") as &[u8]),
        ("AQ Vintage Verb", include_bytes!("../assets/plugin-picker/aq-vintage-verb.png") as &[u8]),
        ("AQ Massive Space", include_bytes!("../assets/plugin-picker/aq-massive-space.png") as &[u8]),
        ("AQ Shimmer", include_bytes!("../assets/plugin-picker/aq-shimmer.png") as &[u8]),
        ("AQ Spring", include_bytes!("../assets/plugin-picker/aq-spring.png") as &[u8]),
        ("AQ Reverse Reverb", include_bytes!("../assets/plugin-picker/aq-reverse-reverb.png") as &[u8]),
        ("AQ Crystal Echo", include_bytes!("../assets/plugin-picker/aq-crystal-echo.png") as &[u8]),
        ("AQ Grain Delay", include_bytes!("../assets/plugin-picker/aq-grain-delay.png") as &[u8]),
        ("AQ Tape Echo", include_bytes!("../assets/plugin-picker/aq-tape-echo.png") as &[u8]),
        ("AQ BBD Delay", include_bytes!("../assets/plugin-picker/aq-bbd-delay.png") as &[u8]),
        ("AQ Formant Shifter", include_bytes!("../assets/plugin-picker/aq-formant-shifter.png") as &[u8]),
        ("AQ Micro Width", include_bytes!("../assets/plugin-picker/aq-micro-width.png") as &[u8]),
        ("AQ Sweep Filter", include_bytes!("../assets/plugin-picker/aq-sweep-filter.png") as &[u8]),
        ("AQ Ring Mod", include_bytes!("../assets/plugin-picker/aq-ring-mod.png") as &[u8]),
        ("AQ Harmonizer", include_bytes!("../assets/plugin-picker/aq-harmonizer.png") as &[u8]),
        ("AQ Stutter", include_bytes!("../assets/plugin-picker/aq-stutter.png") as &[u8]),
        ("AQ Filter Bank", include_bytes!("../assets/plugin-picker/aq-filter-bank.png") as &[u8]),
        ("AQ MidSide", include_bytes!("../assets/plugin-picker/aq-midside.png") as &[u8]),
        ("AQ Phase Align", include_bytes!("../assets/plugin-picker/aq-phase-align.png") as &[u8]),
        ("AQ Sidechain Duck", include_bytes!("../assets/plugin-picker/aq-sidechain-duck.png") as &[u8]),
        ("AQ Loudness Meter", include_bytes!("../assets/plugin-picker/aq-loudness-meter.png") as &[u8]),
        ("AQ Spectrum Lab", include_bytes!("../assets/plugin-picker/aq-spectrum-lab.png") as &[u8]),
        ("AQ Orchestral Perc", include_bytes!("../assets/plugin-picker/aq-orchestral-perc.png") as &[u8]),
        ("AQ Percussion", include_bytes!("../assets/plugin-picker/aq-percussion.png") as &[u8]),
        ("AQ Brass", include_bytes!("../assets/plugin-picker/aq-brass.png") as &[u8]),
        ("AQ Reed", include_bytes!("../assets/plugin-picker/aq-reed.png") as &[u8]),
        ("AQ World Winds", include_bytes!("../assets/plugin-picker/aq-world-winds.png") as &[u8]),
        ("AQ World Plucks", include_bytes!("../assets/plugin-picker/aq-world-plucks.png") as &[u8]),
        ("AQ Choir", include_bytes!("../assets/plugin-picker/aq-choir.png") as &[u8]),
        ("AQ Bowed", include_bytes!("../assets/plugin-picker/aq-bowed.png") as &[u8]),
        ("AQ Modular", include_bytes!("../assets/plugin-picker/aq-modular.png") as &[u8]),
        ("AQ Supersaw", include_bytes!("../assets/plugin-picker/aq-supersaw.png") as &[u8]),
        ("AQ Atmos", include_bytes!("../assets/plugin-picker/aq-atmos.png") as &[u8]),
        ("AQ Pad Machine", include_bytes!("../assets/plugin-picker/aq-pad-machine.png") as &[u8]),
        ("AQ FM Lab", include_bytes!("../assets/plugin-picker/aq-fm-lab.png") as &[u8]),
        ("AQ Granular", include_bytes!("../assets/plugin-picker/aq-granular.png") as &[u8]),
        ("AQ Additive", include_bytes!("../assets/plugin-picker/aq-additive.png") as &[u8]),
        ("AQ Acid Bass", include_bytes!("../assets/plugin-picker/aq-acid-bass.png") as &[u8]),
    ].into_iter().filter_map(|(name,bytes)|Canvas::decode_png(bytes).map(|p|(key(name),Arc::new(p)))).collect())
}
pub(crate) fn stock(name: &str) -> Option<&'static Image> {
    native().get(&key(name)).map(Arc::as_ref)
}
pub(crate) fn custom_path(uid:&str)->Option<PathBuf>{
    use sha2::{Sha256,Digest};
    os_paths::user_file("Plugin pictures").map(|p|p.join(format!("{:x}.png",Sha256::digest(uid.as_bytes()))))
}
pub(crate) fn read(path:&Path)->Option<Image>{
    let mut bytes=Vec::new();std::fs::File::open(path).ok()?.take(8*1024*1024+1).read_to_end(&mut bytes).ok()?;
    if bytes.len()>8*1024*1024{return None;}
    crate::wallpaper::decode(&bytes)
}
pub fn load(entries:impl Iterator<Item=Entry>)->Images{
    entries.filter_map(|e|{
        let custom=custom_picture(&e.uid);
        let picture=custom.or_else(||native().get(&key(&e.name)).cloned()).or_else(||crate::plugin_downloads::picker_picture(&e.name));
        picture.map(|p|(e.uid,p))
    }).collect()
}
pub fn draw(ui:&mut Ui,r:Rect,p:&Image){
    let ratio=(r.w/p.0 as f32).min(r.h/p.1 as f32);
    let (w,h)=(p.0 as f32*ratio,p.1 as f32*ratio);
    ui.c.image(Rect::new(r.cx()-w/2.,r.cy()-h/2.,w,h),p.0,p.1,&p.2);
}
pub fn choose(app:&mut App,uid:String){
    crate::plugin_picker::close(app);
    let dialog=crate::filedlg::FileDlg::new(crate::filedlg::Mode::Open,"Choose plugin picture","plugin-picture",crate::dialog::Then::PluginPicture(uid)).filter("Picture",&["png","jpg","jpeg"]);
    app.file_dialog(dialog);
}
pub fn chosen(app:&mut App,uid:String,path:Option<PathBuf>){
    if let Some(path)=path{
        let result=custom_path(&uid).ok_or_else(||"Cannot find profile folder".to_string()).and_then(|dest|save_picture(&path,&dest));
        if let Err(e)=result{app.state.message=Some(e);}
    }
    let target=app.state.plugin_picker.target;crate::plugin_picker::open(app,target);
}

// Serialize the final rename across Development and Stock when they share a picture folder.
// A manual choice takes precedence even if an automatic capture was already running.
pub(crate) fn publish_picture(temp: tempfile::TempPath, dest: &Path, replace_existing: bool) -> Result<(), String> {
    let folder = dest.parent().ok_or("Cannot find picture folder")?;
    let lock = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .open(folder.join(".picture-write.lock")).map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    if !replace_existing && read(dest).is_some() { return Ok(()); }
    temp.persist(dest).map_err(|e| format!("Cannot save plug-in picture: {}", e.error))
}

pub(crate) fn save_picture(path:&Path,dest:&Path)->Result<(),String>{
            let (w,h,p)=read(&path).ok_or("Choose a PNG or JPEG picture smaller than 8 MB")?;
            let ratio=(480./w as f32).min(300./h as f32).min(1.);
            let (w2,h2)=((w as f32*ratio).round().max(1.) as u32,(h as f32*ratio).round().max(1.) as u32);
            let mut c=Canvas::new(w2,h2,1.)?;
            c.begin_frame(None);c.image(Rect::new(0.,0.,w2 as f32,h2 as f32),w,h,&p);
            std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e|e.to_string())?;
            let pending=tempfile::NamedTempFile::new_in(dest.parent().unwrap()).map_err(|e|e.to_string())?.into_temp_path();
            c.pixmap.save_png(&*pending).map_err(|e|e.to_string())?;
            publish_picture(pending, dest, true)

}

#[cfg(test)]mod tests{
 use super::*;
 #[test]
 fn publishing_generated_artwork_repairs_corrupt_files_and_keeps_manual_choices() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("picture.png");
    let source = include_bytes!("../assets/plugin-picker/sampler.png");
    let custom = include_bytes!("../assets/plugin-picker/chop.png");
    let generate = || {
        let temp = tempfile::NamedTempFile::new_in(dir.path()).unwrap().into_temp_path();
        std::fs::write(&temp, source).unwrap();
        publish_picture(temp, &dest, false).unwrap();
    };
    std::fs::write(&dest, b"incomplete png").unwrap();
    generate();
    assert_eq!(std::fs::read(&dest).unwrap(), source);
    std::fs::write(&dest, custom).unwrap();
    generate();
    assert_eq!(std::fs::read(&dest).unwrap(), custom);
 }
 #[test]fn plugin_picture_is_bounded_persistent_and_replaceable(){
  let dir=tempfile::tempdir().unwrap();let root=dir.path();
  let source=root.join("source.png");std::fs::write(&source,include_bytes!("../assets/plugin-picker/citrus_default.png")).unwrap();
  let dest=root.join("saved.png");save_picture(&source,&dest).unwrap();let picture=read(&dest).unwrap();assert!(picture.0<=480&&picture.1<=300);
  let first=std::fs::read(&dest).unwrap();std::fs::write(&source,b"not a picture").unwrap();assert!(save_picture(&source,&dest).is_err());assert_eq!(first,std::fs::read(&dest).unwrap());
  std::fs::write(&source,include_bytes!("../assets/plugin-picker/balance_default.png")).unwrap();save_picture(&source,&dest).unwrap();assert_ne!(first,std::fs::read(&dest).unwrap());
  assert_ne!(custom_path("vst3:a"),custom_path("vst3:b"));
 }
}

pub(crate) fn custom_picture(uid: &str) -> Option<Arc<Image>> {
    #[cfg(test)]
    if std::env::var_os("ML_PREVIEW_TEST_APP").is_none() { return None; }
    custom_path(uid).and_then(|p| read(&p)).map(Arc::new)
}
pub(crate) fn has_picture(e:&Entry)->bool{custom_picture(&e.uid).is_some() || native().contains_key(&key(&e.name)) || crate::plugin_downloads::picker_picture(&e.name).is_some()}
