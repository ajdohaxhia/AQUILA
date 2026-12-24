// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Native editor windows sharing the main App and audio engine.
use std::rc::Rc;
use std::num::NonZeroU32;
use std::time::{Duration, Instant};
use crate::app::{Drag, Live, PointerMotion, ViewContext};
use winit::window::CursorGrabMode;
use winit::{event::{WindowEvent,ElementState,MouseButton,MouseScrollDelta},event_loop::ActiveEventLoop,window::{Window,WindowId},keyboard::ModifiersState,dpi::{LogicalSize,PhysicalPosition,PhysicalSize}};
use crate::{app::{App,Win,Action},layout::{self,MainWin}};
use os_ui::Canvas;
use crate::{app::Scroll, help, views::settings::SAct};
#[derive(Default)]
pub struct Windows { header_samples:Option<(u16,Vec<String>)>, stems:Option<(u16,u32,Vec<std::path::PathBuf>)>, panes:Vec<Pane>, screens:Vec<[i32;4]>, main:Option<crate::app::ViewContext>, changed:bool, mixer_changed:bool, layout_generation:u64, last_palette:Option<std::sync::Arc<os_theme::Palette>> }
struct Pane {
    kind:Win, window:Rc<Window>, surface:softbuffer::Surface<Rc<Window>,Rc<Window>>, canvas:Canvas,
    cursor: Option<crate::CursorStyle>,
    eq_visible: bool,
    guide_press: Option<help::Hit>,
    guide_scroll: Option<(f32, f32, f32)>,
    frame_interval: Duration,
    frame_start: Instant,
    relative: Option<RelativeKnob>,
    mixer_view: Option<MixerView>,
    shown: bool,
    occluded: bool,
    motion:Option<crate::app::PointerMotion>, hover:Option<Action>, refresh_editors:bool, frame:MainWin, mouse:(f32,f32), mods:ModifiersState, last:Instant, painted:Instant,
}
fn mixer_control(app: &App) -> bool {
    app.state.native_input == Some(Win::Mixer) && match app.drag {
        Some(Drag::Fader { .. }) => true,
        Some(Drag::Knob { id, .. }) => id.mixer_control(),
        _ => false,
    }
}

// Relative knob movement can continue past a screen edge. Retain turning points:
// after clamping at zero or one, the first reverse delta must move the knob.
struct RelativeKnob {
    anchor: (f32, f32),
    raw: bool,
    turning_points: Vec<f32>,
}

impl RelativeKnob {
    fn queue(&mut self, mouse: (f32, f32), pending: &mut Option<PointerMotion>, dy: f32) {
        if !self.raw {
            // Until the first raw event, a stylus or a remote pointer can use absolute motion.
            *pending = None;
            self.raw = true;
        }
        if dy == 0. {return;}
        let y = pending.as_ref().map_or(mouse.1, |motion| motion.latest.1);
        let previous = self.turning_points.last().copied().unwrap_or(mouse.1);
        if (y - previous) * dy < 0. {
            self.turning_points.push(y);
        }
        PointerMotion::queue(pending, (self.anchor.0, y + dy));
    }
}

fn consume_motion(app: &mut App, mouse: &mut (f32, f32), relative: Option<&mut RelativeKnob>, motion: PointerMotion) {
    if let Some(knob) = relative {
        for y in knob.turning_points.drain(..) {
            app.mouse_move(knob.anchor.0, y);
        }
    }
    *mouse = motion.latest;
    app.apply_pointer_motion(motion);
}

// Only retain geometry during an active mixer gesture. Presses and other input
// still build current hits, as do monitor, layout and theme changes.
struct MixerView {
    view: ViewContext,
    incremental: bool,
    ultra: Option<UltraFrame>,
}

// A detached view has its own live rectangles, separate from those App::tick
// damaged in the main window. Keep the last *presented* meter values so that
// multiple intervening ticks and the final decay to silence are both covered.
struct UltraFrame {
    meters: Vec<crate::meters::Meter>,
    moving_cables: Option<os_ui::Rect>,
    selected: u16,
    scroll: f32,
    balance: f32,
    playing: bool,
    strips: Vec<StripState>,
}

#[derive(PartialEq)]
struct StripState {
    id: u64,
    volume: Option<f64>,
    pan: Option<f64>,
    separation: Option<f64>,
    enabled: bool,
    effects: bool,
    bypassed: bool,
    separator: bool,
    layout: u8,
}

fn strip_state(t: &os_model::MixerTrack) -> StripState {
    StripState {
        id: t.runtime_id, volume: t.volume, pan: t.pan, separation: t.stereo_separation,
        enabled: t.enabled, effects: t.slots_enabled, bypassed: t.strip_bypassed,
        separator: t.separator, layout: t.channel_layout,
    }
}

fn plain_ultra(app: &App) -> bool {
    use crate::knobs::KnobId;
    let s = &app.state;
    crate::mixer::ultra_compact(s) && !s.vintage_2005
        && matches!(app.drag, Some(Drag::Fader { .. } | Drag::Knob {id: KnobId::Send(..), ..}))
        && !app.loading() && !app.modal_open() && s.playlist.popup.is_none() && s.menu_open.is_none()
        && !s.rec.armed && !s.params.capture_armed && s.mixer.recording.armed.is_empty()
        && s.project.automations.is_empty() && s.params.playback.is_empty()
        && s.project.peak_links.is_empty() && s.project.plugin_modulation.is_empty()
        && !s.mixer.all_fx_bypassed && s.mixer.pending.is_empty() && s.mixer.sel.is_empty()
        && s.mixer.insertion_hover.is_none() && !s.mixer.section_motion.running()
        && !app.smooth.running()
}

impl MixerView {
    fn capture(app: &mut App, presented: bool) -> Self {
        let s = &app.state;
        let ultra = (presented && plain_ultra(app)).then(|| UltraFrame {
            meters: s.mixer.meters.clone(),
            moving_cables: {
                let cables = s.cables.borrow();
                if cables.moving() { cables.bounds() } else { None }
            },
            selected: s.selected_mixer, scroll: s.mixer_scroll, balance: s.mixer.meter_fader_balance,
            playing: app.transport.playing(),
            strips: s.project.mixer.iter().map(strip_state).collect(),
        });
        let incremental = presented && !crate::mixer::ultra_compact(s)
            && !s.rec.armed && !s.params.capture_armed && !app.animating_except_drag();
        Self { view: app.take_view_context(), incremental, ultra }
    }
}

impl UltraFrame {
    fn matches(&self, app: &App) -> bool {
        let s = &app.state;
        plain_ultra(app) && self.selected == s.selected_mixer && self.scroll == s.mixer_scroll
            && self.balance == s.mixer.meter_fader_balance && self.playing == app.transport.playing()
            && self.strips.len() == s.project.mixer.len()
            && self.strips.iter().zip(&s.project.mixer).all(|(old, current)| *old == strip_state(current))
    }

    fn damage(&self, app: &mut App) {
        for i in 0..self.meters.len().max(app.state.mixer.meters.len()) {
            let old = self.meters.get(i).copied().unwrap_or_default();
            let new = app.state.mixer.meters.get(i).copied().unwrap_or_default();
            let n = i as u16;
            if old.db != new.db || old.hold != new.hold || old.maximum != new.maximum || old.vu != new.vu {
                app.damage_live(Live::Meter(n));
            }
            if old.console_brightness != new.console_brightness {app.damage_live(Live::ConsoleActivity(n));}
            if old.tame_reduction != new.tame_reduction {app.damage_live(Live::TameReduction(n));}
        }
        // The last presentation can precede several physics steps. Include the
        // old position and the final one, including the frame that settles.
        let cables = app.state.cables.borrow();
        let now = if self.moving_cables.is_some() || cables.moving() { cables.bounds() } else { None };
        drop(cables);
        if let Some(bounds) = self.moving_cables { app.damage_rect(bounds.outset(3.)); }
        if let Some(bounds) = now { app.damage_rect(bounds.outset(3.)); }
        app.damage_live(Live::MixerEqSpectrum);
    }
}

