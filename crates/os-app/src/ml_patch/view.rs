// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{
    Action, Color, Command, Control, DHit, Font, Form, Rect, Ui,
    core::{Edge, Graph, Macro},
    factory,
};

const INK: Color = Color::rgb(0x111314);
const WELL: Color = Color::rgb(0x191b1d);
const PANEL: Color = Color::rgb(0x222527);
const EDGE: Color = Color::rgb(0x383c3e);
const PAPER: Color = Color::rgb(0xf0f0df);
const DIM: Color = Color::rgb(0xb0c0bc);
const MINT: Color = Color::rgb(0x91deba);
const BLUE: Color = Color::rgb(0x8acde5);
const AMBER: Color = Color::rgb(0xf5b37d);
const LILAC: Color = Color::rgb(0xc8ace9);

// Copy only the display fields while holding the audio graph. Rendering a frame
// must never hold a child instance or its audio graph for the duration of a paint.
struct Module {
    id: u32,
    name: String,
    x: f32,
    y: f32,
    gain: f32,
    bypass: bool,
    missing: bool,
}
#[derive(Clone)]
struct Parameter {
    id: u32,
    name: String,
    value: f64,
    display: String,
}
pub(super) struct ParameterPage {
    owner: std::sync::Weak<std::sync::Mutex<dyn os_host::Plugin>>,
    ids: Vec<(u32, String)>,
    raw_count: usize,
    page: usize,
    controls: Vec<Parameter>,
}
struct Display {
    title: Option<String>,
    nodes: Vec<Module>,
    edges: Vec<Edge>,
    macros: Vec<Macro>,
    message: Option<String>,
    parameters: Vec<Parameter>,
    param_count: usize,
    mix: [f64; 3],
}
impl Display {
    fn read(graph: &Graph) -> Self {
        Self {
            title: graph.doc.title.clone(),
            nodes: graph
                .doc
                .nodes
                .iter()
                .map(|n| Module {
                    id: n.id,
                    name: n.name.clone(),
                    x: n.x,
                    y: n.y,
                    gain: n.gain,
                    bypass: n.bypass,
                    missing: graph.error(n.id).is_some(),
                })
                .collect(),
            edges: graph.doc.edges.clone(),
            macros: graph.doc.macros.clone(),
            message: graph.message.clone(),
            parameters: Vec::new(),
            param_count: 0,
            mix: graph.doc.mix,
        }
    }
}
fn shelf_width(w: f32) -> f32 {
    if crate::workspace_visibility::shown(super::RACK_VISIBILITY) {
        (w * 0.135).clamp(116., 176.)
    } else {
        0.
    }
}
pub(super) fn initial_zoom(screen: f32) -> f32 {
    let w = (screen - 24.).clamp(720., 1360.);
    ((w - shelf_width(w) - 54.) / 840.).clamp(0.35, 1.18)
}
fn font(size: u16) -> Font {
    Font::light(size, 0).natural()
}
fn txt(ui: &mut Ui, r: Rect, size: u32, color: Color, bold: bool, value: &str) {
    let f = font(size as _);
    ui.c.text_clip(
        if bold { f.bold() } else { f },
        r.x,
        r.y,
        r.w.max(0.),
        color,
        value,
    );
}
fn line(ui: &mut Ui, x: f32, y: f32, w: f32, color: Color) {
    ui.c.line(x, y, x + w, y, 1., color);
}
fn action(ui: &mut Ui, r: Rect, cmd: Command, hint: &str) -> bool {
    ui.hit(r, Action::Dlg(DHit::Patch(cmd)), hint.to_owned())
}
fn key(ui: &mut Ui, r: Rect, title: &str, cmd: Command, hot_color: Option<Color>) {
    let hot = action(ui, r, cmd, title);
    if ui.c.fl_aero {
        let tint = hot_color.unwrap_or(if hot { os_ui::aero::SKY } else { os_ui::aero::ICE });
        os_ui::aero::glass(ui.c, r, tint, 5.);
        ui.c.text_center(font(12).bold(), r, os_theme::fl_aero::INK, title);
        return;
    }
    let base = hot_color.unwrap_or(PANEL);
    let face = if hot { base.mix(PAPER, 0.12) } else { base };
    ui.c.fill_rrect(r, 5., face);
    ui.c.stroke_rrect(r.inset(0.5), 4.5, 1., hot_color.unwrap_or(EDGE));
    ui.c.text_center(
        font(12).bold(),
        r,
        if hot_color.is_some() { INK } else { PAPER },
        title,
    );
}
fn tag(ui: &mut Ui, x: f32, y: f32, w: f32, s: &str, col: Color) {
    txt(ui, Rect::new(x, y, w, 14.), 10, col, true, s);
}
fn family(name: &str) -> (&'static str, Color) {
    let s = name.to_ascii_lowercase();
    if ["dist", "clip", "crush", "amp"]
        .iter()
        .any(|k| s.contains(k))
    {
        ("DRIVE", AMBER)
    } else if ["reverb", "hall", "space"].iter().any(|k| s.contains(k)) {
        ("SPACE", Color::rgb(0xd69bb7))
    } else if ["chorus", "phase", "shaper"].iter().any(|k| s.contains(k)) {
        ("MOTION", LILAC)
    } else if s.contains("delay") {
        ("ECHO", BLUE)
    } else if ["pitch", "frequency shift"].iter().any(|k| s.contains(k)) {
        ("PITCH", MINT)
    } else if ["filter", "eq", "tape"].iter().any(|k| s.contains(k)) {
        ("TONE", Color::rgb(0xc8ca86))
    } else if ["press", "limiter", "transient", "ott"]
        .iter()
        .any(|k| s.contains(k))
    {
        ("DYNAMICS", Color::rgb(0xe4c583))
    } else {
        ("UTILITY", MINT)
    }
}
fn color(name: &str) -> Color {
    family(name).1
}
fn name(d: &Display, id: u32) -> &str {
    match id {
        0 => "Input",
        1 => "Output",
        _ => d
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map_or("Effect", |n| &n.name),
    }
}
fn card(map: Rect, f: &Form, d: &Display, id: u32) -> Rect {
    let (x, y, w) = match id {
        0 => (16., 145., 108.),
        1 => (
            d.nodes.iter().map(|n| n.x + 190.).fold(704., f32::max),
            145.,
            110.,
        ),
        _ => d
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map_or((0., 0., 145.), |n| (n.x, n.y, 145.)),
    };
    Rect::new(
        map.x + x * f.zoom + f.pan.0,
        map.y + y * f.zoom + f.pan.1,
        w * f.zoom,
        68. * f.zoom,
    )
}
fn port_pos(r: Rect, output: bool, key_in: bool) -> (f32, f32) {
    (
        if output { r.right() } else { r.x },
        r.y + r.h * if key_in { 0.80 } else { 0.50 },
    )
}
fn curve(a: (f32, f32), b: (f32, f32)) -> [(f32, f32); 25] {
    let reach = ((a.0 - b.0).abs() * 0.43).clamp(28., 175.);
    std::array::from_fn(|i| {
        let t = i as f32 / 24.;
        let u = 1. - t;
        (
            u.powi(3) * a.0
                + 3. * u * u * t * (a.0 + reach)
                + 3. * u * t * t * (b.0 - reach)
                + t.powi(3) * b.0,
            (u * u * (1. + 2. * t)) * a.1 + (t * t * (3. - 2. * t)) * b.1,
        )
    })
}
fn nearest_wire(map: Rect, f: &Form, d: &Display, pos: (f32, f32)) -> Option<usize> {
    let mut best = 10.;
    let mut target = None;
    for (i, e) in d.edges.iter().enumerate() {
        let a = port_pos(card(map, f, d, e.from), true, false);
        let b = port_pos(card(map, f, d, e.to), false, e.key);
        for segment in curve(a, b).windows(2) {
            let (x, y) = segment[0];
            let dx = segment[1].0 - x;
            let dy = segment[1].1 - y;
            let t = (((pos.0 - x) * dx + (pos.1 - y) * dy) / (dx * dx + dy * dy).max(0.0001))
                .clamp(0., 1.);
            let dist = (pos.0 - x - t * dx).hypot(pos.1 - y - t * dy);
            if dist < best {
                best = dist;
                target = Some(i);
            }
        }
    }
    target
}
pub(super) fn wire_at(map: Rect, f: &Form, g: &Graph, pos: (f32, f32)) -> Option<usize> {
    nearest_wire(map, f, &Display::read(g), pos)
}
fn cable(ui: &mut Ui, a: (f32, f32), b: (f32, f32), col: Color, selected: bool) -> (f32, f32) {
    let pts = curve(a, b);
    ui.c.polyline(&pts, if selected { 7. } else { 5.5 }, INK);
    ui.c.polyline(&pts, if selected { 3.4 } else { 2.2 }, col);
    pts[12]
}
fn port(ui: &mut Ui, pos: (f32, f32), cmd: Command, col: Color, hint: &str, zoom: f32) {
    let radius = (5.4 * zoom).clamp(3.2, 6.);
    let (x, y) = pos;
    let h = action(ui, Rect::new(x - 8., y - 7., 16., 14.), cmd, hint);
    ui.c.fill_circle(x, y, radius + 2., INK);
    ui.c.fill_circle(x, y, radius, if h { PAPER } else { col });
    ui.c.fill_circle(x, y, radius * 0.42, INK);
}
fn draw_map(ui: &mut Ui, map: Rect, f: &Form, g: &Display) {
    ui.c.fill_rect_gradient(map, WELL, INK, 7.);
    ui.c.stroke_rrect(map.inset(0.5), 6.5, 1., EDGE);
    ui.c.push_clip(map.inset(1.));
    ui.clip_hit_rect(map.inset(1.), |ui| {
        action(ui, map, Command::Pan, "Drag the canvas to pan");
        if crate::workspace_visibility::shown(lemon_small_fx::STOCK_SIGNAL_VISUALS) {
            let step = (24. * f.zoom).max(13.);
            let mut x = map.x + (f.pan.0 + 12.).rem_euclid(step);
            while x < map.right() {
                let mut y = map.y + (f.pan.1 + 12.).rem_euclid(step);
                while y < map.bottom() {
                    ui.c.fill_circle(x, y, 0.85, EDGE);
                    y += step;
                }
                x += step;
            }
        }
        let doc = g;
        let hovered = f.picking.and_then(|_| nearest_wire(map, f, doc, f.mouse));
        for (i, e) in doc.edges.iter().enumerate() {
            let col = if e.muted {
                EDGE
            } else if e.key {
                LILAC
            } else {
                color(name(doc, e.from))
            };
            let selected = f.cable == Some(i) || hovered == Some(i);
            let a = port_pos(card(map, f, doc, e.from), true, false);
            let b = port_pos(card(map, f, doc, e.to), false, e.key);
            let (x, y) = cable(ui, a, b, col, selected);
            let value = if e.muted {
                "Mute".into()
            } else {
                format!("{:+} dB", e.db)
            };
            let w = if (f.zoom >= 0.65 && (b.0 - a.0).hypot(b.1 - a.1) > 62.) || selected {
                42.
            } else {
                14.
            };
            let badge = Rect::new(x - w * 0.5, y - 8., w, 16.);
            let hot = action(
                ui,
                badge.outset(3.),
                Command::Cable(i),
                "Edit cable level, mute or polarity",
            );
            ui.c.fill_rrect(badge, 7., if hot || selected { col } else { INK });
            ui.c.stroke_rrect(badge, 7., 1., col);
            if w > 20. {
                ui.c.text_center(
                    font(10),
                    badge,
                    if hot || selected { INK } else { PAPER },
                    &value,
                );
            }
        }
        for id in [0, 1].into_iter().chain(doc.nodes.iter().map(|n| n.id)) {
            let r = card(map, f, doc, id);
            let spec = doc.nodes.iter().find(|n| n.id == id);
            let n = name(doc, id);
            let col = if id == 1 { BLUE } else { color(n) };
            let selected = f.selected == id && f.cable.is_none();
            let hot = action(
                ui,
                r,
                Command::Select(id),
                "Select module · drag to move · double-click for its editor",
            );
            ui.c.fill_rrect(
                Rect::new(r.x + 1.5, r.y + 4., r.w, r.h),
                7.,
                Color::rgb(0x090d10),
            );
            ui.c.fill_rect_gradient(
                r,
                if hot || selected {
                    PANEL.mix(col, 0.19)
                } else {
                    PANEL.mix(col, 0.11)
                },
                PANEL,
                7.,
            );
            ui.c.stroke_rrect(
                r.inset(0.6),
                6.4,
                if selected { 1.7 } else { 1. },
                if selected { col } else { EDGE.mix(col, 0.33) },
            );
            let left = r.x + (11. * f.zoom).max(5.);
            let w = r.right() - left - 5.;
            if f.zoom >= 0.67 {
                let role = if id < 2 {
                    "STEREO I/O"
                } else if spec.is_some_and(|n| n.bypass) {
                    "BYPASSED"
                } else if spec.is_some_and(|n| n.missing) {
                    "MISSING"
                } else {
                    family(n).0
                };
                tag(ui, left, r.y + 5. * f.zoom, w, role, col);
            }
            txt(
                ui,
                Rect::new(left, r.y + r.h * 0.35, w, 24.),
                (16. * f.zoom).clamp(10., 17.) as u32,
                PAPER,
                true,
                n.strip_prefix("ML ").unwrap_or(n),
            );
            if f.zoom >= 0.78 {
                let sub = match spec {
                    Some(n) => format!("Trim  {:.0}%", n.gain * 100.),
                    None => {
                        if id == 0 {
                            "From mixer".into()
                        } else {
                            "To mixer".into()
                        }
                    }
                };
                txt(
                    ui,
                    Rect::new(left, r.y + r.h * 0.69, w, 14.),
                    10,
                    DIM,
                    false,
                    &sub,
                );
            }
            if id != 0 {
                port(
                    ui,
                    port_pos(r, false, false),
                    Command::In(id, false),
                    col,
                    "Stereo audio input",
                    f.zoom,
                );
            }
            if id != 1 {
                port(
                    ui,
                    port_pos(r, true, false),
                    Command::Out(id),
                    col,
                    "Connect audio output",
                    f.zoom,
                );
            }
            if id > 1 {
                port(
                    ui,
                    port_pos(r, false, true),
                    Command::In(id, true),
                    LILAC,
                    "Sidechain input",
                    f.zoom,
                );
            }
        }
        if let Some(id) = f.wire {
            cable(
                ui,
                port_pos(card(map, f, doc, id), true, false),
                f.mouse,
                MINT,
                true,
            );
        }
    });
    ui.c.pop_clip();
}
fn dial(ui: &mut Ui, center: (f32, f32), radius: f32, v: f64, col: Color) {
    use std::f32::consts::PI;
    let (x, y) = center;
    if ui.c.fl_aero {
        return os_ui::aero::dial(ui.c, x, y, radius, v as f32, false, false);
    }
    let start = 0.75 * PI;
    let sweep = 1.5 * PI;
    let angle = start + sweep * v.clamp(0., 1.) as f32;
    ui.c.arc(x, y, radius, start, sweep, 2., EDGE);
    if v > 0. {
        ui.c.arc(x, y, radius, start, angle - start, 2.4, col);
    }
    ui.c.fill_circle(x, y, radius - 3., PANEL.mix(PAPER, 0.07));
    ui.c.line(
        x + 3. * angle.cos(),
        y + 3. * angle.sin(),
        x + (radius - 5.) * angle.cos(),
        y + (radius - 5.) * angle.sin(),
        1.7,
        PAPER,
    );
}
fn macro_bank(ui: &mut Ui, r: Rect, g: &Display) {
    ui.c.fill_rrect(r, 6., WELL);
    ui.c.stroke_rrect(r.inset(0.5), 5.5, 1., EDGE);
    let w = r.w / 8.;
    for (i, m) in g.macros.iter().enumerate() {
        let x = r.x + i as f32 * w;
        if i != 0 {
            ui.c.line(x, r.y + 8., x, r.bottom() - 8., 1., EDGE);
        }
        let cell = Rect::new(x + 2., r.y + 2., w - 4., r.h - 4.);
        let mapped = m.node > 1;
        if mapped {
            action(
                ui,
                cell,
                Command::Grab(Control::Macro(i as u8)),
                "Drag up or right to adjust the macro",
            );
        } else {
            action(
                ui,
                cell,
                Command::Map(i as u8),
                "Assign the selected parameter to this macro",
            );
        }
        let col = if mapped { color(name(g, m.node)) } else { DIM };
        let cx = x + 21.;
        tag(
            ui,
            x + 10.,
            r.y + 7.,
            w - 17.,
            &format!("M{:02}", i + 1),
            col,
        );
        if mapped {
            dial(ui, (cx, r.y + 38.), 13., m.value, col);
            txt(
                ui,
                Rect::new(x + 40., r.y + 30., w - 44., 15.),
                11,
                PAPER,
                true,
                &format!("{:.0}%", m.value * 100.),
            );
        } else {
            ui.c.stroke_rrect(Rect::new(cx - 9., r.y + 29., 18., 18.), 9., 1., EDGE);
            ui.c.line(cx - 4., r.y + 38., cx + 4., r.y + 38., 1., DIM);
            ui.c.line(cx, r.y + 34., cx, r.y + 42., 1., DIM);
        }
        txt(
            ui,
            Rect::new(x + 10., r.bottom() - 20., w - 16., 16.),
            11,
            if mapped { PAPER } else { DIM },
            false,
            if mapped { &m.name } else { "Unassigned" },
        );
    }
}

