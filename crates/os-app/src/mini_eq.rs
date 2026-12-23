// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The mixer's compact view of its dedicated Lemon Parametric EQ instance.
use crate::app::{Action, App, Live, State, Ui};
use crate::mixer::{self, MHit};
use crate::plugins::{fx_key, EQ_FILE_NAME, LEMON_EQ};
use lemon_parametric_eq_2::{analyzer::{Analyzer, Look}, params};
use os_engine::effects::eq::{self, Settings};
use os_ui::{Color, Font, Rect};

pub const SLOT: u8 = 10;
pub const BYPASS_VISIBILITY: &str = "visible_mixer-eq-bypass";
pub(crate) const N: usize = 4096;
const COLORS: [u32;7] = [0xee7771,0xeaa65b,0xd9cb66,0x88c783,0x69bac9,0x8f9ede,0xc893d0];

pub struct Scope {
    pub track: u32,
    pub rate: u32,
    samples: [f32;N],
    pos: usize,
    at: Option<std::time::Instant>,
}
impl Default for Scope {
    fn default()->Self {Self{track:u32::MAX,rate:48000,samples:[0.;N],pos:0,at:None}}
}
impl Scope {
    pub fn push(&mut self,track:u32,rate:u32,stereo:&[f32]) {
        if self.track!=track || self.rate!=rate {self.samples.fill(0.);self.pos=0;}
        self.track=track;self.rate=rate;self.at=Some(std::time::Instant::now());
        for frame in stereo.chunks_exact(2) {
            self.samples[self.pos]=(frame[0]+frame[1])*0.5;
            self.pos=(self.pos+1)%N;
        }
    }
    pub fn copy_latest(&self, out: &mut [f32; N]) {
        if self.at.is_none_or(|at| at.elapsed().as_millis() > 200) {
            out.fill(0.);
            return;
        }
        let (first, last) = out.split_at_mut(N - self.pos);
        first.copy_from_slice(&self.samples[self.pos..]);
        last.copy_from_slice(&self.samples[..self.pos]);
    }
}
#[derive(Default)]
pub struct View {
    pub analyzer: Analyzer,
    updated: Option<std::time::Instant>,
    pub track: Option<u16>,
    pub rate: u32,
}
pub fn settings(s:&State,t:u16)->Settings {
    let state=mixer::track(s,t).and_then(|m|m.slots[SLOT as usize].as_ref());
    match state {Some(p)=>params::settings_at(&p.state,1),None=>params::settings_at(&params::default_state(),1)}
}
/// Instantiate lazily, in the reserved EQ position, preserving all ten user slots.
pub fn ensure(app:&mut App,t:u16)->Option<u8> {
    if mixer::locked(&app.state, t) { app.state.message = Some(mixer::LOCK_MESSAGE.into()); return None; }
    let key=fx_key(t,SLOT);
    if app.plugins.hosted.contains_key(&key) {return Some(SLOT);}
    let index=app.plugins.effect_index(LEMON_EQ)?;
    let state=mixer::track(&app.state,t)?.slots[SLOT as usize].as_ref().map(|p|p.state.clone()).unwrap_or_else(params::default_state);
    if let Err(e)=app.plugins.create_effect(t,SLOT,index,Some(&params::plugin_state_from_fl(&state))) {
        app.state.message=Some(format!("EQ: {e}"));return None;
    }
    mixer::track_mut(&mut app.state,t)?.slots[SLOT as usize]=Some(os_model::SlotPlugin { id: os_model::Id::NONE, midi: Default::default(),name:EQ_FILE_NAME.into(),state});
    app.state.session.plugins.added(&app.state.session.settings, key);
    app.transport.set_effects(app.plugins.effects());
    app.state.piano.dirty=true;
    app.params_tick();
    Some(SLOT)
}
pub fn open(app:&mut App) {
    let t=app.state.selected_mixer;
    if let Some(k)=ensure(app,t) {app.open_fx(t,k);}
}
pub fn snapshot(app:&mut App,t:u16) {
    let key=fx_key(t,SLOT);
    let snaps=(0..21).filter_map(|i|app.state.params.lists.get(&key).and_then(|l|l.params.get(i)).and_then(|p|app.plugins.param_value(key,p.id)).map(|v|crate::history::Snap::Param(key,i,v))).collect();
    crate::history::record(&mut app.state,"Mixer parametric EQ",crate::history::Snap::Several(snaps));
}
pub fn drag(app:&mut App,t:u16,band:u8,g:Rect,(x,y):(f32,f32)) {
    if band>=7 {return;}
    if ensure(app,t).is_none(){return;}
    let key=fx_key(t,SLOT);
    let hz=mixer::eq_graph_pos(g,x) as f64;
    let db=mixer::eq_graph_db(g,y) as f64;
    app.plugins.set_param_named(key,&format!("Band {} freq",band+1),hz);
    // The mini graph shows ±18 dB; the hosted EQ's normalized parameter spans its full gain range.
    let level = (db + eq::MAX_DB) / (2.0 * eq::MAX_DB);
    app.plugins.set_param_named(key, &format!("Band {} level", band + 1), level);
    // Flush queued CLAP edits on the UI thread even when transport is stopped.
    if let Some(h)=app.plugins.hosted.get(&key) {if let Ok(mut p)=h.plugin.lock() {p.idle();}}
    app.plugins.mark_edited(key);
    sync(app,t);
}
/// Same Alt-click reset as the full editor: preserve the band's type and order.
pub fn reset_band(app:&mut App,t:u16,band:u8) {
    if mixer::locked(&app.state, t) { return; }
    let b=settings(&app.state,t).bands[band as usize];
    let key=fx_key(t,SLOT);
    for (name,value) in [("freq",eq::default_freq(band as usize)),("level",0.5),("width",eq::default_width(b.kind))] {
        app.plugins.set_param_named(key,&format!("Band {} {name}",band+1),value);
    }
    if let Some(h)=app.plugins.hosted.get(&key) {if let Ok(mut p)=h.plugin.lock() {p.idle();}}
    app.plugins.mark_edited(key);
    sync(app,t);
}
/// Match the full EQ's wheel gesture: five percent width per notch, only over a band token.
pub fn wheel(app:&mut App,g:Rect,x:f32,y:f32,notches:f32)->bool {
    let t=app.state.selected_mixer;
    let settings=settings(&app.state,t);
    let band=settings.bands.iter().enumerate().filter_map(|(i,b)| {
        let bx=g.x+1.+b.freq as f32*(g.w-2.);
        let by = gain_y(g, b.db as f32);
        let distance=(x-bx).hypot(y-by);
        (distance<=9.).then_some((i,distance))
    }).min_by(|a,b|a.1.total_cmp(&b.1)).map(|b|b.0);
    let Some(band)=band else {return false;};
    if notches==0. {return true;}
    if ensure(app,t).is_none() {return true;}
    let before=settings.bands[band].width;
    let after=(before+notches as f64*0.05).clamp(0.,1.);
    let key=fx_key(t,SLOT);
    if after!=before {
        crate::history::param(&mut app.state,key,14+band,Some(before),after);
        app.plugins.set_param_named(key,&format!("Band {} width",band+1),after);
        if let Some(h)=app.plugins.hosted.get(&key) {if let Ok(mut p)=h.plugin.lock() {p.idle();}}
        app.plugins.mark_edited(key);
        sync(app,t);
    }
    app.hint=std::borrow::Cow::Owned(format!("Band {} width: {:.0}%",band+1,after*100.));
    true
}