fn audible_send(app: &App) -> Option<bool> {
    if let Some(Drag::Knob { id: crate::knobs::KnobId::Send(src, dst), .. }) = app.drag {
        return crate::mixer::send(&app.state, src, dst).map(|level| level > 0.);
    }
    None
}

fn mixer_frame(
    app: &mut App, canvas: &mut Canvas, previous: MixerView, mouse: &mut (f32, f32),
    relative: Option<&mut RelativeKnob>, motion: Option<PointerMotion>,
) -> Option<Vec<os_ui::Rect>> {
    app.restore_view_context(previous.view);
    app.state.native_view = Some(Win::Mixer);
    app.mouse = *mouse;
    let ultra = previous.ultra.filter(|frame| frame.matches(app));
    let audible = audible_send(app);
    if let Some(motion) = motion { consume_motion(app, mouse, relative, motion); }
    // A send crossing zero also changes the colour of the entire routing cable.
    let stopped = previous.incremental && !crate::mixer::ultra_compact(&app.state)
        && !app.state.rec.armed && !app.state.params.capture_armed
        && !app.animating_except_drag();
    let damage = if (ultra.is_some() || stopped) && audible == audible_send(app) {
        if let Some(frame) = ultra {frame.damage(app);}
        if let Some(Drag::Knob { id, .. }) = app.drag {
            app.damage_live(Live::MixerKnobReadout(id));
        }
        app.take_damage().flatten()
    } else {
        None
    };
    app.paint_region(canvas, damage.as_deref());
    damage
}

fn monitor_interval(window: &Window) -> Duration {
    crate::shell::frame_interval(window.current_monitor().and_then(|m| m.refresh_rate_millihertz()))
}

fn copy_damage(canvas: &Canvas, buf: &mut [u32], rects: &[os_ui::Rect]) -> Vec<softbuffer::Rect> {
    let mut damage = Vec::with_capacity(rects.len());
    for r in rects {
        let px = canvas.device_rect(*r);
        let (x, y, w, h) = if canvas.neon_3036 {canvas.light_damage(px)} else {px};
        if let (Some(width), Some(height)) = (NonZeroU32::new(w as u32), NonZeroU32::new(h as u32)) {
            canvas.copy_region_to_xrgb(buf, (x, y, w, h));
            damage.push(softbuffer::Rect { x: x as u32, y: y as u32, width, height });
        }
    }
    damage
}

impl Pane {
    fn deadline(&self, animating: bool) -> Instant {
        if self.kind == Win::Guide { return self.painted + Duration::from_millis(250); }
        if !animating && self.motion.is_none() { return self.painted + Duration::from_millis(100); }
        (self.frame_start + crate::shell::paced(self.frame_interval, animating)).max(self.painted + crate::shell::IDLE)
    }

    fn hold_knob(&mut self) {
        let grabbed = self.window.set_cursor_grab(CursorGrabMode::Locked).is_ok()
            || (cfg!(windows) && self.window.set_cursor_grab(CursorGrabMode::Confined).is_ok());
        if !grabbed { return; }
        self.relative = Some(RelativeKnob {
            anchor: self.mouse, raw: false, turning_points: Vec::new(),
        });
    }

    fn release_knob(&mut self, restore_position: bool) -> Option<(f32, f32)> {
        let held = self.relative.take()?;
        if restore_position && held.raw {
            let scale = crate::ui_scale(&self.window);
            let _ = self.window.set_cursor_position(PhysicalPosition::new(
                f64::from(held.anchor.0) * scale, f64::from(held.anchor.1) * scale));
        }
        let _ = self.window.set_cursor_grab(CursorGrabMode::None);
        if !held.raw { return None; }
        self.window.set_cursor_visible(true);
        self.mouse = held.anchor;
        Some(held.anchor)
    }

    fn finish_hidden_mixer(&mut self, app: &mut App) {
        if let Some(previous) = self.mixer_view.take() {
            app.restore_view_context(previous.view);
        }
        app.state.native_view = Some(Win::Mixer);
        app.mouse = self.mouse;
        if let Some(motion) = self.motion.take() {
            consume_motion(app, &mut self.mouse, self.relative.as_mut(), motion);
        }
        self.release_knob(false);
        app.mouse_up();
    }
}
fn key(w:Win)-> &'static str {match w {Win::Guide=>"native_user_guide",Win::Visualizer=>"native_visualizer",Win::Score=>"native_score_editor",Win::Browser=>"native_browser",Win::Mixer=>"native_mixer",Win::ChannelRack=>"native_channel_rack",Win::PianoRoll=>"native_piano",_=>"native_playlist"}}
fn title(w:Win)-> &'static str {match w {Win::Guide=>"AQUILA - User Guide",Win::Visualizer=>"AQUILA - Visualizer",Win::Score=>"AQUILA - Score Editor",Win::Browser=>"AQUILA - Browser",Win::Mixer=>"AQUILA - Mixer",Win::ChannelRack=>"ML Studio - Channel Rack",Win::PianoRoll=>"AQUILA - Piano roll",_=>"AQUILA - Playlist"}}
impl Windows {
    pub fn relative_motion(&mut self, app: &App, delta: (f64, f64)) -> bool {
        if !mixer_control(app) { return false; }
        let Some(p) = self.panes.iter_mut().find(|p| p.relative.is_some()) else { return false };
        if let Some(knob) = p.relative.as_mut() {
            // Hiding the pointer can generate a synthetic position at the centre
            // of a Win32 window. Ignore it only once real relative input arrives.
            if !knob.raw { p.window.set_cursor_visible(false); }
            knob.queue(p.mouse, &mut p.motion, (delta.1 / f64::from(p.canvas.scale)) as f32);
        }
        true
    }

    pub fn next_frame(&self, app: &App) -> Option<Instant> {
        if self.panes.is_empty() || !app.project_windows_ready() { return None; }
        let animating = app.animating();
        let now = Instant::now();
        self.panes.iter().filter(|p| !p.occluded && p.kind != Win::Guide)
            .filter_map(|p| {
                let frame = (animating || p.motion.is_some()).then(|| p.deadline(animating));
                let deadline = frame.into_iter().chain(app.menu_hover_deadline(Some(p.kind))).min()?;
                if deadline > now {return Some(deadline);}
                // Processing the main tick may have crossed this deadline after sync.
                // Don't spin on a deadline in the past for a hidden window.
                p.window.request_redraw();
                None
            }).min()
    }

    pub fn flush_stems(&mut self,app:&mut App){
        if let Some((row,paths))=self.header_samples.take(){crate::playlist_tracks::drops::samples(app,paths,row);self.changed=true;}
        if let Some((track,tick,files))=self.stems.take(){app.import_stems(files,track,tick);self.changed=true;}
    }
    pub fn pane_window(&self, id: WindowId) -> Option<&Window> { self.panes.iter().find(|p| p.window.id() == id).map(|p| p.window.as_ref()) }
    pub fn browser_window(&self) -> Option<&Window> { self.panes.iter().find(|p| p.kind == Win::Browser).map(|p| p.window.as_ref()) }