fn factory_bank(ui: &mut Ui, r: Rect, f: &Form, g: &Display) {
    tag(ui, r.x, r.y, r.w, "FACTORY PATCHES", MINT);
    for (i, p) in factory::PATCHES.iter().enumerate() {
        let row = Rect::new(r.x, r.y + 25. + 43. * i as f32, r.w, 37.);
        let active = f.factory_choice == i;
        let hot = action(ui, row, Command::PreviewFactory(i), p.name);
        let col = color(p.effects[0]);
        ui.c.fill_rrect(
            row,
            5.,
            if active || hot {
                PANEL.mix(col, 0.12)
            } else {
                PANEL
            },
        );
        if active {
            ui.c.stroke_rrect(row, 5., 1., col);
        }
        // Small topology diagram for each patch, drawn from the actual route list.
        let px = row.x + 10.;
        let py = row.y + 18.;
        ui.c.line(px, py, px + 26., py, 1., col);
        if p.parallel {
            ui.c.polyline(
                &[
                    (px + 3., py),
                    (px + 10., py - 6.),
                    (px + 17., py - 6.),
                    (px + 24., py),
                ],
                1.,
                col,
            );
            ui.c.fill_circle(px + 13., py - 6., 2.5, col);
        }
        for dx in [0., 13., 26.] {
            ui.c.fill_circle(px + dx, py, 2.4, col);
        }
        txt(
            ui,
            Rect::new(px + 38., row.y + 3., r.w - 52., 17.),
            14,
            PAPER,
            true,
            p.name,
        );
        txt(
            ui,
            Rect::new(px + 38., row.y + 20., r.w - 52., 14.),
            10,
            DIM,
            false,
            if p.parallel {
                "Parallel routing"
            } else {
                "Series routing"
            },
        );
    }
    let p = &factory::PATCHES[f.factory_choice];
    let y = r.y + 25. + 43. * factory::PATCHES.len() as f32;
    line(ui, r.x, y, r.w, EDGE);
    tag(ui, r.x, y + 13., r.w, "NATIVE EFFECTS", DIM);
    for (i, n) in p.effects.iter().enumerate() {
        let yy = y + 36. + (i / 2) as f32 * 19.;
        let col_x = r.x + (i % 2) as f32 * (r.w / 2.);
        ui.c.fill_circle(col_x + 5., yy + 6., 3., color(n));
        txt(
            ui,
            Rect::new(col_x + 13., yy, r.w * 0.5 - 16., 17.),
            12,
            PAPER,
            false,
            n,
        );
    }
    let label = if g.nodes.is_empty() {
        "Load patch"
    } else {
        "Replace current patch"
    };
    key(
        ui,
        Rect::new(r.x, r.bottom() - 32., r.w, 30.),
        label,
        Command::ApplyFactory(f.factory_choice),
        Some(MINT),
    );
}
fn library(ui: &mut Ui, r: Rect, f: &Form) {
    tag(ui, r.x, r.y, r.w, "EFFECT LIBRARY", BLUE);
    let search = Rect::new(r.x, r.y + 20., r.w, 29.);
    ui.c.fill_rrect(search, 4., INK);
    ui.c.stroke_rrect(search, 4., 1., BLUE);
    txt(
        ui,
        search.inset(6.),
        12,
        PAPER,
        false,
        if f.query.is_empty() {
            "Type to search effects…"
        } else {
            &f.query
        },
    );
    let q = f.query.to_lowercase();
    let results: Vec<_> = f
        .choices
        .iter()
        .filter(|(_, name)| name.to_lowercase().contains(&q))
        .collect();
    let start = f.first.min(results.len().saturating_sub(1) / 10 * 10);
    let height = ((r.h - 93.) / 10.).clamp(20., 32.);
    for (i, (index, n)) in results.iter().skip(start).take(10).enumerate() {
        let row = Rect::new(r.x, r.y + 58. + i as f32 * height, r.w, height - 2.);
        let hot = action(
            ui,
            row,
            Command::PickEffect(*index),
            "Click to insert or drag onto the map",
        );
        if hot {
            ui.c.fill_rrect(row, 4., PANEL.mix(BLUE, 0.16));
        }
        ui.c.fill_rrect(
            Rect::new(row.x + 2., row.y + 4., 3., row.h - 8.),
            1.5,
            color(n),
        );
        txt(
            ui,
            Rect::new(row.x + 11., row.y + 3., row.w - 14., 20.),
            12,
            PAPER,
            false,
            n,
        );
    }
    if results.is_empty() {
        txt(
            ui,
            Rect::new(r.x, r.y + 60., r.w, 20.),
            12,
            DIM,
            false,
            "No matching effects",
        );
    }
    if start > 0 {
        key(
            ui,
            Rect::new(r.x, r.bottom() - 26., r.w / 2. - 3., 25.),
            "Previous",
            Command::ListPage(-1),
            None,
        );
    }
    if start + 10 < results.len() {
        key(
            ui,
            Rect::new(r.x + r.w / 2. + 3., r.bottom() - 26., r.w / 2. - 3., 25.),
            "Next",
            Command::ListPage(1),
            None,
        );
    }
}
pub fn paint(ui: &mut Ui, r: Rect, f: &Form) {
    let (mut g, child) = {
        let Ok(graph) = f.graph.lock() else { return };
        let child = if !f.add && !f.bank && f.cable.is_none() {
            graph.plugin(f.selected)
        } else {
            None
        };
        (Display::read(&graph), child)
    };
    if let Some(child) = child {
        let owner = std::sync::Arc::downgrade(&child);
        let mut cached = f.parameter_cache.borrow_mut();
        if let Ok(p) = child.try_lock() {
            if cached
                .as_ref()
                .is_none_or(|v| !v.owner.ptr_eq(&owner) || v.raw_count != p.param_count())
            {
                let ids = (0..p.param_count())
                    .filter_map(|i| p.param_info(i))
                    .filter(|p| !p.hidden && !p.read_only && !p.bypass)
                    .map(|p| (p.id, p.name))
                    .collect();
                *cached = Some(ParameterPage {
                    owner: owner.clone(),
                    raw_count: p.param_count(),
                    ids,
                    page: 0,
                    controls: Vec::new(),
                });
            }
            if let Some(page) = cached.as_mut() {
                page.page = f.page;
                let start = f.page.min(page.ids.len().saturating_sub(1) / 4) * 4;
                page.controls = page
                    .ids
                    .iter()
                    .skip(start)
                    .take(4)
                    .map(|(id, name)| {
                        let value = p.param_value(*id).unwrap_or(0.);
                        let display = p
                            .param_text(*id, value)
                            .filter(|text| !text.is_empty())
                            .unwrap_or_else(|| format!("{:.0}%", 100. * value));
                        Parameter {
                            id: *id,
                            name: name.clone(),
                            value,
                            display,
                        }
                    })
                    .collect();
            }
        }
        // While a child renders, keep its last knob positions visible.
        if let Some(page) = cached
            .as_ref()
            .filter(|v| v.owner.ptr_eq(&owner) && v.page == f.page)
        {
            g.param_count = page.ids.len();
            g.parameters = page.controls.clone();
        }
    }
    surface(ui, r, f, &g);
}

