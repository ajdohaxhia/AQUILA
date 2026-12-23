// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Patch's native map and inspector; one ordinary mixer slot owns the graph.
pub mod core;
mod factory;
mod view;
pub const RACK_VISIBILITY: &str = "visible_ml-patch-effect-rack";
pub const FACTORY_VISIBILITY: &str = "visible_ml-patch-factory";
use crate::{
    app::{Action, App, State, Ui},
    dialog::{Body, DHit, Modal},
    plugins,
};
use core::{Edge, Graph};
use os_ui::{Color, Font, Rect};
use std::sync::{Arc, Mutex};
use winit::keyboard::{Key, NamedKey};
pub const VISIBILITY: &str = "visible_ml-patch";
pub fn restore(app: &mut App, key: usize, bytes: &[u8]) -> Option<Result<(), String>> {
    let g = graph(app, key)?;
    core::set_catalog(&app.plugins.effects);
    let linked=crate::plugin_modulation::base::snapshot(&app.state,key);
    let result = (|| {
        let mut g = g.lock().map_err(|_| "Patch is unavailable")?;
        let old = g.snapshot()?;
        g.replace(Graph::from_bytes(bytes)?)?;
        let bases:Vec<_>=linked.iter().filter_map(|(index,_)|g.doc.macros.get(usize::from(*index)).map(|m|(*index,m.value))).collect();
        Ok((old,bases))
    })();
    Some(match result {
        Ok((old,bases)) => {
            record(app, key, old);
            crate::plugin_modulation::base::restore(&mut app.state,key,&bases);
            Ok(())
        }
        Err(e) => Err(e),
    })
}
pub fn sync(app: &mut App) {
    let Some(index) = app.plugins.effect_index(core::NAME) else {
        return;
    };
    let todo: Vec<_> = app
        .state
        .project
        .mixer
        .iter()
        .flat_map(|m| {
            m.slots.iter().enumerate().filter_map(move |(k, s)| {
                s.as_ref()
                    .filter(|s| s.name == core::NAME)
                    .map(|s| (m.index, k as u8, s))
            })
        })
        .filter(|(t, k, _)| {
            !app.plugins.hosted.contains_key(&plugins::fx_key(*t, *k))
                && !app.fx_failed.contains(&plugins::fx_key(*t, *k))
        })
        .map(|(t, k, s)| (t, k, s.state.clone()))
        .collect();
    let mut added = false;
    for (t, k, state) in todo {
        match app.plugins.create_effect(
            t,
            k,
            index,
            (!state.is_empty()).then_some(state.as_slice()),
        ) {
            Ok(_) => added = true,
            Err(e) => {
                app.fx_failed.push(plugins::fx_key(t, k));
                app.state.message = Some(e);
            }
        }
    }
    if added {
        app.transport.set_effects(app.plugins.effects());
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Close,
    Play,
    Add,
    Choose(usize),
    PickEffect(usize),
    DockMacros(bool),
    ListPage(i8),
    Select(u32),
    Out(u32),
    In(u32, bool),
    Cable(usize),
    Disconnect,
    CableGain(i8),
    CableMute,
    CableChannels(core::Channels),
    CableInvert,
    Factory,
    PreviewFactory(usize),
    ApplyFactory(usize),
    Pan,
    Grab(Control),
    Remove,
    Bypass,
    Gain(i8),
    Open,
    ParamPage(i8),
    Map(u8),
    Save,
    Load,
    Zoom(i8),
    Arrange,
    Undo,
    Redo,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Master(usize),
    Macro(u8),
    Parameter(u32),
}
impl Control {
    fn value(self, g: &Graph, node: u32) -> Option<f64> {
        match self {
            Self::Master(i) => g.doc.mix.get(i).copied(),
            Self::Macro(i) => g.doc.macros.get(i as usize).map(|m| m.value),
            Self::Parameter(id) => g.plugin(node)?.lock().ok()?.param_value(id),
        }
    }
    fn set(self, g: &mut Graph, node: u32, value: f64) {
        match self {
            Self::Master(i) => {
                if let Some(v) = g.doc.mix.get_mut(i) {
                    *v = value;
                }
            }
            Self::Macro(i) => {
                g.set_macro(i as usize, value);
            }
            Self::Parameter(id) => {
                if let Some(p) = g.plugin(node) {
                    if let Ok(mut p) = p.lock() {
                        p.set_param(id, value);
                    }
                }
            }
        }
    }
}
pub struct Form {
    pub key: usize,
    pub graph: Arc<Mutex<Graph>>,
    pub selected: u32,
    pub wire: Option<u32>,
    pub add: bool,
    bank: bool,
    macros_open: bool,
    drop_cable: Option<usize>,
    playing: bool,
    factory_choice: usize,
    cable: Option<usize>,
    pan: (f32, f32),
    picking: Option<(usize, (f32, f32))>,
    drop_at: Option<(f32, f32)>,
    panning: Option<((f32, f32), (f32, f32))>,
    control: Option<(Control, (f32, f32), f64)>,
    pub query: String,
    pub first: usize,
    choices: Vec<(usize, String)>,
    pub page: usize,
    pub param: Option<u32>,
    parameter_cache: std::cell::RefCell<Option<view::ParameterPage>>,
    last_select: Option<(u32, (f32, f32), std::time::Instant)>,
    pub zoom: f32,
    drag: Option<(u32, f32, f32, f32, f32)>,
    before: Option<core::Document>,
    pub mouse: (f32, f32),
    pub error: Option<String>,
    #[cfg(plugin_windows)]
    editor: Option<ChildEditor>,
}
#[cfg(plugin_windows)]
struct ChildEditor {
    graph: Arc<Mutex<Graph>>,
    id: u32,
    plugin: os_host::SharedPlugin,
    window: crate::plugin_window::FrameWindow,
    link: Option<os_hostlink::Link>,
    before: core::Document,
    info: crate::plugin_window::ChannelInfo,
    pending_resize: Option<(u32, u32)>,
}
#[cfg(plugin_windows)]
impl Drop for ChildEditor {
    fn drop(&mut self) {
        let _ = plugins::editor_action(&self.plugin, os_host::EditorAction::Close);
        if let Ok(mut g) = self.graph.lock() {
            if g.plugin(self.id)
                .is_some_and(|p| Arc::ptr_eq(&p, &self.plugin))
                && g.snapshot().is_ok_and(|d| d != self.before)
            {
                g.edits
                    .push(serde_json::json!({"plugin":{"patch":self.before}}).to_string());
            }
        }
    }
}
pub fn graph(app: &App, key: usize) -> Option<Arc<Mutex<Graph>>> {
    app.plugins
        .hosted
        .get(&key)?
        .plugin
        .lock()
        .ok()?
        .host_extension()?
        .downcast::<Mutex<Graph>>()
        .ok()
}
pub fn open(app: &mut App, key: usize) -> bool {
    let Some(g) = graph(app, key) else {
        return false;
    };
    core::set_catalog(&app.plugins.effects);
    let choices = app
        .plugins
        .effects
        .iter()
        .enumerate()
        .filter(|(_, a)| a.desc.id != core::ID && !plugins::legacy_only_effect(&a.desc))
        .map(|(i, a)| {
            (
                i,
                if crate::project_plugins::is_builtin(&a.desc) {
                    a.desc.name.clone()
                } else {
                    format!("{} ({})", a.desc.name, plugins::format_name(a.desc.format))
                },
            )
        })
        .collect();
    app.state.dialogs.push(Modal::new(Body::Patch(Form {
        key,
        graph: g,
        selected: 0,
        wire: None,
        add: false,
        bank: false,
        macros_open: false,
        drop_cable: None,
        playing: app.transport.playing(),
        factory_choice: 0,
        cable: None,
        pan: (0., 0.),
        panning: None,
        picking: None,
        drop_at: None,
        control: None,
        query: String::new(),
        first: 0,
        choices,
        page: 0,
        param: None,
        parameter_cache: Default::default(),
        last_select: None,
        zoom: view::initial_zoom(app.state.screen.0),
        drag: None,
        before: None,
        mouse: app.mouse,
        error: None,
        #[cfg(plugin_windows)]
        editor: None,
    })));
    app.invalidate();
    true
}
fn form(s: &State) -> Option<&Form> {
    match &s.dialogs.last()?.body {
        Body::Patch(f) => Some(f),
        _ => None,
    }
}
fn form_mut(s: &mut State) -> Option<&mut Form> {
    match &mut s.dialogs.last_mut()?.body {
        Body::Patch(f) => Some(f),
        _ => None,
    }
}
fn record(app: &mut App, key: usize, old: core::Document) {
    app.params_tick();
    app.record_plugin_state_edit(
        key,
        &serde_json::json!({"plugin":{"patch":old}}).to_string(),
    );
    app.state.piano.dirty = true;
}
pub fn command(app: &mut App, c: Command) {
    let Some(f) = form(&app.state) else {
        return;
    };
    let (key, g, id) = (f.key, f.graph.clone(), f.selected);
    if matches!(c, Command::Undo | Command::Redo | Command::Load) {
        if let Some(f) = form_mut(&mut app.state) {
            f.cable = None;
            f.wire = None;
            f.control = None;
            f.before = None;
            f.drag = None;
        }
    }
    if matches!(c, Command::Close) {
        app.state.dialogs.pop();
        app.invalidate();
        return;
    }
    if matches!(
        c,
        Command::Save | Command::Load | Command::Undo | Command::Redo
    ) {
        #[cfg(plugin_windows)]
        if let Some(f) = form_mut(&mut app.state) {
            f.editor = None;
        }
        app.params_tick();
    }
    if matches!(c, Command::Save | Command::Load) {
        let cmd = if c == Command::Save {
            crate::presets::PCmd::SaveAs(key)
        } else {
            crate::presets::PCmd::Import(key)
        };
        app.state.message = crate::presets::run(app, cmd);
        return;
    }
    if matches!(c, Command::Undo | Command::Redo) {
        if c == Command::Undo {
            crate::history::undo(&mut app.state);
        } else {
            crate::history::redo(&mut app.state);
        }
        app.plugin_tick();
        app.invalidate();
        return;
    }
    if c == Command::Play {
        app.act(if app.transport.playing() {
            Action::Stop
        } else {
            Action::Play
        });
        return;
    }
    if let Command::Select(n) = c {
        let now = std::time::Instant::now();
        let mut double = false;
        if let Some(f) = form_mut(&mut app.state) {
            double = n > 1
                && f.last_select.is_some_and(|(id, pos, at)| {
                    id == n
                        && now.duration_since(at).as_millis() < 400
                        && (pos.0 - f.mouse.0).hypot(pos.1 - f.mouse.1) < 4.
                });
            f.last_select = Some((n, f.mouse, now));
            if double {
                f.drag = None;
                f.before = None;
            }
        }
        if double {
            open_child(app);
            return;
        }
    }
    if c == Command::Open {
        open_child(app);
        return;
    }
    #[cfg(plugin_windows)]
    if matches!(
        c,
        Command::Select(_)
            | Command::Choose(_)
            | Command::In(..)
            | Command::ApplyFactory(_)
            | Command::Grab(_)
            | Command::Disconnect
            | Command::Cable(_)
            | Command::Remove
            | Command::Bypass
            | Command::Gain(_)
            | Command::Map(_)
            | Command::Arrange
    ) {
        if let Some(f) = form_mut(&mut app.state) {
            f.editor = None;
        }
        app.params_tick();
    }
    if matches!(c, Command::Bypass | Command::Gain(_)) {
        let changed = (|| {
            let mut g = g.lock().ok()?;
            let old = g.snapshot().ok()?;
            let n = g.doc.nodes.iter_mut().find(|n| n.id == id)?;
            match c {
                Command::Bypass => n.bypass = !n.bypass,
                Command::Gain(d) => n.gain = (n.gain + d as f32 * 0.05).clamp(0., 2.),
                _ => {}
            }
            Some(old)
        })();
        if let Some(old) = changed {
            record(app, key, old);
        }
        app.invalidate();
        return;
    }
    let effects = app.state.session.plugins.effects.clone();
    if let Command::ApplyFactory(index) = c {
        let rate = g.lock().map(|g| g.rate).unwrap_or(48000);
        let result = factory::document(index, &app.plugins.effects, rate).and_then(|next| {
            let mut graph = g.lock().map_err(|_| "Patch unavailable")?;
            let old = graph.snapshot()?;
            graph.replace(next)?;
            Ok(old)
        });
        let zoom = view::initial_zoom(app.state.screen.0);
        if let Some(f) = form_mut(&mut app.state) {
            match result {
                Ok(old) => {
                    f.selected = 2;
                    f.macros_open = false;
                    f.param = None;
                    f.page = 0;
                    f.cable = None;
                    f.wire = None;
                    f.bank = false;
                    f.add = false;
                    f.zoom = zoom;
                    f.pan = (0., 0.);
                    f.error = None;
                    record(app, key, old);
                }
                Err(e) => f.error = Some(e),
            }
        }
        app.invalidate();
        return;
    }
    if matches!(
        c,
        Command::CableGain(_)
            | Command::CableMute
            | Command::CableInvert
            | Command::CableChannels(_)
    ) {
        let Some(index) = form(&app.state).and_then(|f| f.cable) else {
            return;
        };
        let edit = (|| {
            let mut graph = g.lock().ok()?;
            let mut edge = *graph.doc.edges.get(index)?;
            let old = graph.snapshot().ok()?;
            match c {
                Command::CableGain(d) => edge.db = (edge.db + d).clamp(-60, 6),
                Command::CableMute => edge.muted = !edge.muted,
                Command::CableChannels(ch) => edge.channels = ch,
                Command::CableInvert => edge.inverted = !edge.inverted,
                _ => return None,
            }
            if edge == graph.doc.edges[index] {
                return None;
            }
            graph.mix_edge(index, edge);
            Some(old)
        })();
        if let Some(old) = edit {
            record(app, key, old);
        }
        app.invalidate();
        return;
    }
    let canvas = view::canvas_rect(app.state.dialogs.last().unwrap().rect.get());
    let Some(f) = form_mut(&mut app.state) else {
        return;
    };
    f.error = None;
    match c {
        Command::Factory => {
            f.bank = !f.bank;
            f.add = false;
            f.cable = None;
            f.wire = None;
        }
        Command::PreviewFactory(index) => f.factory_choice = index,
        Command::Cable(index) => {
            f.macros_open = false;
            f.cable = Some(index);
            f.add = false;
            f.bank = false;
            f.wire = None;
        }
        Command::DockMacros(on) => f.macros_open = on,
        Command::PickEffect(index) => {
            f.picking = Some((index, f.mouse));
        }
        Command::Pan => f.panning = Some((f.mouse, f.pan)),
        Command::Grab(control) => {
            if let Ok(graph) = g.lock() {
                if let Some(value) = control.value(&graph, id) {
                    if let Control::Parameter(p) = control {
                        f.param = Some(p);
                    }
                    f.before = graph.snapshot().ok();
                    if f.before.is_some() {
                        f.control = Some((control, f.mouse, value));
                    }
                }
            }
        }
        Command::Add => {
            f.bank = false;
            f.cable = None;
            f.wire = None;
            f.add = !f.add;
            f.query.clear();
            f.first = 0;
        }
        Command::ListPage(d) => f.first = f.first.saturating_add_signed(d as isize * 10),
        Command::Select(n) => {
            f.macros_open = false;
            f.bank = false;
            f.add = false;
            f.cable = None;
            f.selected = n;
            f.page = 0;
            f.param = None;
            if n > 1 {
                if let Ok(g) = g.lock() {
                    if let Some(node) = g.doc.nodes.iter().find(|x| x.id == n) {
                        f.drag = Some((n, f.mouse.0, f.mouse.1, node.x, node.y));
                        f.before = g.snapshot().ok();
                    }
                }
            }
        }
        Command::Out(n) => {
            f.wire = Some(n);
            f.cable = None;
        }
        Command::ParamPage(d) => f.page = f.page.saturating_add_signed(d as isize),
        Command::Zoom(d) => f.zoom = (f.zoom + d as f32 * 0.1).clamp(0.25, 1.5),
        _ => {
            let Ok(mut graph) = g.lock() else {
                return;
            };
            let old = match graph.snapshot() {
                Ok(v) => v,
                Err(e) => {
                    f.error = Some(e);
                    return;
                }
            };
            let mut next = old.clone();
            match c {
                Command::Choose(index) => {
                    let Some(a) = effects.get(index) else {
                        return;
                    };
                    if a.desc.id == core::ID || plugins::legacy_only_effect(&a.desc) {
                        return;
                    }
                    let n = next.next_id;
                    next.next_id += 1;
                    let dropped = f.drop_at.is_some();
                    let (x, y) = f.drop_at.take().unwrap_or((
                        190. + ((n - 2) % 3) as f32 * 180.,
                        65. + ((n - 2) / 3) as f32 * 95.,
                    ));
                    next.nodes.push(core::Node {
                        id: n,
                        uid: a.desc.uid(),
                        name: a.desc.name.clone(),
                        state: vec![],
                        x,
                        y,
                        bypass: false,
                        gain: 1.,
                    });
                    if let Some(i) = f.drop_cable.take().filter(|i| *i < next.edges.len()) {
                        let old = next.edges[i];
                        next.edges[i] = Edge::new(old.from, n, false);
                        next.edges.push(Edge { from: n, ..old });
                    } else if !dropped || next.nodes.len() == 1 {
                        // First effect replaces the initial through cable. Further effects are
                        // inserted after the selected node, preserving its outgoing branches.
                        let from = if next.nodes.iter().any(|node| node.id == id) {
                            id
                        } else {
                            0
                        };
                        let outgoing: Vec<_> = next
                            .edges
                            .iter()
                            .filter(|e| e.from == from && !e.key)
                            .copied()
                            .collect();
                        if outgoing.is_empty() {
                            next.edges.push(Edge::new(n, 1, false));
                        } else {
                            next.edges.retain(|e| e.from != from || e.key);
                            for mut e in outgoing {
                                e.from = n;
                                next.edges.push(e);
                            }
                        }
                        next.edges.push(Edge::new(from, n, false));
                    }
                    f.macros_open = false;
                    f.selected = n;
                    f.param = None;
                    f.page = 0;
                    f.bank = false;
                    f.cable = None;
                    f.add = false;
                }
                Command::In(to, key) => {
                    let Some(from) = f.wire.take() else {
                        return;
                    };
                    let e = Edge::new(from, to, key);
                    if next
                        .edges
                        .iter()
                        .any(|x| (x.from, x.to, x.key) == (from, to, key))
                    {
                        return;
                    }
                    next.edges.push(e);
                }
                Command::Disconnect => {
                    let Some(i) = f.cable.take() else { return };
                    if i >= next.edges.len() {
                        return;
                    }
                    next.edges.remove(i);
                }
                Command::Remove => {
                    if id < 2 {
                        return;
                    }
                    next.nodes.retain(|n| n.id != id);
                    next.edges.retain(|e| e.from != id && e.to != id);
                    for m in &mut next.macros {
                        if m.node == id {
                            m.node = 0;
                        }
                    }
                    f.selected = 0;
                }
                Command::Bypass => {
                    if let Some(n) = next.nodes.iter_mut().find(|n| n.id == id) {
                        n.bypass = !n.bypass;
                    }
                }
                Command::Gain(d) => {
                    if let Some(n) = next.nodes.iter_mut().find(|n| n.id == id) {
                        n.gain = (n.gain + d as f32 * 0.05).clamp(0., 2.);
                    }
                }
                Command::Map(m) => {
                    let Some(param) = f.param else {
                        f.error = Some("Select a parameter in the inspector first".into());
                        return;
                    };
                    let Some(p) = graph.plugin(id) else {
                        return;
                    };
                    let p = p.lock().unwrap();
                    let value = p.param_value(param).unwrap_or(0.5);
                    let name = (0..p.param_count())
                        .filter_map(|i| p.param_info(i))
                        .find(|p| p.id == param)
                        .map(|p| p.name)
                        .unwrap_or_else(|| format!("Macro {}", m + 1));
                    next.macros[m as usize] = core::Macro {
                        name,
                        node: id,
                        param,
                        value,
                        low: 0.,
                        high: 1.,
                    };
                }
                Command::Arrange => {
                    let bounds = next.arrange();
                    f.pan = (0., 0.);
                    f.zoom = ((canvas.w - 16.) / bounds.0)
                        .min((canvas.h - 16.) / bounds.1)
                        .clamp(0.25, 1.05);
                }
                _ => return,
            }
            // Compare against the current snapshot, so adding a cable does not
            // reload plugins whose editor has changed parameters since opening.
            for n in &old.nodes {
                if let Some(o) = graph.doc.nodes.iter_mut().find(|o| o.id == n.id) {
                    o.state = n.state.clone();
                }
            }
            match graph.replace(next) {
                Ok(()) => {
                    drop(graph);
                    record(app, key, old);
                }
                Err(e) => f.error = Some(e),
            }
        }
    }
    app.invalidate();
}
pub fn motion(app: &mut App, x: f32, y: f32) -> bool {
    let Some(f) = form_mut(&mut app.state) else {
        return false;
    };
    f.mouse = (x, y);
    if f.picking.is_some() {
        app.mouse = (x, y);
        app.invalidate();
        return true;
    }
    if let Some((control, start, value)) = f.control {
        let delta = ((x - start.0) + (start.1 - y)) as f64 / 170.;
        if let Ok(mut g) = f.graph.lock() {
            control.set(&mut g, f.selected, (value + delta).clamp(0., 1.));
        }
        app.mouse = (x, y);
        app.invalidate();
        return true;
    }
    if let Some((start, pan)) = f.panning {
        f.pan = (pan.0 + x - start.0, pan.1 + y - start.1);
        app.mouse = (x, y);
        app.invalidate();
        return true;
    }
    if let Some((id, x0, y0, nx, ny)) = f.drag {
        if let Ok(mut g) = f.graph.lock() {
            if let Some(n) = g.doc.nodes.iter_mut().find(|n| n.id == id) {
                n.x = (nx + (x - x0) / f.zoom).clamp(0., 8000.);
                n.y = (ny + (y - y0) / f.zoom).clamp(0., 5000.);
            }
        }
        app.mouse = (x, y);
        app.invalidate();
        return true;
    }
    if f.wire.is_some() {
        app.invalidate();
    }
    false
}
pub fn release(app: &mut App) -> bool {
    let canvas = app
        .state
        .dialogs
        .last()
        .map(|d| view::canvas_rect(d.rect.get()));
    let Some(f) = form_mut(&mut app.state) else {
        return false;
    };
    if let Some((index, start)) = f.picking.take() {
        let (x, y) = f.mouse;
        let click = (x - start.0).hypot(y - start.1) < 4.;
        if let Some(r) = canvas.filter(|r| !click && r.contains(x, y)) {
            f.drop_cable = f
                .graph
                .lock()
                .ok()
                .and_then(|g| view::wire_at(r, f, &g, (x, y)));
            f.drop_at = Some((
                ((x - r.x - f.pan.0) / f.zoom - 72.).clamp(0., 1800.),
                ((y - r.y - f.pan.1) / f.zoom - 34.).clamp(0., 1000.),
            ));
        }
        if click || f.drop_at.is_some() {
            command(app, Command::Choose(index));
        }
        app.invalidate();
        return true;
    }
    if f.panning.take().is_some() {
        return true;
    }
    if let Some((control, _, start)) = f.control.take() {
        let changed = f
            .graph
            .lock()
            .ok()
            .and_then(|g| control.value(&g, f.selected))
            .is_some_and(|v| (v - start).abs() > 0.00001);
        let key = f.key;
        if let Some(old) = f.before.take().filter(|_| changed) {
            record(app, key, old);
        }
        app.invalidate();
        return true;
    }
    let dragged = f.drag.take().is_some();
    let before = f.before.take();
    let key = f.key;
    if dragged {
        if let Some(old) = before {
            let changed = f.graph.lock().is_ok_and(|g| {
                g.doc
                    .nodes
                    .iter()
                    .zip(&old.nodes)
                    .any(|(n, o)| n.x != o.x || n.y != o.y)
            });
            if changed {
                record(app, key, old);
            }
        }
        app.invalidate();
        return true;
    }
    let target = app
        .hits
        .iter()
        .rev()
        .find(|h| h.rect.contains(app.mouse.0, app.mouse.1))
        .and_then(|h| {
            if let Action::Dlg(DHit::Patch(c @ Command::In(..))) = h.action {
                Some(c)
            } else {
                None
            }
        });
    if let Some(c) = target {
        command(app, c);
    }
    false
}
pub fn key(app: &mut App, k: &Key, ctrl: bool, alt: bool) {
    if ctrl && matches!(k,Key::Character(c) if c.eq_ignore_ascii_case("z")) {
        command(
            app,
            if app.shift {
                Command::Redo
            } else {
                Command::Undo
            },
        );
        return;
    }
    let Some(f) = form_mut(&mut app.state) else {
        return;
    };
    match k {
        Key::Named(NamedKey::Escape) => {
            if f.picking.take().is_some() {
                f.drop_at = None;
            } else if let Some((control, _, old)) = f.control.take() {
                if let Ok(mut g) = f.graph.lock() {
                    control.set(&mut g, f.selected, old);
                }
                f.before = None;
            } else if let Some((_, pan)) = f.panning.take() {
                f.pan = pan;
            } else if f.wire.take().is_some() || f.add || f.bank || f.cable.is_some() {
                f.bank = false;
                f.cable = None;
                f.add = false;
            } else if let Some(old) = f.before.take() {
                if let Ok(mut g) = f.graph.lock() {
                    for n in &mut g.doc.nodes {
                        if let Some(o) = old.nodes.iter().find(|o| o.id == n.id) {
                            n.x = o.x;
                            n.y = o.y;
                        }
                    }
                }
                f.drag = None;
            } else {
                command(app, Command::Close);
            }
        }
        Key::Named(NamedKey::Space) if !f.add => command(app, Command::Play),
        Key::Named(NamedKey::Delete) if !f.add => {
            let cmd = if f.cable.is_some() {
                Command::Disconnect
            } else {
                Command::Remove
            };
            command(app, cmd)
        }
        Key::Named(NamedKey::Backspace) if f.add => {
            f.query.pop();
            f.first = 0;
        }
        Key::Character(s) if f.add && !ctrl && !alt => {
            f.query.push_str(s);
            f.first = 0;
        }
        _ => {}
    }
    app.invalidate();
}
#[cfg(plugin_windows)]
fn open_child(app: &mut App) {
    let (owner, scale) = (app.plugins.owner, app.plugins.scale);
    let Some(f) = form_mut(&mut app.state) else {
        return;
    };
    f.editor = None;
    let Ok(g) = f.graph.lock() else {
        return;
    };
    let Some(p) = g.plugin(f.selected) else {
        return;
    };
    let Ok(before) = g.snapshot() else {
        return;
    };
    drop(g);
    let info = crate::plugin_window::ChannelInfo {
        named_midi: None,
        quick_sidechain: None, midi: None,
        name: p.lock().unwrap().desc().name.clone(),
        target: "ML Patch".into(),
        sidechain: None,
        enabled: true,
        volume: 1.,
        pan: 0.,
        pitch_cents: 0,
        range: 12,
        track: 0,
        max_track: 0,
        misc: None,
        icon: None,
    };
    let pos = crate::plugin_window::first_position(owner, scale, true);
    #[cfg(target_os = "linux")]
    let w = crate::plugin_window::new_frame(owner, info.clone(), (560., 437.), 1., pos, true);
    #[cfg(not(target_os = "linux"))]
    let w = crate::plugin_window::new_frame(owner, info.clone(), (560., 437.), scale, pos, true);
    match w.and_then(|w| {
        w.set_strip(false);
        let size = plugins::editor_action(
            &p,
            os_host::EditorAction::Open {
                parent: w.area(),
                scale: w.scale(),
            },
        )?;
        let link = crate::editor_host::fit_editor(&w, size, w.scale());
        if let Ok(plugin) = p.lock()
            && (crate::project_plugins::is_builtin(plugin.desc())
                || crate::master_assistant::is_bundled(plugin.desc()))
        {
            let meter = plugin.meter();
            drop(plugin);
            w.set_stock_style(meter, true);
        }
        w.raise();
        Ok((w, link))
    }) {
        Ok((window, link)) => {
            f.editor = Some(ChildEditor {
                graph: f.graph.clone(),
                id: f.selected,
                plugin: p,
                window,
                link,
                before,
                info,
                pending_resize: None,
            })
        }
        Err(e) => {
            f.error = Some(format!(
                "{e}. Use the parameter controls in this inspector."
            ))
        }
    }
}
#[cfg(not(plugin_windows))]
fn open_child(app: &mut App) {
    if let Some(f) = form_mut(&mut app.state) {
        f.error = Some("Use the parameter controls in this inspector on this platform.".into());
    }
}
pub fn tick(app: &mut App) {
    #[cfg(plugin_windows)]
    let owner = app.plugins.owner;
    let key = match form(&app.state) {
        Some(f) => f.key,
        None => return,
    };
    let current = graph(app, key);
    let playing = app.transport.playing();
    let Some(f) = form_mut(&mut app.state) else {
        return;
    };
    if f.playing != playing {
        f.playing = playing;
    }
    let Some(current) = current else {
        app.state.dialogs.pop();
        return;
    };
    if !Arc::ptr_eq(&current, &f.graph) {
        #[cfg(plugin_windows)]
        {
            f.editor = None;
        }
        f.graph = current;
    }
    #[cfg(plugin_windows)]
    {
        let mut close = false;
        if let Some(e) = &mut f.editor {
            if !f
                .graph
                .lock()
                .ok()
                .and_then(|g| g.plugin(e.id))
                .is_some_and(|p| Arc::ptr_eq(&p, &e.plugin))
            {
                close = true;
            }
            let k = e.window.scale();
            if e.link.is_none() && let Some(job) = e.plugin.try_lock().ok()
                .and_then(|mut p| plugins::prepare_editor_layout(&mut *p, e.pending_resize.take(), k)) {
                if let Some(layout) = job() {
                    e.window.set_resizable(layout.resizable.then_some((1., 1.)));
                    e.window.set_editor_size((layout.size.0 as f32 / k, layout.size.1 as f32 / k));
                }
            }
            if let Some(l) = &mut e.link {
                e.window.set_page(l.page());
                e.window.set_hint(l.hint());
                e.window.set_resizable(l.resizable().map(|(w, h)| (w as f32, h as f32)));
                if let Some((w, h)) = l.size() { e.window.set_editor_size((w as f32, h as f32)); }
            }
            e.window.refresh_stock_signal();
            for event in e.window.take_events() {
                match event {
                    crate::plugin_window::FrameEvent::Close => close = true,
                    crate::plugin_window::FrameEvent::ToggleOn => {
                        if let Ok(mut g) = f.graph.lock() {
                            if let Some(n) = g.doc.nodes.iter_mut().find(|n| n.id == e.id) {
                                n.bypass = !n.bypass;
                                e.info.enabled = !n.bypass;
                                e.window.set_info(e.info.clone());
                            }
                        }
                    }
                    crate::plugin_window::FrameEvent::Detach(on) => {
                        e.window.set_detached(owner, on)
                    }
                    crate::plugin_window::FrameEvent::Page(n) => {
                        if let Some(l) = &mut e.link {
                            l.set_page(n);
                        }
                    }
                    crate::plugin_window::FrameEvent::Resize(w, h) => {
                        if let Some(l) = &mut e.link {
                            l.set_size(w, h);
                        } else {
                            e.pending_resize = Some((w, h));
                            os_host::wake();
                        }
                    }
                    _ => {}
                }
            }
        }
        if close {
            f.editor = None;
        }
    }
}
pub use view::paint;

#[cfg(test)]
mod tests;