    #[cfg(windows)]
    pub fn drop_browser_effect(&mut self, app: &mut App) -> bool {
        let Some(index) = self.panes.iter().position(|p| p.kind == Win::Mixer) else { return false };
        let Some((x, y)) = crate::client_point(&self.panes[index].window) else { return false };
        self.save_main(app);
        let pane = &mut self.panes[index];
        let scale = crate::ui_scale(&pane.window) as f32;
        let size = pane.window.inner_size();
        if pane.canvas.pixmap.width() != size.width || pane.canvas.pixmap.height() != size.height || pane.canvas.scale != scale {
            pane.canvas.resize(size.width, size.height, scale);
        }
        let at = (x as f32 / scale, y as f32 / scale);
        app.state.native_view = Some(Win::Mixer);
        app.state.display_scale = pane.window.scale_factor() as f32;
        app.mouse = at;
        app.hover = None;
        set_rack_parent(app, &pane.window);
        app.paint(&mut pane.canvas, None);
        // The Browser still holds mouse capture even though the cursor is over the Mixer.
        let dropped = app.drop_browser_effect_at(at);
        self.changed |= dropped;
        if dropped {
            pane.mouse = at;
            pane.window.request_redraw();
        }
        dropped
    }

    fn save_main(&mut self,app:&mut App){if self.main.is_none(){self.main=Some(app.take_view_context());}}
    pub fn restore_main(&mut self,app:&mut App)->bool {
        let Some(c) = self.main.take() else { return false };
        app.restore_view_context(c);
        if self.changed {
            app.invalidate();
        } else if self.mixer_changed {
            // The hint band is already damaged by restore_view_context.
            app.damage_live(Live::AttachedInspector);
            app.damage_live(Live::SmoothInspector);
        }
        self.changed = false;
        self.mixer_changed = false;
        true
    }