const SHELF: &[(&str, &str)] = &[
    ("ML Reverb", "Reverb"),
    ("ML Delay", "Delay"),
    ("ML Chorus", "Chorus"),
    ("ML Phase", "Phase"),
    ("ML Fast Distortion", "Distortion"),
    ("ML 12 Bit FX", "12 Bit FX"),
    ("ML Pitch Shift", "Pitch Shift"),
    ("ML Filter", "Filter"),
    ("ML Tape", "Tape"),
    ("ML EQ", "EQ"),
    ("ML Soft Clipper", "Soft Clipper"),
    ("ML Press", "Press"),
    ("ML Stereo Enhancer", "Stereo"),
    ("ML Transient Processor", "Transient"),
    ("ML Frequency Shift", "Frequency Shift"),
    ("ML Limiter", "Limiter"),
];
fn glyph(ui: &mut Ui, x: f32, y: f32, name: &str, col: Color) {
    let (family, _) = family(name);
    match family {
        "SPACE" | "ECHO" => {
            for i in 0..4 {
                let dx = i as f32 * 3.4;
                let dy = (7. - i as f32 * 1.6).max(1.);
                ui.c.line(x + dx, y - dy, x + dx, y + dy, 1.8, col);
            }
        }
        "DRIVE" | "DYNAMICS" => ui.c.polyline(
            &[
                (x, y + 5.),
                (x + 3., y + 5.),
                (x + 9., y - 5.),
                (x + 14., y - 5.),
            ],
            2.,
            col,
        ),
        "TONE" => ui.c.polyline(
            &[
                (x, y + 3.),
                (x + 4., y + 2.),
                (x + 8., y - 5.),
                (x + 12., y + 2.),
                (x + 15., y + 3.),
            ],
            1.7,
            col,
        ),
        "MOTION" | "PITCH" => {
            let p: [(f32, f32); 16] =
                std::array::from_fn(|i| (x + i as f32, y - 4.5 * (i as f32 * 0.49).sin()));
            ui.c.polyline(&p, 1.7, col);
        }
        _ => {
            ui.c.line(x, y - 3., x + 14., y - 3., 1.5, col);
            ui.c.line(x, y + 3., x + 14., y + 3., 1.5, col);
            ui.c.fill_circle(x + 4., y - 3., 2.8, col);
            ui.c.fill_circle(x + 10., y + 3., 2.8, col);
        }
    }
}
fn shelf(ui: &mut Ui, r: Rect, f: &Form) {
    ui.c.fill_rrect(r, 6., PANEL);
    ui.c.stroke_rrect(r.inset(0.5), 5.5, 1., EDGE);
    tag(ui, r.x + 10., r.y + 10., r.w - 20., "EFFECTS", DIM);
    let list = Rect::new(r.x + 4., r.y + 34., r.w - 8., r.h - 75.);
    let height = (list.h / SHELF.len() as f32).min(39.);
    for (i, &(name, title)) in SHELF.iter().enumerate() {
        let Some((index, _)) = f.choices.iter().find(|(_, n)| n == name) else {
            continue;
        };
        let row = Rect::new(list.x, list.y + i as f32 * height, list.w, height - 1.);
        let col = color(name);
        let hot = action(
            ui,
            row,
            Command::PickEffect(*index),
            "Drag onto the graph or onto a cable; click to insert",
        );
        if hot || f.picking.is_some_and(|(active, _)| active == *index) {
            ui.c.fill_rrect(row, 4., PANEL.mix(col, 0.17));
            ui.c.fill_rrect(Rect::new(row.x, row.y + 4., 2., row.h - 8.), 1., col);
        }
        glyph(ui, row.x + 8., row.cy(), name, col);
        txt(
            ui,
            Rect::new(row.x + 31., row.cy() - 8., row.w - 34., 18.),
            13,
            PAPER,
            false,
            title,
        );
    }
    key(
        ui,
        Rect::new(r.x + 6., r.bottom() - 32., r.w - 12., 25.),
        "All effects…",
        Command::Add,
        None,
    );
}
pub(super) fn canvas_rect(r: Rect) -> Rect {
    let rail = shelf_width(r.w);
    let dock = (r.h * 0.238).clamp(135., 185.);
    Rect::new(
        r.x + rail + 17.,
        r.y + 95.,
        r.w - rail - 27.,
        r.h - 122. - dock,
    )
}
fn dock(ui: &mut Ui, r: Rect, f: &Form, d: &Display) {
    ui.c.fill_rrect(r, 7., PANEL);
    ui.c.stroke_rrect(r.inset(0.5), 6.5, 1., EDGE);
    let x = r.x + 12.;
    let y = r.y + 9.;
    let w = r.w - 24.;
    key(
        ui,
        Rect::new(r.right() - 151., y, 68., 23.),
        "Controls",
        Command::DockMacros(false),
        (!f.macros_open).then_some(BLUE),
    );
    key(
        ui,
        Rect::new(r.right() - 77., y, 65., 23.),
        "Macros",
        Command::DockMacros(true),
        f.macros_open.then_some(LILAC),
    );
    if f.macros_open {
        tag(ui, x, y + 3., w - 155., "MACRO CONTROLS", LILAC);
        macro_bank(
            ui,
            Rect::new(x, y + 34., w, (r.h - 55.).clamp(74., 105.)),
            d,
        );
        return;
    }
    let body = y + 38.;
    let bh = r.bottom() - body - 9.;
    if let Some(e) = f.cable.and_then(|i| d.edges.get(i)) {
        tag(
            ui,
            x,
            y + 4.,
            w - 160.,
            if e.key {
                "SIDECHAIN CABLE"
            } else {
                "STEREO CABLE"
            },
            BLUE,
        );
        txt(
            ui,
            Rect::new(x, body, w * 0.48, 24.),
            18,
            PAPER,
            true,
            &format!("{}  →  {}", name(d, e.from), name(d, e.to)),
        );
        let col = x + (w * 0.51).min(370.);
        let kw = 58.;
        key(
            ui,
            Rect::new(col, body, 28., 26.),
            "−",
            Command::CableGain(-1),
            None,
        );
        ui.c.text_center(
            font(15).bold(),
            Rect::new(col + 28., body, 65., 26.),
            PAPER,
            &format!("{:+} dB", e.db),
        );
        key(
            ui,
            Rect::new(col + 93., body, 28., 26.),
            "+",
            Command::CableGain(1),
            None,
        );
        key(
            ui,
            Rect::new(x, body + 40., kw, 25.),
            "Mute",
            Command::CableMute,
            e.muted.then_some(AMBER),
        );
        key(
            ui,
            Rect::new(x + kw + 6., body + 40., kw + 12., 25.),
            "Invert Ø",
            Command::CableInvert,
            e.inverted.then_some(LILAC),
        );
        key(
            ui,
            Rect::new(x + kw * 2. + 24., body + 40., 99., 25.),
            "Disconnect",
            Command::Disconnect,
            None,
        );
        let cx = x + 244.;
        let cw = ((r.right() - cx - 12.) / 5.).min(54.);
        for (i, (ch, title)) in [
            (super::core::Channels::Stereo, "Stereo"),
            (super::core::Channels::Left, "Left"),
            (super::core::Channels::Right, "Right"),
            (super::core::Channels::Mid, "Mid"),
            (super::core::Channels::Side, "Side"),
        ]
        .iter()
        .enumerate()
        {
            key(
                ui,
                Rect::new(cx + i as f32 * cw, body + 40., cw - 3., 25.),
                title,
                Command::CableChannels(*ch),
                (e.channels == *ch).then_some(BLUE),
            );
        }
        return;
    }
    let Some(n) = d.nodes.iter().find(|n| n.id == f.selected) else {
        tag(ui, x, y + 4., w - 160., "STEREO ROUTING", MINT);
        txt(
            ui,
            Rect::new(x, body, w, 25.),
            20,
            PAPER,
            true,
            if f.selected == 1 {
                "Mixer output"
            } else {
                "Mixer input"
            },
        );
        txt(
            ui,
            Rect::new(x, body + 28., w, 18.),
            13,
            DIM,
            false,
            "Drag an effect from the left. Drop onto a cable to insert it.",
        );
        if bh > 70. {
            txt(
                ui,
                Rect::new(x, body + 51., w, 18.),
                12,
                DIM,
                false,
                "Connect right ports to left ports. Lower inputs receive sidechain audio.",
            );
        }
        return;
    };
    let col = color(&n.name);
    tag(
        ui,
        x,
        y + 4.,
        w - 155.,
        &format!("{}   /   {}", family(&n.name).0, n.name),
        col,
    );
    let sw = (w * 0.21).clamp(105., 190.);
    key(
        ui,
        Rect::new(x, body, sw, 24.),
        "Open editor",
        Command::Open,
        None,
    );
    key(
        ui,
        Rect::new(x, body + 30., sw * 0.52, 23.),
        "Bypass",
        Command::Bypass,
        n.bypass.then_some(AMBER),
    );
    key(
        ui,
        Rect::new(x + sw * 0.55, body + 30., sw * 0.45, 23.),
        "Remove",
        Command::Remove,
        None,
    );
    let yy = body + 58.;
    key(ui, Rect::new(x, yy, 22., 20.), "−", Command::Gain(-1), None);
    key(
        ui,
        Rect::new(x + sw - 22., yy, 22., 20.),
        "+",
        Command::Gain(1),
        None,
    );
    ui.c.text_center(
        font(11),
        Rect::new(x + 23., yy, sw - 46., 20.),
        DIM,
        &format!("Trim {:.0}%", n.gain * 100.),
    );
    let px = x + sw + 12.;
    let right = r.right() - 12.;
    let reserve = if d.param_count > 4 { 52. } else { 0. };
    let cell = (right - px - reserve) / 4.;
    for (i, p) in d.parameters.iter().enumerate() {
        let rx = px + cell * i as f32;
        let knob = Rect::new(rx, body - 7., cell - 4., bh.min(78.));
        let hot = action(
            ui,
            knob,
            Command::Grab(Control::Parameter(p.id)),
            "Drag to adjust; select to assign a macro",
        );
        if hot || f.param == Some(p.id) {
            ui.c.fill_rrect(knob, 5., WELL);
        }
        let radius = if bh < 90. { 12. } else { 15. };
        dial(ui, (knob.cx(), body + radius + 2.), radius, p.value, col);
        ui.c.text_center(
            font(11).bold(),
            Rect::new(rx, body + 2. * radius + 6., knob.w, 15.),
            PAPER,
            &p.display,
        );
        let label = ui.c.fit_font(font(12), &p.name, knob.w - 2.);
        ui.c.text_center(
            label,
            Rect::new(rx, body + 2. * radius + 22., knob.w, 16.),
            DIM,
            &p.name,
        );
    }
    if reserve > 0. {
        let last = d.param_count.saturating_sub(1) / 4;
        let page = f.page.min(last);
        if page > 0 {
            key(
                ui,
                Rect::new(right - 51., body, 48., 22.),
                "Prev",
                Command::ParamPage(-1),
                None,
            );
        }
        if page < last {
            key(
                ui,
                Rect::new(right - 51., body + 27., 48., 22.),
                "Next",
                Command::ParamPage(1),
                None,
            );
        }
    }
    if f.param.is_some() {
        let yy = r.bottom() - 24.;
        tag(ui, px, yy + 3., 62., "MAP TO", DIM);
        let step = ((right - px - 58.) / 8.).min(35.);
        for i in 0..8 {
            let on = d.macros[i].node == n.id && Some(d.macros[i].param) == f.param;
            key(
                ui,
                Rect::new(px + 58. + i as f32 * step, yy, step - 2., 19.),
                &(i + 1).to_string(),
                Command::Map(i as u8),
                on.then_some(col),
            );
        }
    }
}
fn surface(ui: &mut Ui, r: Rect, f: &Form, d: &Display) {
    let body = Rect::new(r.x + 2., r.y + 27., r.w - 4., r.h - 29.);
    if ui.c.fl_aero { os_ui::aero::panel(ui.c, body, os_ui::aero::SKY, 6.); }
    else { ui.c.fill_rrect(body, 5., INK); }
    let x = r.x + 10.;
    let top = r.y + 34.;
    let right = r.right() - 10.;
    let wide = r.w >= 970.;
    let head = Rect::new(x, top, right - x, 50.);
    if ui.c.fl_aero { os_ui::aero::well(ui.c, head); }
    else { ui.c.fill_rrect(head, 6., PANEL); }
    let mark_x = x + 12.;
    let my = top + 24.;
    for dy in [-7., 7.] {
        ui.c.polyline(
            &[
                (mark_x, my),
                (mark_x + 7., my + dy),
                (mark_x + 17., my + dy),
                (mark_x + 24., my),
            ],
            1.8,
            MINT,
        );
    }
    ui.c.fill_circle(mark_x, my, 2.4, MINT);
    ui.c.fill_circle(mark_x + 24., my, 2.4, MINT);
    txt(
        ui,
        Rect::new(x + 45., top + 3., 150., 25.),
        if wide { 21 } else { 18 },
        PAPER,
        true,
        "ML Patch",
    );
    tag(ui, x + 46., top + 31., 140., "MULTI-EFFECT", DIM);
    let first = x + if wide { 170. } else { 142. };
    let bw = if wide { 56. } else { 43. };
    let controls = [
        (if f.playing { "Stop" } else { "Play" }, Command::Play),
        ("Save", Command::Save),
        ("Load", Command::Load),
        ("Undo", Command::Undo),
        ("Redo", Command::Redo),
    ];
    for (i, (s, c)) in controls.iter().enumerate() {
        key(
            ui,
            Rect::new(first + i as f32 * bw, top + 12., bw - 4., 25.),
            s,
            *c,
            None,
        );
    }
    let master_w = if wide { 75. } else { 61. };
    let gx = right - master_w * 3.;
    let bank_x = first + 5. * bw + 8.;
    if crate::workspace_visibility::shown(super::FACTORY_VISIBILITY) {
        key(
            ui,
            Rect::new(bank_x, top + 12., (gx - bank_x - 10.).clamp(65., 205.), 25.),
            d.title.as_deref().unwrap_or("Factory patches"),
            Command::Factory,
            f.bank.then_some(LILAC),
        );
    }
    for (i, title) in ["Dry", "Wet", "Output"].iter().enumerate() {
        let xx = gx + i as f32 * master_w;
        let box_ = Rect::new(xx, top + 2., master_w - 1., 46.);
        action(
            ui,
            box_,
            Command::Grab(Control::Master(i)),
            "Drag to adjust the patch mix",
        );
        let center = (xx + 15., top + 24.);
        dial(ui, center, 11., d.mix[i], if i == 2 { AMBER } else { MINT });
        txt(
            ui,
            Rect::new(xx + 30., top + 7., master_w - 30., 16.),
            10,
            DIM,
            true,
            title,
        );
        let v = if i == 2 { 2. * d.mix[i] } else { d.mix[i] };
        txt(
            ui,
            Rect::new(xx + 30., top + 26., master_w - 29., 14.),
            10,
            PAPER,
            false,
            &format!("{:.0}%", v * 100.),
        );
    }
    let map = canvas_rect(r);
    let foot = r.bottom() - 21.;
    let shelf_rect = Rect::new(x, map.y, shelf_width(r.w), foot - map.y - 5.);
    if shelf_rect.w > 0. {
        shelf(ui, shelf_rect, f);
    }
    draw_map(ui, map, f, d);
    let toolbar = Rect::new(map.x + 7., map.y + 6., map.w - 14., 23.);
    tag(
        ui,
        toolbar.x + 2.,
        toolbar.y + 3.,
        122.,
        "EFFECT GRAPH",
        DIM,
    );
    if shelf_rect.w == 0. {
        key(
            ui,
            Rect::new(toolbar.x + 105., toolbar.y, 84., 21.),
            "All effects…",
            Command::Add,
            None,
        );
    }
    let mut xx = toolbar.right() - 121.;
    for (s, c, w) in [
        ("Arrange", Command::Arrange, 60.),
        ("−", Command::Zoom(-1), 25.),
        ("+", Command::Zoom(1), 25.),
    ] {
        key(ui, Rect::new(xx, toolbar.y, w, 21.), s, c, None);
        xx += w + 5.;
    }
    let panel = Rect::new(map.x, map.bottom() + 7., map.w, foot - map.bottom() - 12.);
    dock(ui, panel, f, d);
    if f.picking.is_none()
        && (f.add || f.bank && crate::workspace_visibility::shown(super::FACTORY_VISIBILITY))
    {
        let h = (foot - map.y - 12.).min(391.);
        let w = (map.w * 0.48).clamp(210., 305.);
        let pop = Rect::new(map.right() - w - 7., map.y + 7., w, h);
        ui.hit(pop, Action::Swallow, "");
        ui.c.fill_rrect(pop, 6., WELL);
        ui.c.stroke_rrect(pop, 6., 1., EDGE);
        if f.add {
            library(ui, pop.inset(10.), f);
        } else {
            factory_bank(ui, pop.inset(10.), f, d);
        }
        key(
            ui,
            Rect::new(pop.right() - 30., pop.y + 5., 24., 21.),
            "×",
            if f.add {
                Command::Add
            } else {
                Command::Factory
            },
            None,
        );
    }
    if let Some((index, start)) = f.picking {
        let (mx, my) = f.mouse;
        if map.contains(mx, my) && (mx - start.0).hypot(my - start.1) > 4. {
            if let Some((_, n)) = f.choices.iter().find(|(i, _)| *i == index) {
                let ghost = Rect::new(mx - 67., my - 15., 134., 30.);
                ui.c.fill_rrect(ghost, 4., PANEL);
                ui.c.stroke_rrect(ghost, 4., 1.5, color(n));
                let op = if nearest_wire(map, f, d, f.mouse).is_some() {
                    "Insert"
                } else {
                    "Place"
                };
                ui.c.text_center(
                    font(12).bold(),
                    ghost,
                    PAPER,
                    &format!("{op}  {}", n.trim_start_matches("ML ")),
                );
            }
        }
    }
    let msg = f
        .error
        .as_deref()
        .or(d.message.as_deref())
        .unwrap_or(if f.wire.is_some() {
            "Choose an input port · Escape cancels"
        } else {
            "Drag an effect onto the graph or a cable"
        });
    txt(
        ui,
        Rect::new(x + 2., foot + 1., right - x, 16.),
        11,
        if f.error.is_some() || d.message.is_some() {
            AMBER
        } else {
            DIM
        },
        false,
        msg,
    );
}