pub(crate) fn sync(app:&mut App,t:u16)->bool {
    let key = fx_key(t, SLOT);
    let Some(hosted) = app.plugins.hosted.get(&key) else { return false; };
    // A display refresh must never serialize the processor under its audio lock.
    let state = if let Some(params) = &hosted.mixer_eq {
        params.mixer_image()
    } else if hosted.name == LEMON_EQ {
        // An external copy with the same name has no linked readout.
        let Some(state) = app.plugins.eq_file_state(key) else { return false; };
        state
    } else { return false; };
    let Some(p)=mixer::track_mut(&mut app.state,t).and_then(|m|m.slots[SLOT as usize].as_mut()) else {return false;};
    if p.state==state {return false;}
    p.state=state;
    true
}
pub(crate) fn refresh_spectrum(app: &mut App, visible: bool) -> bool {
    let t = app.state.selected_mixer;
    app.transport.select_eq_scope(visible.then_some(t));
    if !visible {
        app.state.mixer.mini_eq = View::default();
        return false;
    }
    let now = std::time::Instant::now();
    let view = &mut app.state.mixer.mini_eq;
    let switched = view.track != Some(t);
    if switched {
        view.analyzer = Analyzer::default();
        view.track = Some(t);
    } else if view.updated.is_some_and(|last| now.duration_since(last) < lemon_parametric_eq_2::analyzer::FRAME) {
        return false;
    }
    let mut samples = [0.0; N];
    let Ok(rate) = app.transport.eq_scope(t, &mut samples) else { return switched; };
    view.updated = Some(now);
    view.rate = rate.unwrap_or_else(|| app.transport.sample_rate().max(44100));
    if samples.iter().all(|x| x.abs() < 1e-6) && view.analyzer.cols.iter().all(|&db| db <= -84.0) {
        let had_trace = !view.analyzer.cols.is_empty();
        if had_trace {
            view.analyzer = Analyzer::default();
        }
        return switched || had_trace;
    }
    let old = view.analyzer.cols.clone();
    view.analyzer.update(&samples, view.rate as f32, 208, &Look { precision: 1, slope: 0, smoothing: 2, average: false });
    switched || old != view.analyzer.cols
}
pub fn position(app:&mut App) {
    let t=app.state.selected_mixer;
    if mixer::locked(&app.state, t) { return; }
    let pre=mixer::track(&app.state,t).is_some_and(|m|m.parametric_pre);
    crate::history::record(&mut app.state,"EQ Pre/Post",crate::history::Snap::EqPosition(t,pre));
    if let Some(m)=mixer::track_mut(&mut app.state,t) {m.parametric_pre=!pre;}
    app.state.piano.dirty=true;
    app.invalidate();
}
pub fn toggle_bypass(app: &mut App) {
    let s = &mut app.state;
    let track = s.selected_mixer;
    if mixer::locked(s, track) { return; }
    let Some(enabled) = mixer::track(s, track).map(|m| m.slot_on[usize::from(SLOT)]) else { return };
    crate::history::record(s, "Mixer EQ bypass", crate::history::Snap::EqEnabled(track, enabled));
    if let Some(m) = mixer::track_mut(s, track) {
        m.slot_on[usize::from(SLOT)] = !enabled;
    }
    s.piano.dirty = true;
    app.invalidate();
}
pub fn draw(ui: &mut Ui, s: &State, r: Rect) {
    draw_with_scope(ui, s, r, Live::MixerEqSpectrum, false);
}