    pub fn owns(&self,id:WindowId)->bool {self.panes.iter().any(|p|p.window.id()==id)}
    pub fn prepare_drag(&mut self,app:&mut App) {
        if !app.project_windows_ready(){return;}
        let external=app.state.sample_drop.external&&app.state.sample_drop.surface.is_some();
        let target=if external{app.state.sample_drop.surface}else{app.state.native_input};
        // A mixer control has no edge scrolling or drop target. Its own window
        // consumes the gesture, leaving tick() in the main view for meter damage.
        if !external && mixer_control(app) { return; }
        if !external && app.pattern_brush_active() && !app.transport.playing() {
            return; // The detached Playlist consumes this stroke in its own frame.
        }
        if (!external&&app.drag.is_none())||!self.panes.iter().any(|p|Some(p.kind)==target){return;}
        self.save_main(app);
        if let Some(p)=self.panes.iter_mut().find(|p|Some(p.kind)==target) {
            if external {if let (Some((at,_)),Ok(pos))=(crate::screen_state(&p.window),p.window.inner_position()){let scale=crate::ui_scale(&p.window) as f32;p.mouse=((at.0-pos.x) as f32/scale,(at.1-pos.y) as f32/scale);}}
            app.state.native_view=Some(p.kind);app.mouse=p.mouse;set_rack_parent(app,&p.window);app.hover=p.hover.clone();
            if external && p.kind == Win::Browser { crate::views::browser::library::hover(app, p.mouse.0, p.mouse.1); }
            app.paint(&mut p.canvas,None);
            if external{crate::drop_preview::poll(app);p.window.request_redraw();}
        }
    }
    pub(crate) fn theme_changed(&mut self) -> bool {
        let current = os_theme::current();
        if self.last_palette.as_ref().is_some_and(|previous| std::sync::Arc::ptr_eq(previous, &current)) {
            return false;
        }
        self.last_palette = Some(current);
        true
    }
    pub fn save(&self) {for p in &self.panes {layout::save_native(key(p.kind),p.frame);}}
    pub fn sync(&mut self,app:&mut App,el:&ActiveEventLoop,cache:&mut crate::CursorCache,screens:&[[i32;4]]) {
        // Keep the saved layout pending until hosting finishes. Creating a pane paints it
        // immediately, which can otherwise open native Mixer editors halfway through loading.
        if !app.project_windows_ready(){return;}
        let changed=screens!=self.screens;
        if changed {self.screens=screens.to_vec();}
        if self.layout_generation!=app.state.native_layout_generation {
            self.layout_generation=app.state.native_layout_generation;
            for p in &mut self.panes {if let Some((_,f))=app.state.native_frames.iter().find(|(w,_)|*w==p.kind){
                let f=layout::on_screens(*f,screens);p.window.set_maximized(false);p.window.set_outer_position(frame_position(f));let _=p.window.request_inner_size(frame_size(f));p.window.set_maximized(f.max);p.frame=f;
            }}
        }
        self.panes.retain_mut(|p|{let keep=if p.kind==Win::Guide {help::detached_open(&app.state)} else {app.state.native_detached.contains(&p.kind)&&app.state.shown(p.kind)};if !keep {p.release_knob(false);#[cfg(windows)] if p.kind==Win::Mixer {app.editors.close_racks(&mut app.state.session.plugins);}layout::save_native(key(p.kind),p.frame);}keep});
        let mut created=Vec::new();
        let mut kinds = app.state.native_detached.clone();
        if help::detached_open(&app.state) { kinds.push(Win::Guide); }
        for kind in kinds {
            if (kind!=Win::Guide && !app.state.shown(kind))||self.panes.iter().any(|p|p.kind==kind){continue;}
            let initial=app.state.native_frames.iter().find(|(w,_)|*w==kind).map(|(_,f)|*f).or_else(||layout::native_win(key(kind))).unwrap_or(MainWin{pos:(100,100),size:match kind {Win::Browser=>(380,680),Win::Guide=>(1050,770),Win::ChannelRack=>(830,360),_=>(1100,800)},max:false});
            let frame=layout::on_screens(initial,screens);
            let (min_w, min_h) = if kind == Win::ChannelRack {
                (if app.state.vintage_2005 { 396.0 } else { 540.0 }, crate::views::rack::min_h(&app.state))
            } else {
                kind.min_size()
            };
            let attrs=Window::default_attributes().with_title(title(kind)).with_inner_size(frame_size(frame)).with_position(frame_position(frame)).with_min_inner_size(LogicalSize::new(f64::from(min_w),f64::from(min_h))).with_maximized(frame.max).with_visible(false);
            #[cfg(windows)]
            let attrs = if kind == Win::Mixer && app.plugins.owner != 0 {
                use winit::platform::windows::WindowAttributesExtWindows;
                attrs.with_owner_window(app.plugins.owner as _)
            } else {
                attrs
            };
            let made=(||->Result<Pane,String>{
                let window=Rc::new(el.create_window(attrs).map_err(|e|e.to_string())?);
                let context=softbuffer::Context::new(window.clone()).map_err(|e|e.to_string())?;
                let surface=softbuffer::Surface::new(&context,window.clone()).map_err(|e|e.to_string())?;
                let size=window.inner_size();let canvas=Canvas::new(size.width.max(1),size.height.max(1),crate::ui_scale(&window) as f32).map_err(|e|e.to_string())?;
                Ok(Pane{kind,frame_interval:monitor_interval(&window),frame_start:Instant::now(),relative:None,mixer_view:None,shown:false,occluded:false,window,surface,canvas,cursor:None,eq_visible:false,guide_press:None,guide_scroll:None,motion:None,hover:None,refresh_editors:false,frame,mouse:(-1.,-1.),mods:ModifiersState::empty(),last:Instant::now(),painted:Instant::now()})
            })();
            match made {Ok(p)=>{created.push(p.window.id());self.panes.push(p);},Err(e)=>{if kind==Win::Guide {help::fallback_to_docked(app);} else {app.state.native_detached.retain(|w|*w!=kind);} app.state.message=Some(format!("Could not detach window: {e}"));}}
        }
        // Each applied theme publishes a new shared palette. Pick up the
        // latest edit on this event-loop turn, including Cancel and Undo.
        let theme_changed = !self.panes.is_empty() && self.theme_changed();
        let animating = !self.panes.is_empty() && app.animating();
        for p in &mut self.panes {
            if p.kind == Win::Mixer {
                if !mixer_control(app) {
                    if p.release_knob(true).is_some() { p.motion = None; }
                    p.mixer_view = None;
                } else if theme_changed || changed {
                    p.mixer_view = None;
                }
            }
            if p.kind!=Win::Guide {app.state.native_frames.retain(|(w,_)|*w!=p.kind);app.state.native_frames.push((p.kind,p.frame));}
            if changed {
                let next=layout::on_screens(p.frame,screens);
                if next!=p.frame {p.window.set_maximized(false);p.window.set_outer_position(frame_position(next));let _=p.window.request_inner_size(frame_size(next));p.frame=next;}
            }
            if !p.occluded && (theme_changed || Instant::now() >= p.deadline(animating)) {p.window.request_redraw();}
        }
        for id in created {self.event(app,el,id,WindowEvent::RedrawRequested,cache);}
        if std::mem::take(&mut app.state.guide.focus_window)
            && let Some(pane) = self.panes.iter().find(|pane| pane.kind == Win::Guide)
        {
            pane.window.set_minimized(false);
            pane.window.focus_window();
        }
        if std::mem::take(&mut app.state.playlist.visuals.focus) && let Some(pane) = self.panes.iter().find(|pane| pane.kind == Win::Visualizer) {
            pane.window.set_minimized(false);
            pane.window.focus_window();
        }
        app.detached_eq_visible = self.panes.iter().any(|p| {
            matches!(p.kind,Win::Mixer|Win::Playlist) && p.eq_visible && p.window.is_minimized() != Some(true)
        });
    }

    #[cfg(windows)]
    pub fn motion_due(&self) -> bool {
        let now = Instant::now();
        self.panes.iter().any(|p| !p.occluded && p.motion.is_some() && now >= p.deadline(true))
    }

    #[cfg(windows)]
    pub fn present_overdue_playback(&mut self, app: &mut App, el: &ActiveEventLoop, cache: &mut crate::CursorCache, max_gap: std::time::Duration) {
        let overdue: Vec<_> = self.panes.iter().filter(|pane| {
            !pane.occluded && ((pane.motion.is_some() && Instant::now() >= pane.deadline(true))
                || (pane.kind == Win::Mixer || (pane.kind == Win::Playlist && (pane.eq_visible || app.transport.song() && app.transport.playing())))
                    && pane.painted.elapsed() >= max_gap)
                && pane.window.is_minimized() != Some(true)
        }).map(|pane| pane.window.id()).collect();
        for id in overdue {
            self.event(app, el, id, WindowEvent::RedrawRequested, cache);
        }
    }

    pub fn event(&mut self,app:&mut App,_el:&ActiveEventLoop,id:WindowId,event:WindowEvent,cache:&mut crate::CursorCache) {
        if self.panes.iter().any(|p| p.window.id() == id && p.kind == Win::Guide) {
            self.guide_event(app, id, event);
            return;
        }
        // Existing panes also receive queued redraw/resize events while a new project
        // loads. Do not repaint plugins or overwrite the incoming project's saved frame.
        if !app.project_windows_ready(){return;}
        if app.loading() && matches!(event,WindowEvent::MouseInput{state:ElementState::Pressed,..}|WindowEvent::KeyboardInput{..}|WindowEvent::MouseWheel{..}|WindowEvent::DroppedFile(_)){return;}
        // Mouse input is consumed once per frame, not at the mouse polling rate.
        if let WindowEvent::CursorMoved{position,..}=&event {
            if let Some(p) = self.panes.iter_mut().find(|p| p.window.id() == id) {
                if p.relative.as_ref().is_some_and(|knob| knob.raw) || (p.kind != Win::Mixer && mixer_control(app)) {return;}
                let scale = crate::ui_scale(&p.window) as f32;
                let pos = (position.x as f32 / scale, position.y as f32 / scale);
                crate::app::PointerMotion::queue(&mut p.motion, pos);
            }
            return;
        }
        self.save_main(app);
        let Some(p)=self.panes.iter_mut().find(|p|p.window.id()==id)else{return};
        let scale=crate::ui_scale(&p.window) as f32;
        match event {
            WindowEvent::Occluded(hidden) => {
                p.occluded=hidden;
                if !hidden {p.window.request_redraw();}
            }
            WindowEvent::Resized(size) => p.occluded=size.width==0 || size.height==0,
            WindowEvent::Focused(true) => p.occluded=false,
            _ => {}
        }
        if matches!(event,WindowEvent::Moved(_)|WindowEvent::Resized(_)) {
            if !p.window.is_maximized() && p.window.is_minimized()!=Some(true) {if let Some((pos,size))=crate::frame_of(&p.window){p.frame.pos=pos;p.frame.size=size;}}
            p.frame.max=p.window.is_maximized();
            app.state.native_frames.retain(|(w,_)|*w!=p.kind);app.state.native_frames.push((p.kind,p.frame));
        }
        if matches!(event,WindowEvent::CloseRequested) {
            app.cancel_menu_hover(Some(p.kind));
            if p.kind == Win::Mixer && mixer_control(app) {
                p.finish_hidden_mixer(app);
            }
            app.state.hide(p.kind);self.changed=true;return;
        }
        if matches!(event,WindowEvent::Focused(true)|WindowEvent::MouseInput{state:ElementState::Pressed,..}|WindowEvent::KeyboardInput{..}|WindowEvent::MouseWheel{..}) {if app.state.native_input!=Some(p.kind){self.changed|=app.state.playlist.popup.is_some()||app.state.menu_open.is_some();app.state.playlist.popup=None;app.state.menu_open=None;}app.state.raise(p.kind);app.state.native_input=Some(p.kind);app.auto_close.main_focused=true;}
        let direct = p.kind == Win::Mixer && mixer_control(app);
        if matches!(event, WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false) | WindowEvent::Occluded(true)) {
            app.cancel_menu_hover(Some(p.kind));
        }
        if matches!(event,WindowEvent::Focused(false)) {
            if !direct {p.motion=None;}
            app.typing_release_all();
        }
        if p.kind==Win::Browser && matches!(event,WindowEvent::CursorLeft{..}|WindowEvent::Focused(false)) {
            p.motion=None;p.mouse=(-1.,-1.);
            if app.state.browser_library.open {crate::views::browser::library::leave(app);p.window.request_redraw();}
        }
        if p.kind == Win::Mixer
            && matches!(event, WindowEvent::CursorLeft { .. })
            && app.drag.is_none() && app.pressed.is_none()
        {
            p.motion = None;
            p.mouse = (-1.0, -1.0);
            if p.hover.take().is_some() {
                p.window.request_redraw();
            }
        }
        if !needs_layout(&event,app.drag.is_some()||app.pressed.is_some()) {
            if matches!(event,WindowEvent::Moved(_)|WindowEvent::ScaleFactorChanged{..}) {
                p.frame_interval=monitor_interval(&p.window);
                p.refresh_editors=true;
                p.mixer_view=None;
            }
            if matches!(event,WindowEvent::Resized(_)|WindowEvent::ScaleFactorChanged{..}) {p.window.request_redraw();}
            return;
        }
        let redraw=matches!(event,WindowEvent::RedrawRequested);
        if redraw {p.frame_start=Instant::now();}
        let size=p.window.inner_size();
        if size.width==0||size.height==0 {
            if direct && matches!(event, WindowEvent::Focused(false) | WindowEvent::MouseInput {state:ElementState::Released,..}) {
                p.finish_hidden_mixer(app);
                self.changed=true;
            }
            return;
        }
        if p.canvas.pixmap.width()!=size.width||p.canvas.pixmap.height()!=size.height||p.canvas.scale!=scale {
            p.mixer_view=None;
            p.canvas.resize(size.width,size.height,scale);
        }
        app.state.native_view=Some(p.kind);app.state.display_scale=p.window.scale_factor() as f32;app.mouse=p.mouse;
        set_rack_parent(app,&p.window);app.hover=p.hover.clone();
        let mut region = None;
        if p.kind != Win::Mixer && mixer_control(app) { p.motion=None; }
        let moved = p.motion.is_some();
        if direct && redraw && (moved || p.mixer_view.as_ref().is_some_and(|v| v.ultra.is_some()))
            && let Some(view) = p.mixer_view.take()
        {
            region = mixer_frame(app, &mut p.canvas, view, &mut p.mouse, p.relative.as_mut(), p.motion.take());
        } else if direct && matches!(event, WindowEvent::Focused(false) | WindowEvent::MouseInput {state:ElementState::Released,..}
            | WindowEvent::ModifiersChanged(_)) && let Some(view) = p.mixer_view.take()
        {
            app.restore_view_context(view.view);
            app.state.native_view = Some(Win::Mixer);
        } else {
            p.mixer_view=None;
            app.paint(&mut p.canvas,None);
        }
        if matches!(p.kind, Win::Mixer | Win::Playlist) {
            p.eq_visible = app.mixer_eq_region().is_some();
        }
        if let Some(motion) = p.motion.take() {
            consume_motion(app, &mut p.mouse, p.relative.as_mut(), motion);
            // The first paint sets up the detached window's hit geometry. Include the
            // queued drag in this presentation using only the regions it changed.
            let brushing = p.kind == Win::Playlist
                && matches!(app.drag, Some(crate::app::Drag::Pl(crate::playlist::PlDrag::Paint { .. })));
            if redraw && direct {
                // First frame after a resize/theme switch has no retained geometry.
                app.paint(&mut p.canvas, None);
            } else if redraw && (brushing || app.frame_paced_drag() == Some(p.kind))
                && let Some(damage) = app.take_damage()
            {
                app.paint_region(&mut p.canvas, damage.as_deref());
            }
        }
        if redraw && app.expire_menu_hover() {
            app.paint(&mut p.canvas, None);
            region = None;
        }
        if moved && app.drag.is_some() {
            if direct && !app.state.rec.armed && !app.state.params.capture_armed {
                self.mixer_changed = true;
            } else {
                self.changed = true;
            }
        }
        if redraw && p.kind == Win::Playlist && app.state.native_input == Some(p.kind)
            && app.pattern_brush_active() && !app.transport.playing() && app.playlist_stroke_edge_scroll()
        {
            self.changed = true;
            if let Some(damage) = app.take_damage() {
                app.paint_region(&mut p.canvas, damage.as_deref());
            }
        }
        p.refresh_editors|=matches!(event,WindowEvent::Moved(_)|WindowEvent::ScaleFactorChanged{..});
        self.changed|=matches!(event,WindowEvent::MouseInput{..}|WindowEvent::MouseWheel{..}|WindowEvent::KeyboardInput{..}|WindowEvent::DroppedFile(_)|WindowEvent::Focused(_));
        let mut presented_mixer = false;
        match event {
            WindowEvent::RedrawRequested=>{
                if let (Some(w),Some(h))=(NonZeroU32::new(size.width),NonZeroU32::new(size.height)) {
                    if p.surface.resize(w,h).is_ok() {if let Ok(mut buf)=p.surface.buffer_mut(){
                        let presented = if buf.age() == 1 && let Some(rects) = region.as_deref() {
                            let damage = copy_damage(&p.canvas, &mut buf, rects);
                            if damage.is_empty() { buf.present() } else { buf.present_with_damage(&damage) }
                        } else {
                            p.canvas.copy_to_xrgb(&mut buf);
                            buf.present()
                        };
                        if presented.is_ok() {
                            if !p.shown {p.window.set_visible(true);p.shown=true;}
                            presented_mixer = direct;
                        }
                    }}
                }
                p.painted=Instant::now();
            }
            WindowEvent::Focused(false)=>{
                app.ralt = false;
                app.lalt = false;
                app.cancel_effect_drag();
                app.mouse_up_at(p.release_knob(false));
            }
            WindowEvent::CursorMoved{position,..}=>{p.mouse=(position.x as f32/scale,position.y as f32/scale);app.mouse_move(p.mouse.0,p.mouse.1);}
            WindowEvent::ModifiersChanged(m)=>{p.mods=m.state();app.ctrl=crate::ctrl(p.mods);app.shift=p.mods.shift_key();app.alt=p.mods.alt_key();}
            WindowEvent::MouseInput{state,button,..}=>{
                app.state.native_input=Some(p.kind);
                if state==ElementState::Released {app.mouse_up_at(p.release_knob(true));}else {
                    let hit=app.hits.iter().rev().find(|h|h.rect.contains(p.mouse.0,p.mouse.1)).map(|h|h.action.clone());
                    match (button,hit) {
                        (MouseButton::Left,Some(Action::WinDrag(_)))=>{if p.last.elapsed().as_millis()<350{p.window.set_maximized(!p.window.is_maximized());}else{let _=p.window.drag_window();}p.last=Instant::now();}
                        (MouseButton::Left,Some(Action::MaxWin(_)))=>p.window.set_maximized(!p.window.is_maximized()),
                        (MouseButton::Left,Some(Action::MinWin(_)))=>p.window.set_minimized(true),
                        (MouseButton::Left,_)=>app.mouse_down(),(MouseButton::Right,_)=>app.mouse_down_right(),(MouseButton::Middle,_)=>app.mouse_down_middle(),_=>{}
                    }
                    if p.kind == Win::Mixer && mixer_control(app) && app.cursor_locked() && p.relative.is_none() {
                        p.hold_knob();
                    }
                }
            }
            WindowEvent::MouseWheel{delta,..}=>{app.state.native_input=Some(p.kind);let (x,y)=match delta{MouseScrollDelta::LineDelta(x,y)=>(x,y),MouseScrollDelta::PixelDelta(p)=>(p.x as f32/40.,p.y as f32/40.)};app.wheel(x,y,p.mods.shift_key(),crate::ctrl(p.mods));}
            WindowEvent::KeyboardInput{event,is_synthetic,..}=>{
                app.state.native_input=Some(p.kind);
                crate::keyboard_input(app, event, p.mods, is_synthetic);
            }
            WindowEvent::HoveredFile(path)=>{crate::drop_preview::hover_file(app,path,Some(p.kind));p.window.request_redraw();},
            WindowEvent::HoveredFileCancelled=>{crate::drop_preview::clear(app);p.window.request_redraw();},
            WindowEvent::DroppedFile(path)=>{
                crate::drop_preview::clear(app);
                app.state.native_input=Some(p.kind);
                let at=crate::screen_state(&p.window).map(|v|v.0);
                #[cfg(target_os="linux")] let at=at.or_else(crate::plugin_window::pointer);
                if let (Some((cx,cy)),Ok(origin))=(at,p.window.inner_position()){
                    app.mouse=((cx-origin.x) as f32/scale,(cy-origin.y) as f32/scale);
                }
                if p.kind==Win::Playlist && !app.modal_open() && crate::views::browser::file_icon(&path.to_string_lossy())==crate::icons::Icon::FileAudio
                    && let Some(row)=crate::playlist_tracks::drops::header_at(app){
                    self.header_samples.get_or_insert_with(||(row,Vec::new())).1.push(path.to_string_lossy().into_owned());
                }else if p.kind==Win::Playlist && !app.modal_open() && crate::views::browser::file_icon(&path.to_string_lossy())==crate::icons::Icon::FileAudio
                    && let Some((track,tick))=app.playlist_drop_position(){
                    self.stems.get_or_insert_with(||(track,tick,Vec::new())).2.push(path);
                }else{app.drop_file_at_plugin(path,None);}
            }
            _=>{}
        }
        if !redraw {
            if p.relative.is_some() && !app.cursor_locked() { p.release_knob(true); }
            p.window.request_redraw();
        }
        #[cfg(windows)] if p.kind==Win::Mixer && redraw && p.refresh_editors {for editor in app.editors.editors.values(){if let Some(e)=&editor.rack_editor{e.refresh();}}}
        let style = crate::cursor_style(app, &p.window, app.cursor());
        if p.cursor != Some(style) {
            crate::apply_window_cursor(&p.window, _el, style, cache);
            p.cursor = Some(style);
        }
        p.hover=app.hover.clone();
        if redraw {p.refresh_editors=false;}
        if p.kind == Win::Mixer && mixer_control(app) && (presented_mixer || !redraw) {
            p.mixer_view = Some(MixerView::capture(app, presented_mixer));
        }
    }

    fn guide_event(&mut self, app: &mut App, id: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            help::close_detached(app);
            return;
        }
        if !help::detached_open(&app.state) {
            return;
        }
        let Some(pane) = self.panes.iter_mut().find(|pane| pane.window.id() == id) else { return };
        let scale = crate::ui_scale(&pane.window) as f32;
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }) {
            if !pane.window.is_maximized() && pane.window.is_minimized() != Some(true)
                && let Some((pos, size)) = crate::frame_of(&pane.window)
            {
                pane.frame.pos = pos;
                pane.frame.size = size;
            }
            pane.frame.max = pane.window.is_maximized();
            pane.window.request_redraw();
            return;
        }
        let size = pane.window.inner_size();
        if size.width == 0 || size.height == 0 || pane.window.is_minimized() == Some(true) {
            return;
        }
        if pane.canvas.pixmap.width() != size.width || pane.canvas.pixmap.height() != size.height || pane.canvas.scale != scale {
            pane.canvas.resize(size.width, size.height, scale);
        }
        let height = help::detached_body_height(pane.canvas.size());
        let mut repaint = true;
        match event {
            WindowEvent::ModifiersChanged(modifiers) => {
                pane.mods = modifiers.state();
                repaint = false;
            }
            WindowEvent::Focused(false) => {
                pane.guide_press = None;
                pane.guide_scroll = None;
            }
            WindowEvent::CursorLeft { .. } => {
                pane.mouse = (-1., -1.);
                pane.hover = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                pane.mouse = (position.x as f32 / scale, position.y as f32 / scale);
                if let Some((start, scroll, ratio)) = pane.guide_scroll {
                    app.state.guide.scroll_by(scroll + (pane.mouse.1 - start) * ratio - app.state.guide.scroll, height);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(x, y) => -(x + y) * 63.,
                    MouseScrollDelta::PixelDelta(p) => -(p.x + p.y) as f32 / scale,
                };
                help::scroll_detached(app, amount, height);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                app.shift = pane.mods.shift_key();
                let key = crate::shell::normalize_shortcut_key(app, event.logical_key, event.physical_key, pane.mods);
                help::guide_key(app, &key, crate::ctrl(pane.mods), pane.mods.alt_key(), true, height);
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.main = Some(app.take_view_context());
                paint_guide(app, pane);
                let action = app.top_hit(pane.mouse.0, pane.mouse.1).map(|hit| hit.action.clone());
                let target = match action {
                    Some(Action::Settings(SAct::Help(hit))) => Some(hit),
                    _ => None,
                };
                if state == ElementState::Pressed {
                    pane.guide_press = target;
                    if action == Some(Action::Scrollbar(Scroll::Guide)) && let Some(bar) = app.bar(Scroll::Guide) {
                        let y = pane.mouse.1 - bar.track.y;
                        let position = app.state.guide.scroll.clamp(0., bar.max);
                        let thumb = bar.thumb_at(position);
                        let next = if (thumb..=thumb + bar.thumb).contains(&y) {
                            position
                        } else {
                            ((y - bar.thumb / 2.) * bar.ratio()).clamp(0., bar.max)
                        };
                        app.state.guide.scroll = next;
                        pane.guide_scroll = Some((pane.mouse.1, next, bar.ratio()));
                    }
                } else {
                    pane.guide_scroll = None;
                    if let Some(hit) = pane.guide_press.take().filter(|hit| Some(*hit) == target) {
                        help::guide_act(app, hit, true);
                        self.changed |= matches!(hit, help::Hit::Detach | help::Hit::ShowWhere);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.main = Some(app.take_view_context());
                paint_guide(app, pane);
                pane.painted = Instant::now();
                if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                    && pane.surface.resize(w, h).is_ok()
                    && let Ok(mut buffer) = pane.surface.buffer_mut()
                {
                    pane.canvas.copy_to_xrgb(&mut buffer);
                    let _ = buffer.present();
                    pane.window.set_visible(true);
                }
                repaint = false;
            }
            _ => repaint = false,
        }
        if repaint {
            pane.window.request_redraw();
        }
    }
}

fn paint_guide(app: &mut App, pane: &mut Pane) {
    app.state.native_view = Some(Win::Guide);
    app.mouse = pane.mouse;
    app.hover = pane.hover.clone();
    app.paint(&mut pane.canvas, None);
    let next = app.top_hit(pane.mouse.0, pane.mouse.1).map(|hit| hit.action.clone());
    if next != pane.hover {
        pane.hover = next;
        app.hover = pane.hover.clone();
        app.paint(&mut pane.canvas, None);
    }
}

// Match main.rs::frame_of: macOS stores points, Windows/Linux store pixels.
fn frame_position(frame:MainWin)->winit::dpi::Position {
    if cfg!(target_os="macos") {winit::dpi::LogicalPosition::new(frame.pos.0 as f64,frame.pos.1 as f64).into()}
    else {PhysicalPosition::new(frame.pos.0,frame.pos.1).into()}
}
fn frame_size(frame:MainWin)->winit::dpi::Size {
    if cfg!(target_os="macos") {LogicalSize::new(frame.size.0 as f64,frame.size.1 as f64).into()}
    else {PhysicalSize::new(frame.size.0,frame.size.1).into()}
}

fn set_rack_parent(app:&mut App,window:&Window){
    #[cfg(windows)] {use winit::raw_window_handle::{HasWindowHandle,RawWindowHandle};app.rack_parent=match window.window_handle().map(|h|h.as_raw()){Ok(RawWindowHandle::Win32(h))=>h.hwnd.get(),_=>0};}
    #[cfg(target_os="macos")] {use winit::raw_window_handle::{HasWindowHandle,RawWindowHandle};app.rack_parent=match window.window_handle().map(|h|h.as_raw()){Ok(RawWindowHandle::AppKit(h))=>h.ns_view.as_ptr() as isize,_=>0};}
    #[cfg(not(any(windows,target_os="macos")))] let _=(app,window);
}

// Focus/position/monitor notifications need no hit testing or rasterization.
fn needs_layout(event:&WindowEvent,drag:bool)->bool {
    matches!(event,WindowEvent::RedrawRequested|WindowEvent::MouseInput{..}|WindowEvent::MouseWheel{..}|WindowEvent::KeyboardInput{..}|WindowEvent::DroppedFile(_)|WindowEvent::HoveredFile(_)|WindowEvent::HoveredFileCancelled|WindowEvent::ModifiersChanged(_))
        ||(drag&&matches!(event,WindowEvent::Focused(false)))
}
#[cfg(test)] mod monitor_tests {
    use super::*;
    use crate::{knobs::KnobId, mixer::{self as mx, MHit}};

    fn hit(app: &App, action: Action) -> os_ui::Rect {
        app.hits.iter().rev().find(|h| h.action == action).expect("visible control").rect
    }

    fn gesture(scale: u32, fader: bool, playing: bool) -> (App, Canvas, os_ui::Rect) {
        crate::transport::headless();
        let mut app = App::new(None);
        app.state.startup_layout_pending = false;
        *app.state.project = crate::app::test_project();
        app.state.project.mixer = (0..127).map(os_model::MixerTrack::new).collect();
        app.state.z = vec![Win::Mixer];
        app.state.vintage_2005 = false;
        app.state.show_browser = false;
        app.state.native_detached = vec![Win::Mixer];
        app.state.native_view = Some(Win::Mixer);
        app.state.native_input = Some(Win::Mixer);
        mx::set_regular_layout(&mut app.state, mx::TRADITIONAL + mx::ULTRA_COMPACT_LAYOUT);
        mx::select(&mut app.state, 3, false);
        if playing { app.transport.pretend_at(384., true); }
        let mut canvas = Canvas::new(1920 * scale, 1020 * scale, scale as f32).unwrap();
        app.paint(&mut canvas, None);
        let route = hit(&app, Action::Mix(MHit::Route(42)));
        app.mouse_move(route.cx(), route.cy());
        app.mouse_down_right();
        app.mouse_up();
        let action = app.state.playlist.popup.as_ref().unwrap().items.iter()
            .find(|i| i.label == "Sidechain to this track").expect("normal routing menu").cmd.clone();
        crate::playlist::run(&mut app, action);
        assert_eq!(mx::send(&app.state, 3, 42), Some(0.));
        if fader { mx::select(&mut app.state, 42, false); }
        app.paint(&mut canvas, None);
        let area = hit(&app, if fader { Action::Fader(42) } else { Action::Knob(KnobId::Send(3, 42)) });
        app.mouse_move(area.cx(), area.cy());
        app.mouse_down();
        assert!(mixer_control(&app));
        app.paint(&mut canvas, None);
        let _ = app.take_damage();
        (app, canvas, area)
    }