pub fn draw_attached(ui: &mut Ui, s: &State, r: Rect) {
    draw_with_scope(ui, s, r, Live::AttachedEqSpectrum, false);
}

pub(crate) fn draw_traditional(ui: &mut Ui, s: &State, space: Rect) {
    // At tall window sizes, centre the buttons, graph and labels below the inserts.
    let height = space.h.min(296.0);
    let bounds = Rect::new(space.x, space.cy() - height / 2.0, space.w, height);
    draw_with_scope(ui, s, bounds, Live::MixerEqSpectrum, true);
}

fn gain_y(graph: Rect, db: f32) -> f32 {
    graph.cy() - db.clamp(-18.0, 18.0) / 18.0 * (graph.h / 2.0 - 4.0)
}


/// A strip thumbnail uses the saved EQ curve. Painting never instantiates the processor.
pub(crate) fn preview(ui: &mut Ui, s: &State, n: u16, g: Rect, color: Color) {
    if !ui.c.visible(g) { return; }
    let grid = ui.t.text_dim.with_alpha(55);
    for f in [0.2, 0.4, 0.6, 0.8] {
        let x = g.x + f * g.w;
        ui.c.line(x, g.y, x, g.bottom(), 1., grid);
    }
    for f in [0.25, 0.5, 0.75] {
        let y = g.y + f * g.h;
        ui.c.line(g.x, y, g.right(), y, 1., grid);
    }
    let Some(m) = mixer::track(s, n) else { return };
    let Some(plugin) = &m.slots[SLOT as usize] else {
        ui.c.line(g.x, g.cy(), g.right(), g.cy(), 1.5, color);
        return;
    };
    let options = eq::Options::from_image(&plugin.state);
    let curve = settings(s, n).curve(options.design(s.mixer.mini_eq.rate.max(44100) as f64));
    let points: [_; 64] = std::array::from_fn(|i| {
        let p = i as f64 / 63.;
        (g.x + g.w * p as f32, gain_y(g, curve.db(eq::freq_hz(p)) as f32))
    });
    let enabled = m.slot_on[SLOT as usize] && m.slots_enabled && !s.mixer.all_fx_bypassed;
    ui.c.polyline(&points, 1.5, if enabled { color } else { ui.t.text_dim });
}
fn draw_with_scope(ui: &mut Ui, s: &State, r: Rect, scope: Live, compact: bool) {
    let t=s.selected_mixer;
    let m=mixer::track(s,t);
    let pre=m.is_some_and(|m|m.parametric_pre);
    let bypass = m.is_some() && crate::workspace_visibility::shown(BYPASS_VISIBILITY);
    let attached = matches!(scope, Live::AttachedEqSpectrum);
    let (pos, power, button) = if attached {
        let control = |x, w| Rect::new(x, r.y + 1.0, w, 15.0);
        let position = control(r.x, 33.0);
        let power = bypass.then(|| control(position.right() + 4.0, 41.0));
        let open = control(r.right() - 49.0, 49.0);
        (position, power, open)
    } else if compact {
        let scale = ui.c.scale;
        let gap = (5.0 * scale).round();
        let columns = if bypass { 3.0 } else { 2.0 };
        let left = (r.x * scale).round();
        let width = ((r.right() * scale).round() - left - gap * (columns - 1.0)) / columns;
        let width = width.floor();
        let control = |index: f32| Rect::new(
            (left + index * (width + gap)) / scale, r.y, width / scale, 20.0,
        );
        (control(0.0), bypass.then(|| control(1.0)), control(columns - 1.0))
    } else {
        let position = Rect::new(r.x, r.y, 49.0, 20.0);
        let open = Rect::new(r.right() - 61.0, r.y, 61.0, 20.0);
        let gap = open.x - position.right();
        let power = (bypass && gap >= 24.0).then(|| {
            Rect::new(position.right() + 4.0, r.y, (gap - 8.0).min(72.0), 20.0)
        });
        (position, power, open)
    };
    let font = Font::new(if attached { 10 } else { 11 });
    let base = if attached {
        let panel = if ui.c.ml_smooth { ui.t.inspector_panel } else { ui.t.track_header };
        panel.mix(ui.t.text_dim, 0.12)
    } else {
        ui.t.button
    };
    let radius = if attached { 2.0 } else { 3.0 };
    let hov=ui.hit(button,Action::Mix(MHit::OpenEq),"Open the full Lemon Parametric EQ â€” same settings");
    ui.c.fill_rrect(button,radius,if hov{ui.t.button_hi}else{base});
    ui.c.text_center(font,button,ui.t.text,"Open EQ");
    let hov=ui.hit(pos,Action::Mix(MHit::EqPosition),if pre{"EQ before all plugin slots. Click for Post."}else{"EQ after all plugin slots. Click for Pre."});
    ui.c.fill_rrect(pos,radius,if hov{ui.t.button_hi}else{base});
    ui.c.text_center(font,pos,ui.t.text,if pre{"Pre"}else{"Post"});
    let active = m.is_none_or(|m| m.slot_on[usize::from(SLOT)]);
    if let Some(power) = power {
        let hover = ui.hit(power, Action::Mix(MHit::EqBypass), if active {
            "Bypass this channel's parametric EQ and keep its settings"
        } else {
            "Enable this channel's parametric EQ"
        });
        ui.c.fill_rrect(power, radius, if hover { ui.t.button_hi } else { base });
        let label = if attached || power.w >= 44. { if active { "EQ On" } else { "EQ Off" } } else { "EQ" };
        ui.c.text_center(Font::new(if compact { 11 } else { 10 }), power, if active { ui.t.text } else { ui.t.accent }, label);
    } else if !attached && !compact && button.x - pos.right() >= 18.0 {
        ui.c.text(Font::new(10), r.x + 55., r.y + 4., ui.t.text, "EQ");
    }
    if r.h<55. {return;}
    let gap = if attached { 21.0 } else if compact { 26.0 } else { 24.0 };
    let g = Rect::new(r.x, r.y + gap, r.w, (r.h - gap - 14.0).max(20.0));
    ui.live(scope, g.outset(2.0));
    ui.hit(g,Action::Mix(MHit::EqGraph),mixer::eq_graph_hint(s,g,ui.mouse.0));
    let face = ui.t.s(0x1c2427);
    ui.c.fill_rrect(g, 3.0, face);
    ui.c.push_clip(g.inset(1.0));
    let grid = if compact { face.mix(ui.t.text, 0.06) } else { ui.t.s(0x334044) };
    let scale = ui.c.scale;
    let edge = if compact { 1.0 / scale } else { 1.0 };
    let snap = |p: f32| if compact { (p * scale).round() / scale } else { p };
    for hz in [100.0, 1_000.0, 10_000.0] {
        let x = snap(g.x + 1.0 + eq::freq_pos(hz) as f32 * (g.w - 2.0));
        ui.c.fill_rect(Rect::new(x, g.y, edge, g.h), grid);
    }
    let marks: &[f32] = if compact { &[-12.0, -6.0, 0.0, 6.0, 12.0] } else { &[-12.0, 0.0, 12.0] };
    for &db in marks {
        let y = snap(gain_y(g, db));
        let ink = if compact && db.abs() == 12.0 { face.mix(ui.t.text, 0.075) } else { grid };
        ui.c.fill_rect(Rect::new(g.x, y, g.w, edge), ink);
    }
    let view=&s.mixer.mini_eq;
    if view.track==Some(t) && !view.analyzer.cols.is_empty() {
        let pts:Vec<_>=view.analyzer.cols.iter().enumerate().map(|(i,db)|
            (g.x+i as f32/(view.analyzer.cols.len()-1) as f32*g.w,g.bottom()-((*db+84.)/84.).clamp(0.,1.)*g.h)).collect();
        ui.c.polyline(&pts,1.,Color::rgb(0x557d85));
    }
    let settings=settings(s,t);
    let design=m.and_then(|m|m.slots[10].as_ref()).map(|p|eq::Options::from_image(&p.state).design(view.rate.max(44100) as f64)).unwrap_or(eq::Design::Ordinary(view.rate.max(44100) as f64));
    let curve=settings.curve(design);
    let pts:Vec<_>=(0..g.w as usize).map(|i|{
        let p=i as f64/(g.w-1.) as f64;
        let db=curve.db(eq::freq_hz(p)) as f32;
        (g.x + i as f32, gain_y(g, db))
    }).collect();
    let response_color = if !active { Color::rgb(0x73797a) } else if s.graphite { ui.t.accent } else { os_theme::design::lemon::MAIN };
    ui.c.polyline(&pts, 1.6, response_color);
    for (i,b) in settings.bands.iter().enumerate() {
        let x=g.x+1.+b.freq as f32*(g.w-2.);
        let y = gain_y(g, b.db as f32);
        ui.c.fill_circle(x,y,5.5,Color::rgb(if settings.audible(i){COLORS[i]}else{0x64696b}));
        ui.c.text_center(Font::new(8),Rect::new(x-5.,y-5.,10.,10.),Color::rgb(0x142023),&format!("{}",i+1));
    }
    ui.c.pop_clip();
    ui.c.text(Font::new(9),g.x,g.bottom()+2.,ui.t.text,"20 Hz");
    ui.c.text_center(Font::new(9),Rect::new(g.cx()-20.,g.bottom()+1.,40.,12.),ui.t.text,if active{"0 dB"}else{"Bypass"});
    ui.c.text(Font::new(9),g.right()-30.,g.bottom()+2.,ui.t.text,"20 kHz");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mini_eq_scope_is_track_specific_and_finds_sine() {
        let mut scope=Scope::default();
        let signal:Vec<f32>=(0..N).flat_map(|i|{let x=(std::f32::consts::TAU*1000.*i as f32/48000.).sin()*0.5;[x,x]}).collect();
        scope.push(2,48000,&signal);
        let mut analyzer=Analyzer::default();
        let mut samples = [0.; N];
        scope.copy_latest(&mut samples);
        analyzer.update(&samples,48000.,208,&Look{precision:1,slope:0,smoothing:0,average:false});
        let peak=analyzer.cols.iter().enumerate().max_by(|a,b|a.1.total_cmp(b.1)).unwrap().0;
        let hz=eq::freq_hz(peak as f64/207.);
        assert!((hz-1000.).abs()<100.,"peak {hz}");
        scope.push(3,48000,&[0.;64]);
        scope.copy_latest(&mut samples);
        assert!(samples.iter().all(|v| *v == 0.));
    }
}