    fn pixels(canvas: &Canvas, area: os_ui::Rect) -> Vec<u8> {
        let stride = canvas.pixmap.width() as usize;
        let (x, y, w, h) = canvas.device_rect(area);
        (y..y+h).flat_map(|row| canvas.pixmap.data()[4*(row*stride+x)..4*(row*stride+x+w)].iter().copied()).collect()
    }

    #[test]
    fn detached_send_and_fader_show_latest_motion_during_playback() {
        for fader in [false, true] {
            let (mut app, mut canvas, area) = gesture(1, fader, true);
            let mut mouse = app.mouse;
            let before = pixels(&canvas, area.outset(3.));
            let mut pending = None;
            let dy = if fader {40.} else {-40.};
            PointerMotion::queue(&mut pending, (mouse.0, mouse.1 + dy / 2.));
            PointerMotion::queue(&mut pending, (mouse.0, mouse.1 + dy));
            let previous = MixerView::capture(&mut app, false);
            let damage = mixer_frame(&mut app, &mut canvas, previous, &mut mouse, None, pending);
            assert!(damage.is_none(), "must draw live playback meters");
            let presented = pixels(&canvas, area.outset(3.));
            assert_ne!(before, presented, "first frame should show the new value");
            app.paint(&mut canvas, None);
            assert_eq!(presented, pixels(&canvas, area.outset(3.)), "the next redraw must not catch up");
            app.mouse_up();
            assert!(app.drag.is_none());
        }
    }

    #[test]
    fn detached_relative_send_preserves_turns_and_release() {
        let (mut app, mut canvas, _) = gesture(1, false, false);
        let mut mouse = app.mouse;
        let mut held = RelativeKnob {anchor: mouse, raw: false, turning_points: Vec::new()};
        let mut pending = None;
        held.queue(mouse, &mut pending, 1000.);
        held.queue(mouse, &mut pending, -10.);
        let previous = MixerView::capture(&mut app, false);
        mixer_frame(&mut app, &mut canvas, previous, &mut mouse, Some(&mut held), pending.take());
        let first = mx::send(&app.state, 3, 42).unwrap();
        assert!(first > 0. && first < 1., "reversed at zero");
        held.queue(mouse, &mut pending, -1000.);
        held.queue(mouse, &mut pending, 10.);
        consume_motion(&mut app, &mut mouse, Some(&mut held), pending.unwrap());
        app.mouse_up_at(Some(held.anchor));
        let last = mx::send(&app.state, 3, 42).unwrap();
        assert!(last > first && last < 1., "reversed at one before mouse-up");
        assert_eq!(app.mouse, held.anchor);
        assert!(app.drag.is_none());
    }

    fn advance_meters(app: &mut App, step: i32) {
        let meters = &mut app.state.mixer.meters;
        meters.resize(127, Default::default());
        for n in [0, 3, 10, 42] {
            let db = -35. + ((step + n as i32) % 30) as f32;
            meters[n].db = [db, db - 5.];
            meters[n].hold = [db + 4., db - 2.];
            meters[n].maximum = db + 4.;
        }
    }

    #[test]
    fn live_mixer_falls_back_when_automation_or_layout_changes() {
        let (mut app, mut canvas, _) = gesture(1, true, true);
        app.state.cables.borrow_mut().animate(false);
        app.paint(&mut canvas, None);
        let old = MixerView::capture(&mut app, true).ultra.unwrap();
        assert!(old.matches(&app));
        app.state.params.capture_armed = true;
        assert!(!old.matches(&app));
        app.state.params.capture_armed = false;
        app.state.params.playback.insert(os_model::target::Target::MixerVolume(3), 0.1);
        assert!(!old.matches(&app));
        app.state.params.playback.clear();
        app.state.mixer.all_fx_bypassed = true;
        assert!(!old.matches(&app));
        app.state.mixer.all_fx_bypassed = false;
        app.state.mixer_scroll += 8.;
        assert!(!old.matches(&app));
    }

    #[test]
    fn moving_meters_match_full_frame_at_one_and_two_x() {
        for (scale, animate) in [(1, false), (1, true), (2, false), (2, true)] {
            for fader in [false, true] {
                let (mut app, mut canvas, _) = gesture(scale, fader, true);
                app.state.cables.borrow_mut().animate(animate);
                app.paint(&mut canvas, None);
                let mut mouse = app.mouse;
                let mut buf = vec![0; (canvas.pixmap.width() * canvas.pixmap.height()) as usize];
                canvas.copy_to_xrgb(&mut buf);
                let mut reference = vec![0; buf.len()];
                for step in 1..=3 {
                    let _ = app.take_damage();
                    let previous = MixerView::capture(&mut app, true);
                    assert!(previous.ultra.is_some(), "plain playback");
                    app.state.cables.borrow_mut().advance(0.016);
                    advance_meters(&mut app, step);
                    let mut pending = None;
                    let dy = if fader {8.} else {-8.};
                    if step != 3 { PointerMotion::queue(&mut pending, (mouse.0, mouse.1 + dy)); }
                    let region = mixer_frame(&mut app, &mut canvas, previous, &mut mouse, None, pending);
                    if let Some(rects) = region {
                        assert!(!copy_damage(&canvas, &mut buf, &rects).is_empty());
                    } else {
                        assert!(!fader && step == 1, "full redraw only for a sidechain crossing zero");
                        canvas.copy_to_xrgb(&mut buf);
                    }
                    app.paint(&mut canvas, None);
                    canvas.copy_to_xrgb(&mut reference);
                    if let Some(index) = reference.iter().zip(&buf).position(|(a,b)| a != b) {
                        let width = canvas.pixmap.width() as usize;
                        panic!("scale={scale} animate={animate} fader={fader} step={step} first difference at ({}, {})", index%width, index/width);
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "busy two-window timing replay without a physical display or audio device"]
    fn replay_mixer_with_playing_playlist() {
        for scale in [1, 2] {
            for fader in [false, true] {
                let (mut app, mut mixer, hit) = gesture(scale, fader, true);
                app.state.z = vec![Win::Playlist, Win::Mixer];
                app.state.song_mode = true;
                app.state.project.patterns = (1..=128).map(|number| os_model::Pattern {
                    number,
                    notes: (0..256).map(|i| os_model::Note {
                        key: 36 + (i % 36) as u16, length: 12,
                        ..os_model::Note::step((i % 5) as u16, (i % 32) * 12)
                    }).collect(),
                    ..Default::default()
                }).collect();
                crate::playlist::arr_mut(&mut app.state).clips = (0..2048).map(|i| {
                    os_model::Clip::new((i / 32) * 384, 384, (i % 32) as u16,
                        os_model::ClipSource::Pattern(1 + (i % 128) as u16))
                }).collect();
                let mut mouse = app.mouse;
                let mut view = MixerView::capture(&mut app, false);
                let mut windows = Windows::default();
                app.state.native_view = None;
                app.mouse = (-1., -1.);
                let mut main = Canvas::new(1920 * scale, 1080 * scale, scale as f32).unwrap();
                let mut main_buf = vec![0; (main.pixmap.width() * main.pixmap.height()) as usize];
                let mut mixer_buf = vec![0; (mixer.pixmap.width() * mixer.pixmap.height()) as usize];
                app.paint(&mut main, None);
                let mut times = Vec::new();
                let mut partial = 0;
                let mut main_full = 0;
                for i in 0..68 {
                    app.transport.pretend_at(5. + i as f64 * 3., true);
                    let mut motion = None;
                    for k in 0..16 {
                        let y = hit.cy() - (i as f32 + k as f32 / 16.) * 0.9;
                        PointerMotion::queue(&mut motion, (hit.cx(), y));
                    }
                    let start = Instant::now();
                    app.tick();
                    windows.save_main(&mut app);
                    let damage = mixer_frame(&mut app, &mut mixer, view, &mut mouse, None, motion);
                    if let Some(rects) = damage {
                        copy_damage(&mixer, std::hint::black_box(&mut mixer_buf), &rects);
                        partial += 1;
                    } else { mixer.copy_to_xrgb(std::hint::black_box(&mut mixer_buf)); }
                    view = MixerView::capture(&mut app, true);
                    windows.mixer_changed = true;
                    assert!(windows.restore_main(&mut app));
                    if let Some(damage) = app.take_damage() {
                        app.paint_region(&mut main, damage.as_deref());
                        if let Some(rects) = damage {
                            copy_damage(&main, std::hint::black_box(&mut main_buf), &rects);
                        } else {
                            main.copy_to_xrgb(std::hint::black_box(&mut main_buf));
                            main_full += 1;
                        }
                    }
                    if i >= 4 { times.push(start.elapsed().as_micros()); }
                }
                times.sort_unstable();
                eprintln!("busy scale={scale} fader={fader} partial={partial} main_full={main_full} median={}us p95={}us", times[32], times[60]);
                app.transport.shutdown();
            }
        }
    }

    #[test]
    #[ignore = "timing replay, run with --ignored --nocapture on a quiet machine"]
    fn replay_mixer_frames() {
        for scale in [1, 2] {
            for fader in [false, true] {
                for legacy in [true, false] {
                    let (mut app, mut canvas, _) = gesture(scale, fader, true);
                    app.state.cables.borrow_mut().animate(false);
                    app.paint(&mut canvas, None);
                    let mut buf = vec![0; (canvas.pixmap.width() * canvas.pixmap.height()) as usize];
                    canvas.copy_to_xrgb(&mut buf);
                    let mut mouse = app.mouse;
                    let start_y = mouse.1;
                    let mut times = Vec::new();
                    let mut partial = 0;
                    for i in 1..=42 {
                        let _ = app.take_damage();
                        let mut pending = None;
                        let dy = i as f32 * if fader { 1.25 } else { -1.25 };
                        PointerMotion::queue(&mut pending, (mouse.0, start_y + dy));
                        let start = Instant::now();
                        let mut region = None;
                        if legacy {
                            advance_meters(&mut app, i);
                            app.paint(&mut canvas, None); // prepare_drag
                            app.paint(&mut canvas, None); // event
                            app.apply_pointer_motion(pending.unwrap());
                            if fader && let Some(damage) = app.take_damage() {
                                app.paint_region(&mut canvas, damage.as_deref());
                            }
                        } else {
                            let previous = MixerView::capture(&mut app, true);
                            advance_meters(&mut app, i);
                            region = mixer_frame(&mut app, &mut canvas, previous, &mut mouse, None, pending);
                        }
                        if let Some(rects) = region {
                            copy_damage(&canvas, std::hint::black_box(&mut buf), &rects);
                            partial += 1;
                        } else {
                            canvas.copy_to_xrgb(std::hint::black_box(&mut buf));
                        }
                        times.push(start.elapsed().as_micros());
                    }
                    times.sort_unstable();
                    eprintln!("detached scale={scale} fader={fader} legacy={legacy} partial={partial} median={}us p95={}us", times[21], times[39]);
                }
            }
        }
    }
    #[test] fn detached_frame_uses_platform_units() {
        let frame=MainWin{pos:(-1500,80),size:(1100,700),max:true};
        for scale in [1.,1.25,2.] {
            let k=if cfg!(target_os="macos"){scale}else{1.};
            assert_eq!(frame_position(frame).to_physical::<i32>(scale),PhysicalPosition::new((-1500.*k) as i32,(80.*k) as i32));
            assert_eq!(frame_size(frame).to_physical::<u32>(scale),PhysicalSize::new((1100.*k) as u32,(700.*k) as u32));
        }
    }
    #[test] fn monitor_switch_notifications_do_not_paint() {
        for _ in 0..1000 {
            assert!(!needs_layout(&WindowEvent::Focused(true),false));
            assert!(!needs_layout(&WindowEvent::Focused(false),false));
            assert!(!needs_layout(&WindowEvent::Moved(PhysicalPosition::new(2000,100)),false));
        }
        assert!(needs_layout(&WindowEvent::RedrawRequested,false));
        assert!(needs_layout(&WindowEvent::Focused(false),true),"finish an active drag in its own view");
    }
}
