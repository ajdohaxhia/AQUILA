// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
mod graph;
mod trace;
mod window;
use os_ui::{Canvas, Color, Font, Rect};
use winit::keyboard::{Key, NamedKey};
const BG: Color = Color::rgb(0x15191e);
const PANEL: Color = Color::rgb(0x222930);
const FIELD: Color = Color::rgb(0x303a44);
const WHITE: Color = Color::rgb(0xeff4f5);
const SUB: Color = Color::rgb(0xa6b6c4);
const LIVE: Color = Color::rgb(0x87edb9);
const BLUE: Color = Color::rgb(0x85cbfc);
const WARM: Color = Color::rgb(0xffc28d);
#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Close,
    Page(usize),
    Node(Source),
    Fix(usize, Filter),
    Search,
    From(Source),
    To(Owner),
    Wire(usize),
    Cell(Source, Owner),
    Connect,
    Follow,
    Replace,
    Edit(usize),
    Delete,
    Bypass,
    Duplicate,
    Save,
    Cancel,
    Step(usize, i16),
    Flag(u8),
    Create,
    Lanes,
    Undo,
    Redo,
    Arrange,
    Title,
    Store,
    Recall(usize),
    Forget(usize),
    Reassign(String),
    Enable(String),
    Unmute(usize),
    Add,
    Hardware,
    Settings,
    Scroll(usize, i16),
    Notes(usize),
    Port(usize, bool),
    HardwareEdit(usize),
    Refresh,
}
#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Search,
    Title,
}
pub struct Panel {
    window: window::Window,
    canvas: graph::Graph,
    legacy: trace::Legacy,
    traces: Vec<(u64, bool)>,
    watched: Vec<Link>,
    page: usize,
    from: Option<Source>,
    to: Option<Owner>,
    scroll: [usize; 3],
    hits: Vec<(Rect, Hit)>,
    wires: Vec<(f32, f32, f32, f32, usize)>,
    drag: Option<(Source, (f32, f32))>,
    mouse: (f32, f32),
    last: Option<(usize, Instant)>,
    edit: Option<(Option<usize>, Link)>,
    selected: Option<usize>,
    search: String,
    title: String,
    focus: Option<Focus>,
    msg: String,
    first: u8,
    count: u8,
    lanes: bool,
    pulse: Vec<(u32, Option<Instant>)>,
    timer: Instant,
    confirm: Option<Hit>,
    reassign: Option<String>,
    close: bool,
}
fn text(c: &mut Canvas, r: Rect, v: &str, color: Color, n: u16) {
    c.text_clip(
        Font::light(n, 0).natural(),
        r.x + 7.,
        r.y + (r.h - n as f32) * 0.5,
        (r.w - 14.).max(1.),
        color,
        v,
    );
}
fn button(p: &mut Panel, c: &mut Canvas, r: Rect, v: &str, h: Hit, on: bool) {
    let over = r.contains(p.mouse.0, p.mouse.1);
    c.fill_rrect(
        r,
        5.,
        if on {
            Color::rgb(0x264f49)
        } else if over {
            FIELD
        } else {
            PANEL
        },
    );
    if over || on {
        c.stroke_rrect(r, 5., 1., if on { LIVE } else { BLUE });
    }
    text(c, r, v, if on { LIVE } else { WHITE }, 13);
    p.hits.push((r, h));
}
fn rect(x: f32, y: f32, w: f32) -> Rect {
    Rect::new(x, y, w, 28.)
}
impl Panel {
    pub fn new(app: &App, o: Option<Owner>, output: bool, parts: bool) -> Self {
        let mut p = Self {
            window: window::Window::load(),
            canvas: graph::Graph::new(&app.state, o.map(Source::Plugin)),
            legacy: trace::Legacy::new(&app.state.project),
            traces: (0..app.state.project.midi_links.len())
                .map(|i| (os_engine::engine::midi_trace(i), false))
                .collect(),
            watched: app.state.project.midi_links.clone(),
            page: if parts { 5 } else { 6 },
            from: if output { o.map(Source::Plugin) } else { None },
            to: if output { None } else { o },
            hits: vec![],
            wires: vec![],
            scroll: [0; 3],
            drag: None,
            mouse: app.mouse,
            last: None,
            edit: None,
            selected: None,
            search: String::new(),
            title: String::new(),
            focus: None,
            msg: String::new(),
            first: 1,
            count: 8,
            lanes: true,
            pulse: (0..app.state.project.midi_links.len())
                .map(|i| (os_engine::engine::midi_link_activity(i), None))
                .collect(),
            timer: Instant::now(),
            confirm: None,
            reassign: None,
            close: false,
        };
        p.arrange(&app.state);
        p
    }
    fn arrange(&mut self, s: &State) {
        if self.from.is_none() && self.to.is_none() {
            if let Some(link) = s.project.midi_links.first() {
                self.from = Some(link.from.clone());
                self.to = Some(link.to);
            }
        }
        self.scroll = [0; 3];
        self.search.clear();
        if let Some(a) = &self.from {
            self.scroll[0] = sources(s).iter().position(|v| v == a).unwrap_or(0);
        }
        if let Some(b) = self.to {
            self.scroll[1] = destinations(&s.project)
                .iter()
                .position(|v| *v == b)
                .unwrap_or(0);
        }
    }
    pub fn refresh(&mut self, m: &crate::midi_play::Play) -> bool {
        if self.timer.elapsed().as_millis() < 80 {
            return false;
        }
        let last = self.timer;
        self.timer = Instant::now();
        // Repaint when a pulse starts or fades, not continuously on an idle rack.
        let changed = |t: &Instant, limit: u128| {
            *t >= last
                || (last.saturating_duration_since(*t).as_millis() < limit
                    && t.elapsed().as_millis() >= limit)
        };
        self.legacy.changed(last)
            || self
                .traces
                .iter()
                .enumerate()
                .any(|(i, (v, _))| *v != os_engine::engine::midi_trace(i))
            || self.page == 3 && m.trace.values().any(|v| v.0 >= last)
            || self.pulse.iter().enumerate().any(|(i, (v, t))| {
                *v != os_engine::engine::midi_link_activity(i)
                    || t.as_ref().is_some_and(|t| changed(t, 320))
            })
            || m.activity.values().any(|t| changed(t, 320))
            || self.page == 3 && m.received.values().any(|t| changed(t, 3000))
    }
    fn live(&self, m: &crate::midi_play::Play, n: usize) -> bool {
        m.activity
            .get(&n)
            .is_some_and(|t| t.elapsed().as_millis() < 320)
            || self
                .pulse
                .get(n)
                .and_then(|v| v.1)
                .is_some_and(|t| t.elapsed().as_millis() < 320)
    }
    fn hit(&self) -> Option<Hit> {
        let (x, y) = self.mouse;
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, h)| h.clone())
            .or_else(|| {
                if self.page == 6 && !self.canvas.inside(self.mouse) {
                    return None;
                }
                self.wires.iter().rev().find_map(|&(a, b, d, e, i)| {
                    {
                        let (dx, dy) = (d - a, e - b);
                        let t = (((x - a) * dx + (y - b) * dy) / (dx * dx + dy * dy).max(0.01))
                            .clamp(0., 1.);
                        (x - a - t * dx).hypot(y - b - t * dy) < 7.
                    }
                    .then_some(Hit::Wire(i))
                })
            })
    }
    pub fn paint(
        &mut self,
        c: &mut Canvas,
        s: &State,
        m: &crate::midi_play::Play,
        mouse: (f32, f32),
    ) {
        self.mouse = mouse;
        self.hits.clear();
        self.wires.clear();
        let p = &s.project;
        self.legacy.sample(p);
        if self.watched != p.midi_links {
            self.watched.clone_from(&p.midi_links);
            self.pulse = (0..p.midi_links.len())
                .map(|i| (os_engine::engine::midi_link_activity(i), None))
                .collect();
            self.traces = (0..p.midi_links.len())
                .map(|i| (os_engine::engine::midi_trace(i), false))
                .collect();
        }
        for (i, pair) in self.traces.iter_mut().enumerate() {
            let v = os_engine::engine::midi_trace(i);
            if pair.0 != v {
                *pair = (v, true);
            }
        }
        for (i, pair) in self.pulse.iter_mut().enumerate() {
            let v = os_engine::engine::midi_link_activity(i);
            if v != pair.0 {
                *pair = (v, Some(Instant::now()));
            }
        }
        let area = self.window.layout(c.size());
        let Rect { x, y, w, h } = area;
        c.fill_rrect(area, 10., BG);
        c.stroke_rrect(area, 10., 1.5, FIELD);
        self.window.grips(c);
        let x = x + 15.;
        let w = w - 30.;
        let y = y + 12.;
        text(c, rect(x, y, 180.), "MIDI routing", WHITE, 19);
        for (i, (v, hit)) in [
            ("Undo", Hit::Undo),
            ("Redo", Hit::Redo),
            ("Close", Hit::Close),
        ]
        .into_iter()
        .enumerate()
        {
            button(
                self,
                c,
                rect(x + w - 195. + i as f32 * 66., y, 63.),
                v,
                hit,
                false,
            );
        }
        let y = y + 38.;
        for (i, t) in [
            "Graph",
            "Map",
            "Matrix",
            "Connections",
            "Check MIDI",
            "Presets",
            "Create parts",
        ]
        .iter()
        .enumerate()
        {
            button(
                self,
                c,
                rect(x + i as f32 * w / 7., y, w / 7. - 4.),
                t,
                Hit::Page((i + 6) % 7),
                self.page == (i + 6) % 7,
            );
        }
        let b = Rect::new(x, y + 40., w, h - 138.);
        let n = ((b.h - 45.) / 33.).max(2.) as usize;
        if let Some((_, l)) = self.edit.clone() {
            self.editor(c, p, b, &l);
        } else {
            match self.page {
                6 => self.workspace(c, s, m, b),
                0 | 1 => self.graph(c, s, m, b, n),
                2 => self.list(c, s, m, b, n),
                3 => self.check(c, s, m, b, n),
                4 => self.presets(c, b, n),
                _ => self.parts(c, p, b),
            }
        }
        let msg = if !self.msg.is_empty() {
            self.msg.as_str()
        } else if self.edit.is_some() {
            "Use + / – or scroll to adjust. Enter saves. Esc cancels."
        } else {
            match self.page {
                6 => {
                    "Drag nodes to move, background to pan, wheel to zoom. Drag a right socket to a destination. Double-click a cable to edit."
                }
                0 => {
                    "Drag from left to right or select both ends. Double-click a line to edit. Right-click for actions."
                }
                1 => {
                    "Click a cell to connect or edit. Scroll for sources, Shift + scroll for destinations."
                }
                2 => {
                    "Select a connection to edit. Manual ports remain available in plug-in settings."
                }
                3 => {
                    "Activity confirms MIDI delivery to the host. A plug-in’s internal settings may still block sound."
                }
                4 => {
                    "Recall replaces direct routes and numbered ports. Match instrument names first. Undo restores the project."
                }
                _ => {
                    "Each part gets its own ML MIDI Out. Assign the corresponding channels inside the receiving plug-in."
                }
            }
        };
        text(
            c,
            rect(x, area.bottom() - 36., w - 12.),
            msg,
            if self.msg.is_empty() { SUB } else { WARM },
            13,
        );
    }
    fn graph(&mut self, c: &mut Canvas, s: &State, m: &crate::midi_play::Play, b: Rect, n: usize) {
        let p = &s.project;
        let (x, y, w) = (b.x, b.y, b.w);
        let matrix = self.page == 1;
        let search = if self.search.is_empty() {
            "Search instruments or devices…".into()
        } else {
            format!("{}  ×", self.search)
        };
        button(
            self,
            c,
            rect(x, y, w - 383.),
            &search,
            Hit::Search,
            self.focus == Some(Focus::Search),
        );
        button(
            self,
            c,
            rect(x + w - 377., y, 87.),
            "Arrange",
            Hit::Arrange,
            false,
        );
        button(
            self,
            c,
            rect(x + w - 285., y, 113.),
            "+ Instrument",
            Hit::Add,
            false,
        );
        button(
            self,
            c,
            rect(x + w - 167., y, 99.),
            "+ Hardware",
            Hit::Hardware,
            false,
        );
        button(
            self,
            c,
            rect(x + w - 64., y, 64.),
            "Refresh",
            Hit::Refresh,
            false,
        );
        let q = self.search.to_lowercase();
        let mut a = sources(s);
        let mut d = destinations(p);
        let matches_a = |v: &Source| source(p, v).to_lowercase().contains(&q);
        let matches_d = |v: &Owner| label(p, *v).to_lowercase().contains(&q);
        if !q.is_empty() {
            if self.from.is_none() && a.iter().any(matches_a) {
                a.retain(matches_a);
            }
            if self.to.is_none() && d.iter().any(matches_d) {
                d.retain(matches_d);
            }
        }
        let col = if matrix { w * 0.29 } else { w * 0.38 };
        let right = x + w - col;
        let n = n.saturating_sub(2).max(2);
        let cols = if matrix {
            ((w - col) / 113.).floor().max(1.) as usize
        } else {
            n
        };
        let vw = (w - col) / cols as f32;
        self.scroll[0] = self.scroll[0].min(a.len().saturating_sub(n));
        self.scroll[1] = self.scroll[1].min(d.len().saturating_sub(cols));
        let aa: Vec<_> = a.iter().skip(self.scroll[0]).take(n).cloned().collect();
        let dd: Vec<_> = d.iter().skip(self.scroll[1]).take(cols).copied().collect();
        let top = y + 71.;
        for (i, t, len, cp, width) in [(0, "FROM", a.len(), x, col), (1, "TO", d.len(), right, col)]
        {
            if i == 1 && matrix {
                continue;
            }
            text(
                c,
                rect(cp, y + 36., width - 70.),
                &format!("{t}    {} / {len}", (self.scroll[i] + 1).min(len)),
                SUB,
                12,
            );
            for j in 0..2 {
                button(
                    self,
                    c,
                    rect(cp + width - 62. + j as f32 * 32., y + 35., 30.),
                    if j == 0 { "–" } else { "+" },
                    Hit::Scroll(i, if j == 0 { -1 } else { 1 }),
                    false,
                );
            }
        }
        for (i, v) in aa.iter().enumerate() {
            let r = rect(x, top + 33. * i as f32, col - 3.);
            let mut t = source(p, v);
            if let Source::Device(dev) = v {
                let count = p.midi_links.iter().filter(|l| &l.from == v).count();
                let mode = if !s.midi.inputs.iter().any(|d| d.name == *dev) {
                    "Offline"
                } else {
                    match count {
                        0 => "Follow",
                        1 => "Locked",
                        _ => "Custom",
                    }
                };
                t = format!("{mode}   ·   {t}");
            }
            button(
                self,
                c,
                r,
                &t,
                Hit::From(v.clone()),
                self.from.as_ref() == Some(v),
            );
        }
        let manual = patch::manual(p);
        for (j, &o) in dd.iter().enumerate() {
            let r = if matrix {
                rect(x + col + j as f32 * vw, y + 36., vw - 3.)
            } else {
                rect(right, top + 33. * j as f32, col)
            };
            button(self, c, r, &label(p, o), Hit::To(o), self.to == Some(o));
            for (i, v) in aa.iter().enumerate() {
                let direct = p
                    .midi_links
                    .iter()
                    .enumerate()
                    .find(|(_, l)| l.from == *v && l.to == o);
                let port = matches!(v,Source::Plugin(src) if manual.contains(&(*src,o)));
                let on =
                    direct.is_some_and(|(k, _)| self.live(m, k)) || port && self.legacy.live(v, o);
                let ink = if on {
                    LIVE
                } else if port {
                    WARM
                } else if direct.is_some_and(|(_, l)| l.filter.bypass) {
                    FIELD
                } else {
                    BLUE
                };
                let yy = top + i as f32 * 33.;
                if matrix {
                    if *v == Source::Plugin(o) {
                        continue;
                    }
                    let t = if port && on {
                        "Playing"
                    } else if port {
                        "Port / notes"
                    } else if let Some((_, l)) = direct {
                        if l.filter.bypass {
                            "Bypassed"
                        } else if on {
                            "Playing"
                        } else {
                            "Connected"
                        }
                    } else {
                        "+"
                    };
                    button(
                        self,
                        c,
                        rect(r.x, yy, r.w),
                        t,
                        Hit::Cell(v.clone(), o),
                        direct.is_some() || port,
                    );
                } else if direct.is_some() || port {
                    let (a, b, d, e) = (x + col, yy + 14., right - 3., r.y + 14.);
                    c.line(a, b, d, e, if on { 3.5 } else { 1.7 }, ink);
                    for (u, z) in [(a, b), (d, e)] {
                        c.fill_rrect(Rect::new(u - 4., z - 4., 8., 8.), 4., ink);
                    }
                    if let Some((k, _)) = direct {
                        self.wires.push((a, b, d, e, k));
                    }
                }
            }
        }
        if let Some((_, pos)) = self.drag {
            c.line(pos.0, pos.1, self.mouse.0, self.mouse.1, 2., LIVE);
        }
        self.actions(c, p, b);
    }
    fn actions(&mut self, c: &mut Canvas, p: &Project, b: Rect) {
        let (x, w) = (b.x, b.w);
        let by = b.bottom() - 36.;
        if let Some(i) = self.selected.filter(|i| *i < p.midi_links.len()) {
            for (k, (t, h)) in [
                ("Edit", Hit::Edit(i)),
                ("Bypass / enable", Hit::Bypass),
                ("Duplicate", Hit::Duplicate),
                ("Disconnect", Hit::Delete),
                ("Cancel", Hit::Cancel),
            ]
            .into_iter()
            .enumerate()
            {
                button(
                    self,
                    c,
                    rect(x + w * k as f32 / 5., by, w / 5. - 4.),
                    t,
                    h,
                    false,
                );
            }
        } else {
            let t = format!(
                "{}  →  {}",
                self.from
                    .as_ref()
                    .map_or_else(|| "Select source".into(), |a| source(p, a)),
                self.to
                    .map_or_else(|| "Select target".into(), |b| label(p, b))
            );
            text(c, rect(x, by, w - 320.), &t, SUB, 13);
            if matches!(self.from, Some(Source::Device(_))) {
                button(
                    self,
                    c,
                    rect(x + w - 318., by, 135.),
                    "Follow selection",
                    Hit::Follow,
                    false,
                );
                button(
                    self,
                    c,
                    rect(x + w - 177., by, 72.),
                    "Lock",
                    Hit::Replace,
                    false,
                );
            }
            button(
                self,
                c,
                rect(x + w - 100., by, 100.),
                "Connect",
                Hit::Connect,
                self.from.is_some() && self.to.is_some(),
            );
        }
    }

    fn list(&mut self, c: &mut Canvas, s: &State, m: &crate::midi_play::Play, b: Rect, n: usize) {
        let p = &s.project;
        let mut rows = Vec::new();
        for (i, l) in p.midi_links.iter().enumerate() {
            let status = if l.filter.bypass {
                "Bypassed"
            } else if self.live(m, i) {
                "Playing"
            } else {
                "Edit"
            };
            rows.push((
                format!(
                    "{}   →   {}      ·   {status}",
                    source(p, &l.from),
                    label(p, l.to)
                ),
                Hit::Edit(i),
                self.live(m, i),
            ));
        }
        for (a, d) in patch::manual(p) {
            let live = self.legacy.live(&Source::Plugin(a), d);
            let k = match a {
                Owner::Channel(id) => row(p, id).unwrap_or(0),
                Owner::Effect(t, k) => crate::plugins::fx_key(t, k),
            };
            let port = crate::plugin_midi::ports(p, k).and_then(|v| v.output);
            let typed = if matches!((a,d),(Owner::Channel(id),Owner::Channel(to)) if p.channel(id).is_some_and(|c|c.misc.note_destination==Some(to)))
            {
                "Notes only".into()
            } else {
                format!("Port {}", port.unwrap_or_default())
            };
            rows.push((
                format!("{typed}    ·    {}   →   {}", label(p, a), label(p, d)),
                if typed == "Notes only" {
                    Hit::Notes(k)
                } else {
                    Hit::Port(k, true)
                },
                live,
            ));
        }
        if rows.is_empty() {
            text(
                c,
                rect(b.x, b.y, b.w),
                "No connections yet. Open Map to connect a controller or plug-in.",
                SUB,
                14,
            );
        }
        self.rows(c, b, n, rows);
    }
    fn rows(&mut self, c: &mut Canvas, b: Rect, n: usize, rows: Vec<(String, Hit, bool)>) {
        self.scroll[2] = self.scroll[2].min(rows.len().saturating_sub(n));
        for (i, (v, h, on)) in rows.iter().skip(self.scroll[2]).take(n).enumerate() {
            button(
                self,
                c,
                rect(b.x, b.y + 33. * i as f32, b.w),
                v,
                h.clone(),
                *on,
            );
        }
        if rows.len() > n {
            for (j, t) in ["Previous", "Next"].iter().enumerate() {
                button(
                    self,
                    c,
                    rect(b.right() - 186. + j as f32 * 94., b.bottom() - 31., 91.),
                    t,
                    Hit::Scroll(2, if j == 0 { -(n as i16) } else { n as i16 }),
                    false,
                );
            }
        }
    }
    fn check(&mut self, c: &mut Canvas, s: &State, m: &crate::midi_play::Play, b: Rect, n: usize) {
        let p = &s.project;
        let mut rows = vec![(
            "Settings  /  MIDI     ·     Manage controllers and outputs".to_string(),
            Hit::Settings,
            false,
        )];
        if !crate::midi_cfg::Switch::Remote.on() {
            rows.push((
                "MIDI remote control disabled · Open settings".into(),
                Hit::Settings,
                false,
            ));
        }
        for a in sources(s) {
            let Source::Device(d) = a else { continue };
            let input = s.midi.inputs.iter().find(|i| i.name == d);
            let (status, h) = match input {
                None => ("Missing device · Reassign", Hit::Reassign(d.clone())),
                Some(i) if i.failed => ("Unavailable · Refresh", Hit::Refresh),
                Some(i) if !i.open => ("Disabled · Enable", Hit::Enable(d.clone())),
                _ if crate::controller::role(&d) == crate::controller::Role::Control => {
                    ("Control surface only", Hit::Settings)
                }
                _ => ("Connected", Hit::Page(0)),
            };
            let live = m
                .received
                .get(&d)
                .is_some_and(|t| t.elapsed().as_secs() < 3);
            rows.push((
                format!(
                    "{d}    ·    {status}{}",
                    if live { "    ·    MIDI received" } else { "" }
                ),
                h,
                live,
            ));
        }
        for t in &p.mixer {
            for (slot, fx) in t.slots.iter().enumerate() {
                let o = Owner::Effect(t.index, slot as u8);
                if fx.is_some()
                    && (!t.enabled || !t.slots_enabled || !t.slot_on[slot])
                    && p.midi_links
                        .iter()
                        .any(|l| l.to == o || l.from == Source::Plugin(o))
                {
                    rows.push((
                        format!("{} · Check muted insert or bypassed effect", label(p, o)),
                        Hit::Page(2),
                        false,
                    ));
                }
            }
        }
        if let Err(e) = validate(s, &p.midi_links) {
            rows.push((e, Hit::Page(2), false));
        }
        let manual = patch::manual(p);
        for (i, l) in p.midi_links.iter().enumerate() {
            let f = l.filter;
            if !f.bypass
                && p.midi_links[..i].iter().any(|v| {
                    let g = v.filter;
                    v.to == l.to
                        && v.from == l.from
                        && !g.bypass
                        && f.enabled & g.enabled & 1 != 0
                        && f.transpose == g.transpose
                        && f.output == g.output
                        && (f.channel == g.channel || f.channel == 0 || g.channel == 0)
                        && f.low <= g.high
                        && g.low <= f.high
                        && f.min <= g.max
                        && g.min <= f.max
                })
            {
                rows.push((
                    format!(
                        "Overlapping notes   ·   {} → {}   ·   Edit filters",
                        source(p, &l.from),
                        label(p, l.to)
                    ),
                    Hit::Edit(i),
                    false,
                ));
            }
        }
        for (a, d) in &manual {
            if patch::cycle(&manual, *a, *d) {
                rows.push((
                    format!("Feedback loop · {} → {}", name(p, *a), name(p, *d)),
                    Hit::Page(2),
                    false,
                ));
            }
        }
        for (r, ch) in p.channels.iter().enumerate() {
            let o = Owner::Channel(ch.index);
            let outgoing = p
                .midi_links
                .iter()
                .any(|l| l.from == Source::Plugin(o) && !l.filter.bypass)
                || manual.iter().any(|v| v.0 == o);
            if !outgoing && (crate::midi_out_instrument::is(ch) || ch.misc.midi.output.is_some()) {
                rows.push((
                    format!(
                        "{}   ·   No receiving plug-in. Choose a destination.",
                        label(p, o)
                    ),
                    Hit::From(Source::Plugin(o)),
                    false,
                ));
            }
            if !ch.enabled
                && p.midi_links
                    .iter()
                    .any(|l| l.to == o || l.from == Source::Plugin(o))
            {
                rows.push((
                    format!("{}    ·    Muted · Unmute", label(p, o)),
                    Hit::Unmute(r),
                    false,
                ));
            }
            if crate::hardware_synth::is(ch) {
                let port = crate::hardware_synth::routing_port(ch);
                if !crate::midi_cfg::Switch::Output.on()
                    || !port.is_some_and(|v| s.midi.outputs.contains(&v))
                {
                    rows.push((
                        format!("{}   ·   Check hardware output", label(p, o)),
                        Hit::HardwareEdit(r),
                        false,
                    ));
                }
            }
        }
        self.signal_rows(p, m, &mut rows);
        self.rows(c, b, n, rows);
    }
    fn presets(&mut self, c: &mut Canvas, b: Rect, n: usize) {
        let t = if self.title.is_empty() {
            "Name this MIDI setup…"
        } else {
            &self.title
        }
        .to_string();
        button(
            self,
            c,
            rect(b.x, b.y, b.w - 133.),
            &t,
            Hit::Title,
            self.focus == Some(Focus::Title),
        );
        button(
            self,
            c,
            rect(b.right() - 126., b.y, 126.),
            "Save preset",
            Hit::Store,
            false,
        );
        let all = presets::all();
        self.scroll[2] = self.scroll[2].min(all.len().saturating_sub(n));
        for (j, (i, v)) in all
            .iter()
            .enumerate()
            .skip(self.scroll[2])
            .take(n)
            .enumerate()
        {
            let y = b.y + 39. + j as f32 * 33.;
            button(
                self,
                c,
                rect(b.x, y, b.w - 101.),
                &format!("Load    ·    {}", v.title),
                Hit::Recall(i),
                false,
            );
            button(
                self,
                c,
                rect(b.right() - 95., y, 95.),
                "Delete",
                Hit::Forget(i),
                false,
            );
        }
    }
    fn step(&mut self, c: &mut Canvas, r: Rect, k: usize, key: &str, v: String) {
        text(c, rect(r.x, r.y, r.w - 134.), key, SUB, 13);
        button(
            self,
            c,
            rect(r.right() - 137., r.y, 32.),
            "–",
            Hit::Step(k, -1),
            false,
        );
        text(c, rect(r.right() - 102., r.y, 68.), &v, WHITE, 14);
        button(
            self,
            c,
            rect(r.right() - 34., r.y, 32.),
            "+",
            Hit::Step(k, 1),
            false,
        );
        self.hits
            .push((rect(r.right() - 103., r.y, 67.), Hit::Step(k, 1)));
    }
    fn parts(&mut self, c: &mut Canvas, p: &Project, b: Rect) {
        let (x, y, w) = (b.x, b.y, b.w);
        let target = self.to.map_or_else(
            || "Select a destination in Map first".into(),
            |o| label(p, o),
        );
        button(
            self,
            c,
            rect(x, y, w),
            &format!("Receiving instrument    ·    {target}"),
            Hit::Page(0),
            false,
        );
        self.step(
            c,
            rect(x, y + 47., w / 2. - 8.),
            8,
            "Parts",
            self.count.to_string(),
        );
        self.step(
            c,
            rect(x + w / 2., y + 47., w / 2.),
            9,
            "First channel",
            self.first.to_string(),
        );
        button(
            self,
            c,
            rect(x, y + 92., w),
            "Also create Playlist tracks",
            Hit::Lanes,
            self.lanes,
        );
        text(
            c,
            rect(x, y + 134., w),
            &format!(
                "{} rack entries   ·   MIDI channels {}–{}",
                self.count,
                self.first,
                self.first + self.count - 1
            ),
            SUB,
            14,
        );
        button(
            self,
            c,
            rect(x, y + 178., 183.),
            "Create MIDI channels",
            Hit::Create,
            self.to.is_some(),
        );
    }
    fn editor(&mut self, c: &mut Canvas, p: &Project, b: Rect, l: &Link) {
        let f = l.filter;
        let (x, y, w) = (b.x, b.y, b.w);
        text(
            c,
            rect(x, y, w),
            &format!("{}     →     {}", source(p, &l.from), label(p, l.to)),
            LIVE,
            15,
        );
        let vals = [
            f.channel as i16,
            f.output as i16,
            f.low as i16,
            f.high as i16,
            f.min as i16,
            f.max as i16,
            f.transpose as i16,
            f.gain as i16,
        ];
        for (i, key) in [
            "Input channel",
            "Send channel",
            "Lowest key",
            "Highest key",
            "Min velocity",
            "Max velocity",
            "Transpose",
            "Velocity %",
        ]
        .iter()
        .enumerate()
        {
            if i == 1 && matches!(l.from, Source::Device(_)) {
                continue;
            }
            let v = match (i, vals[i]) {
                (0, 0) => "All".into(),
                (1, 0) => "Keep".into(),
                (2 | 3, k) => crate::rack::key_name(k as u16),
                (_, v) => v.to_string(),
            };
            self.step(
                c,
                rect(
                    x + (i % 2) as f32 * w / 2.,
                    y + 33. + 32. * (i / 2) as f32,
                    w / 2. - 7.,
                ),
                i,
                key,
                v,
            );
        }
        let step = w / 7.;
        for (i, t) in ["Notes", "Pedal", "Bend", "Pressure", "Mod", "CC", "Program"]
            .iter()
            .enumerate()
        {
            button(
                self,
                c,
                rect(x + i as f32 * step, y + 168., step - 3.),
                t,
                Hit::Flag(1 << i),
                f.enabled & (1 << i) != 0,
            );
        }
        let yy = b.bottom() - 34.;
        for (i, (v, h)) in [
            ("Save", Hit::Save),
            ("Cancel", Hit::Cancel),
            (if f.bypass { "Enable" } else { "Bypass" }, Hit::Bypass),
            ("Duplicate", Hit::Duplicate),
            ("Disconnect", Hit::Delete),
        ]
        .into_iter()
        .enumerate()
        {
            if i >= 3 && self.selected.is_none() {
                continue;
            }
            button(
                self,
                c,
                rect(x + i as f32 * w / 5., yy, w / 5. - 4.),
                v,
                h,
                i == 0,
            );
        }
    }
    fn adjust(&mut self, k: usize, delta: i16) {
        let add = |v: u8, min: u8, max: u8| (v as i16 + delta).clamp(min as i16, max as i16) as u8;
        if k == 8 {
            self.count = add(self.count, 1, 17 - self.first);
            return;
        }
        if k == 9 {
            self.first = add(self.first, 1, 17 - self.count);
            return;
        }
        let Some((_, l)) = &mut self.edit else { return };
        let f = &mut l.filter;
        match k {
            0 => f.channel = add(f.channel, 0, 16),
            1 => f.output = add(f.output, 0, 16),
            2 => f.low = add(f.low, 0, f.high),
            3 => f.high = add(f.high, f.low, 127),
            4 => f.min = add(f.min, 1, f.max),
            5 => f.max = add(f.max, f.min, 127),
            6 => f.transpose = (f.transpose as i16 + delta).clamp(-48, 48) as i8,
            _ => f.gain = (f.gain as i16 + delta).clamp(1, 200) as u16,
        }
    }

    fn action(&mut self, app: &mut App, h: Hit) -> Result<(), String> {
        let mut links = app.state.project.midi_links.clone();
        self.focus = None;
        self.msg.clear();
        let confirmed = self.confirm.take().as_ref() == Some(&h);
        match h {
            Hit::Close => self.close = true,
            Hit::Page(i) => {
                self.page = i;
                self.scroll = [0; 3];
                self.selected = None;
                self.edit = None;
                self.reassign = None;
            }
            Hit::Undo | Hit::Redo => {
                if matches!(h, Hit::Undo) {
                    history::undo(&mut app.state);
                } else {
                    history::redo(&mut app.state);
                }
                self.selected = None;
                self.edit = None;
                self.from = None;
                self.to = None;
                self.drag = None;
                app.sync_midi_links();
                app.sync_live();
            }
            Hit::Cancel => {
                self.selected = None;
                self.edit = None;
                self.reassign = None;
                self.drag = None;
            }
            Hit::Node(k) => {
                self.selected = None;
                self.canvas.start(Some(k), self.mouse);
            }
            Hit::Fix(i, f) => {
                links.get_mut(i).ok_or("Connection changed")?.filter = f;
                commit(app, links)?;
                self.msg="Route updated. Play again to check the signal. Undo restores the previous filter.".into();
            }
            Hit::Arrange => {
                if self.page == 6 {
                    self.canvas.reset();
                }
                self.arrange(&app.state);
            }
            Hit::Search => {
                self.search.clear();
                if self.from.is_some() && self.to.is_some() {
                    self.to = None;
                }
                self.focus = Some(Focus::Search);
                self.scroll = [0; 3];
            }
            Hit::Title => self.focus = Some(Focus::Title),
            Hit::Scroll(i, d) => self.scroll[i] = self.scroll[i].saturating_add_signed(d as isize),
            Hit::Step(k, d) => self.adjust(k, d),
            Hit::Flag(bit) => {
                if let Some((_, l)) = &mut self.edit {
                    l.filter.enabled ^= bit;
                }
            }
            Hit::From(a) => {
                if let Some(old) = self.reassign.clone() {
                    if let Source::Device(d) = &a {
                        if !app.state.midi.inputs.iter().any(|i| i.name == *d && i.open) {
                            return Err("Select a connected, enabled device.".into());
                        }
                        for l in &mut links {
                            if l.from == Source::Device(old.clone()) {
                                l.from = a.clone();
                            }
                        }
                        commit(app, links)?;
                        self.reassign = None;
                        self.msg = "Device reassigned".into();
                    } else {
                        return Err("Select a MIDI device.".into());
                    }
                }
                if self.page > 1 && self.page != 6 {
                    self.page = 0;
                    self.to = None;
                }
                self.from = Some(a);
                self.selected = None;
                if self.page != 6 && !self.search.is_empty() {
                    self.arrange(&app.state);
                }
            }
            Hit::To(b) => {
                self.to = Some(b);
                self.selected = None;
                if self.page != 6 && !self.search.is_empty() {
                    self.arrange(&app.state);
                }
            }
            Hit::Cell(a, b) => {
                if let Some(i) = links.iter().position(|l| l.from == a && l.to == b) {
                    return self.action(app, Hit::Edit(i));
                }
                connect(app, a, b)?;
            }
            Hit::Connect | Hit::Replace | Hit::Follow => {
                let a = self.from.clone().ok_or("Select a source first.")?;
                if !matches!(h, Hit::Connect) {
                    links.retain(|l| l.from != a);
                }
                if !matches!(h, Hit::Follow) {
                    let to = self.to.ok_or("Select a destination first.")?;
                    if matches!((&a, to), (Source::Device(_), Owner::Effect(..))) {
                        device_effect(app, a, to, matches!(h, Hit::Replace))?;
                        self.msg = "Connected through a new ML MIDI Out channel".into();
                        self.page = 2;
                        self.scroll[2] = app.state.project.midi_links.len().saturating_sub(2);
                        return Ok(());
                    }
                    links.push(Link {
                        from: a,
                        to,
                        filter: Filter::default(),
                    });
                }
                commit(app, links)?;
                self.msg = if matches!(h, Hit::Follow) {
                    "Following selection"
                } else {
                    "MIDI connected"
                }
                .into();
            }
            Hit::Wire(i) => {
                self.selected = Some(i);
                if self
                    .last
                    .is_some_and(|(k, t)| k == i && t.elapsed().as_millis() < 480)
                {
                    self.last = None;
                    return self.action(app, Hit::Edit(i));
                }
                self.last = Some((i, Instant::now()));
            }
            Hit::Edit(i) => {
                if let Some(l) = links.get(i) {
                    self.edit = Some((Some(i), l.clone()));
                    self.selected = Some(i);
                }
            }
            Hit::Duplicate => {
                if let Some(l) = self.selected.and_then(|i| links.get(i)) {
                    self.edit = Some((None, l.clone()));
                    self.selected = None;
                    self.msg = "Change the filter before saving this copy.".into();
                }
            }
            Hit::Delete => {
                if let Some(i) = self.selected.filter(|i| *i < links.len()) {
                    links.remove(i);
                    commit(app, links)?;
                    self.edit = None;
                    self.selected = None;
                }
            }
            Hit::Bypass => {
                if let Some((_, l)) = &mut self.edit {
                    l.filter.bypass = !l.filter.bypass;
                } else if let Some(l) = self.selected.and_then(|i| links.get_mut(i)) {
                    l.filter.bypass = !l.filter.bypass;
                    commit(app, links)?;
                    self.selected = None;
                }
            }
            Hit::Save => {
                if let Some((idx, l)) = self.edit.clone() {
                    if let Some(i) = idx {
                        *links.get_mut(i).ok_or("Connection changed")? = l;
                    } else {
                        links.push(l)
                    }
                    commit(app, links)?;
                    self.edit = None;
                    self.selected = None;
                }
            }
            Hit::Lanes => self.lanes = !self.lanes,
            Hit::Create => {
                parts(
                    app,
                    self.to.ok_or("Select a destination in Map first.")?,
                    self.count,
                    self.first,
                    self.lanes,
                )?;
                self.page = 2;
                self.scroll[2] = app
                    .state
                    .project
                    .midi_links
                    .len()
                    .saturating_sub(self.count as usize);
                self.msg = format!("Created {} MIDI parts", self.count);
            }
            Hit::Store => {
                app.params_tick();
                presets::save(&app.state, &self.title)?;
                self.title.clear();
                self.msg = "Routing preset saved".into();
            }
            Hit::Recall(i) | Hit::Forget(i) => {
                let mut all = presets::all();
                let e = all.get(i).ok_or("Preset missing")?;
                if !confirmed {
                    self.confirm = Some(h.clone());
                    self.msg = if matches!(h, Hit::Forget(_)) {
                        "Click Delete again to remove this preset."
                    } else {
                        "Click Load again to replace direct routes and numbered ports."
                    }
                    .into();
                    return Ok(());
                }
                if matches!(h, Hit::Recall(_)) {
                    presets::recall(app, e)?;
                    self.page = 3;
                    self.scroll = [0; 3];
                } else {
                    all.remove(i);
                    presets::store(&all)?;
                }
            }
            Hit::Reassign(d) => {
                self.page = 0;
                self.scroll = [0; 3];
                self.search.clear();
                self.reassign = Some(d);
                self.msg = "Select a replacement device on the left.".into();
            }
            Hit::Enable(d) => {
                if !crate::midi_cfg::input(&d).enabled {
                    app.midi_enable(&d)
                }
            }
            Hit::Unmute(r) => {
                if let Some(ch) = app.state.project.channels.get(r) {
                    if crate::mixer::locked(&app.state, ch.mixer_track) {
                        return Err(crate::mixer::LOCK_MESSAGE.into());
                    }
                    if !ch.enabled {
                        history::record(
                            &mut app.state,
                            "Unmute MIDI target",
                            Snap::ChannelEnabled(r, false),
                        );
                        crate::rack::toggle_mute(&mut app.state, r);
                    }
                }
            }
            Hit::Settings => {
                self.close = true;
                app.open_settings(0);
            }
            Hit::Add => {
                self.close = true;
                app.open_plugin_menu(crate::plugin_menu::Target::Gen(None), app.mouse);
            }
            Hit::HardwareEdit(r) => {
                self.close = true;
                crate::hardware_synth::menu(app, r);
            }
            Hit::Hardware => {
                self.close = true;
                app.state.message =
                    crate::hardware_synth::run(app, crate::hardware_synth::Command::Add);
            }
            Hit::Notes(k) => {
                self.close = true;
                let items = crate::rack_controls::routing_items(&app.state, k);
                let (x, y) = app.mouse;
                app.state.playlist.popup = Some(pl::Popup {
                    x,
                    y,
                    items,
                    sub: None,
                    scroll: [0; 2],
                    cascade: Vec::new(),
                });
            }
            Hit::Port(k, out) => {
                self.close = true;
                let items = crate::plugin_midi::items(&app.state.project, k, out);
                let (x, y) = app.mouse;
                app.state.playlist.popup = Some(pl::Popup {
                    x,
                    y,
                    items,
                    sub: None,
                    scroll: [0; 2],
                    cascade: Vec::new(),
                });
            }
            Hit::Refresh => app.midi_refresh(true),
        }
        Ok(())
    }
}
impl App {
    fn with_routing(&mut self, f: impl FnOnce(&mut Panel, &mut Self) -> Result<(), String>) {
        if let Some(mut p) = self.routing.take() {
            p.mouse = self.mouse;
            if let Err(e) = f(&mut p, self) {
                p.msg = e;
            }
            if !p.close {
                self.routing = Some(p);
            } else {
                p.canvas.save();
            }
            self.invalidate();
        }
    }
    pub(crate) fn routing_press(&mut self, right: bool) {
        self.with_routing(|p, a| {
            if p.moving_window() || !right && p.window.begin(a.mouse) {
                return Ok(());
            }
            let Some(h) = p.hit() else {
                if !right && p.page == 6 && p.edit.is_none() && p.canvas.inside(p.mouse) {
                    p.canvas.start(None, p.mouse);
                }
                p.focus = None;
                p.selected = None;
                return Ok(());
            };
            if right {
                match h {
                    Hit::Wire(i) => {
                        p.selected = Some(i);
                        p.last = None;
                    }
                    Hit::Edit(i) => return p.action(a, Hit::Edit(i)),
                    Hit::Step(k, _) => p.adjust(k, -1),
                    _ => {}
                }
                return Ok(());
            }
            if let Hit::From(v) = &h {
                p.drag = Some((v.clone(), a.mouse));
            }
            p.action(a, h)
        })
    }
    pub(crate) fn routing_release(&mut self) {
        self.with_routing(|p, a| {
            if p.window.finish(false) {
                return Ok(());
            }
            p.canvas.finish(false);
            if let Some((v, pos)) = p.drag.take() {
                if let Some(Hit::To(b) | Hit::Node(Source::Plugin(b))) = p.hit() {
                    if (pos.0 - a.mouse.0).hypot(pos.1 - a.mouse.1) > 8. {
                        p.from = Some(v);
                        p.to = Some(b);
                        return p.action(a, Hit::Connect);
                    }
                }
            }
            Ok(())
        })
    }
    pub(crate) fn routing_wheel(&mut self, d: f32, shift: bool) {
        self.with_routing(|p, _| {
            if p.moving_window() {
                return Ok(());
            }
            let delta = if d > 0. { 1 } else { -1 };
            if p.page == 6 && p.edit.is_none() && p.canvas.inside(p.mouse) {
                p.canvas.zoom(p.mouse, delta);
            } else if let Some(Hit::Step(k, _)) = p.hit() {
                p.adjust(k, delta * if shift { 12 } else { 1 });
            } else {
                let k = if p.page >= 2 {
                    2
                } else if shift || p.page == 0 && p.mouse.0 > p.window.area.cx() {
                    1
                } else {
                    0
                };
                p.scroll[k] = p.scroll[k].saturating_add_signed(-delta as isize);
            }
            Ok(())
        })
    }
    pub(crate) fn routing_key(&mut self, k: &Key, ctrl: bool) {
        self.with_routing(|p, a| {
            if p.moving_window() {
                if matches!(k, Key::Named(NamedKey::Escape)) {
                    p.cancel_window_drag();
                }
                return Ok(());
            }
            if let Some(f) = p.focus {
                let v = if f == Focus::Title {
                    &mut p.title
                } else {
                    &mut p.search
                };
                match k {
                    Key::Character(t) if !ctrl && v.len() < 80 => v.push_str(t),
                    Key::Named(NamedKey::Space) => v.push(' '),
                    Key::Named(NamedKey::Backspace) => {
                        v.pop();
                    }
                    Key::Named(NamedKey::Escape) => {
                        v.clear();
                        p.focus = None
                    }
                    Key::Named(NamedKey::Enter) => {
                        p.focus = None;
                        if p.page == 6 && f == Focus::Search {
                            p.msg = if p.canvas.find(&a.state.project, v) {
                                String::new()
                            } else {
                                "No matching node.".into()
                            };
                        }
                        if f == Focus::Title {
                            return p.action(a, Hit::Store);
                        }
                    }
                    _ => {}
                }
                return Ok(());
            }
            match k {
                Key::Named(NamedKey::Escape) => {
                    if p.canvas.finish(true) || p.drag.take().is_some() {
                        return Ok(());
                    }
                    if p.edit.is_some() || p.selected.is_some() || p.reassign.is_some() {
                        p.action(a, Hit::Cancel)
                    } else {
                        p.action(a, Hit::Close)
                    }
                }
                Key::Named(NamedKey::Enter) if p.edit.is_some() => p.action(a, Hit::Save),
                Key::Named(NamedKey::Enter) if matches!(p.page, 0 | 6) => p.action(a, Hit::Connect),
                Key::Named(NamedKey::Delete) if p.selected.is_some() => p.action(a, Hit::Delete),
                Key::Character(t) if ctrl && t.eq_ignore_ascii_case("z") => p.action(a, Hit::Undo),
                Key::Character(t) if ctrl && t.eq_ignore_ascii_case("y") => p.action(a, Hit::Redo),
                _ => Ok(()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn midi_routing_map_drag_matrix_filters_and_visibility() {
        crate::transport::headless();
        let mut a = App::new(None);
        *a.state.project = crate::app::test_project();
        a.state.midi.inputs.push(crate::midi_in::InPort {
            name: "Keys".into(),
            open: true,
            failed: false,
        });
        let mut c = Canvas::new(1280, 800, 1.).unwrap();
        a.menu_item(
            crate::views::menus::OPTIONS_MENU,
            crate::views::menus::OPT_MIDI_ROUTING,
        );
        fn move_to(a: &mut App, c: &mut Canvas, h: Hit) {
            a.paint(c, None);
            let p = a.routing.as_ref().unwrap();
            let r = p
                .hits
                .iter()
                .find(|(_, k)| *k == h)
                .unwrap_or_else(|| panic!("Missing {h:?} on page {}: {}", p.page, p.msg))
                .0;
            a.mouse_move(r.x + r.w / 2., r.y + r.h / 2.);
        }
        fn click(a: &mut App, c: &mut Canvas, h: Hit) {
            move_to(a, c, h);
            a.mouse_down();
            a.mouse_up();
        }
        click(&mut a, &mut c, Hit::Page(0));
        let src = Source::Device("Keys".into());
        let dst = Owner::Channel(1);
        move_to(&mut a, &mut c, Hit::From(src.clone()));
        a.mouse_down();
        move_to(&mut a, &mut c, Hit::To(dst));
        a.mouse_up();
        assert_eq!(a.state.project.midi_links.len(), 1);
        click(&mut a, &mut c, Hit::Page(1));
        click(&mut a, &mut c, Hit::Cell(src, dst));
        click(&mut a, &mut c, Hit::Step(6, 1));
        click(&mut a, &mut c, Hit::Flag(2));
        click(&mut a, &mut c, Hit::Save);
        assert_eq!(a.state.project.midi_links[0].filter.transpose, 1);
        click(&mut a, &mut c, Hit::Undo);
        assert_eq!(a.state.project.midi_links[0].filter.transpose, 0);
        click(&mut a, &mut c, Hit::Redo);
        for i in [3, 4, 5, 2] {
            click(&mut a, &mut c, Hit::Page(i));
        }
        click(&mut a, &mut c, Hit::Edit(0));
        click(&mut a, &mut c, Hit::Duplicate);
        click(&mut a, &mut c, Hit::Step(6, -1));
        click(&mut a, &mut c, Hit::Save);
        assert_eq!(a.state.project.midi_links.len(), 2);
        click(&mut a, &mut c, Hit::Edit(1));
        click(&mut a, &mut c, Hit::Delete);
        click(&mut a, &mut c, Hit::Close);
        assert!(a.routing.is_none());
        crate::settings_file::set_flag(VISIBILITY, false);
        assert!(items(&a.state, 0).is_empty());
        assert_eq!(a.state.project.midi_links.len(), 1);
        crate::settings_file::set_flag(VISIBILITY, true);
    }
}

#[cfg(test)]
mod workspace_tests {
    use super::*;
    fn setup() -> (App, Canvas) {
        crate::transport::headless();
        let mut a = App::new(None);
        *a.state.project = crate::app::test_project();
        a.state.midi.inputs.push(crate::midi_in::InPort {
            name: "Graph keys".into(),
            open: true,
            failed: false,
        });
        a.menu_item(
            crate::views::menus::OPTIONS_MENU,
            crate::views::menus::OPT_MIDI_ROUTING,
        );
        (a, Canvas::new(1280, 800, 1.).unwrap())
    }
    fn point(a: &mut App, c: &mut Canvas, h: Hit) {
        a.paint(c, None);
        let r = a
            .routing
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .find(|(_, k)| *k == h)
            .unwrap_or_else(|| panic!("Missing {h:?}"))
            .0;
        a.mouse_move(r.cx(), r.cy());
    }
    #[test]
    fn midi_window_move_resize_cancel_and_reopen() {
        use crate::app::Cursor;
        let (mut a, mut c) = setup();
        let bounds = |app: &App| app.routing.as_ref().unwrap().window.area;
        a.paint(&mut c, None);
        let r = bounds(&a);
        assert_eq!((r.w, r.h), (1050., 705.));
        let nodes = a.routing.as_ref().unwrap().canvas.pos.clone();
        a.mouse_move(r.x + 65., r.y + 25.);
        assert!(matches!(
            a.cursor(),
            Cursor::Playlist(_, crate::playlist_tools::GRAB)
        ));
        a.mouse_down();
        a.mouse_move(r.x + 105., r.y + 45.);
        a.paint(&mut c, None);
        let moved = Rect::new(r.x + 40., r.y + 20., r.w, r.h);
        assert_eq!(bounds(&a), moved);
        a.mouse_up();
        // Exercise all edge combinations through the regular modal event path.
        for (u, v, expected) in [
            (0., 0.5, Cursor::EwResize),
            (1., 0.5, Cursor::EwResize),
            (0.5, 0., Cursor::NsResize),
            (0.5, 1., Cursor::NsResize),
            (0., 0., Cursor::NwseResize),
            (1., 1., Cursor::NwseResize),
            (1., 0., Cursor::NeswResize),
            (0., 1., Cursor::NeswResize),
        ] {
            let (x, y) = (moved.x + u * moved.w, moved.y + v * moved.h);
            a.mouse_move(x, y);
            assert_eq!(a.cursor(), expected);
            a.mouse_down();
            a.mouse_move(x + 20. - 40. * u, y + 20. - 40. * v);
            assert_eq!(a.cursor(), expected);
            a.paint(&mut c, None);
            let area = bounds(&a);
            assert_eq!(area.x, moved.x + if u == 0. { 20. } else { 0. });
            assert_eq!(area.y, moved.y + if v == 0. { 20. } else { 0. });
            assert_eq!(area.w, moved.w - if u == 0.5 { 0. } else { 20. });
            assert_eq!(area.h, moved.h - if v == 0.5 { 0. } else { 20. });
            a.routing_key(&Key::Named(NamedKey::Escape), false);
            a.mouse_up();
            assert_eq!(bounds(&a), moved);
        }
        a.mouse_move(moved.right() - 8., moved.bottom() - 8.);
        a.mouse_down();
        a.mouse_move(1500., 1000.);
        a.mouse_up();
        let enlarged = bounds(&a);
        assert_eq!((enlarged.right(), enlarged.bottom()), (1280., 800.));
        assert!(enlarged.w > 1050. && enlarged.h > 705.);
        assert_eq!(a.routing.as_ref().unwrap().canvas.pos, nodes);
        point(&mut a, &mut c, Hit::Close);
        a.mouse_down();
        a.mouse_up();
        assert!(a.routing.is_none());
        a.menu_item(
            crate::views::menus::OPTIONS_MENU,
            crate::views::menus::OPT_MIDI_ROUTING,
        );
        a.paint(&mut c, None);
        assert_eq!(bounds(&a), enlarged);
        let mut smaller = Canvas::new(1000, 625, 1.25).unwrap();
        a.paint(&mut smaller, None);
        let fit = bounds(&a);
        assert!(fit.right() <= 800. && fit.bottom() <= 500. && fit.x >= 0. && fit.y >= 0.);
        a.paint(&mut c, None);
        assert_eq!(bounds(&a), enlarged);
        a.mouse_move(enlarged.x + 1., enlarged.y + 1.);
        a.mouse_down();
        a.mouse_move(1600., 1000.);
        a.mouse_up();
        let small = bounds(&a);
        assert_eq!((small.w, small.h), (700., 395.));
        a.mouse_move(small.x + 80., small.y + 22.);
        a.mouse_down();
        a.mouse_move(-500., -200.);
        a.mouse_up();
        assert_eq!((bounds(&a).x, bounds(&a).y), (0., 0.));
        for page in [0, 1, 2, 3, 4, 5, 6] {
            point(&mut a, &mut c, Hit::Page(page));
            a.mouse_down();
            a.mouse_up();
            assert_eq!(a.routing.as_ref().unwrap().page, page);
        }
        assert!(a.state.project.midi_links.is_empty());
    }
    #[test]
    fn midi_workspace_graph_move_reopen_wire_and_arrange() {
        let (mut a, mut c) = setup();
        let src = Source::Device("Graph keys".into());
        let dst = Owner::Channel(1);
        point(&mut a, &mut c, Hit::Node(src.clone()));
        let initial = a.routing.as_ref().unwrap().canvas.pos[&src];
        a.mouse_down();
        a.mouse_move(a.mouse.0 + 25., a.mouse.1 + 23.);
        a.mouse_up();
        let moved = a.routing.as_ref().unwrap().canvas.pos[&src];
        assert_eq!(moved, (initial.0 + 25., initial.1 + 23.));
        point(&mut a, &mut c, Hit::Close);
        a.mouse_down();
        a.mouse_up();
        a.menu_item(
            crate::views::menus::OPTIONS_MENU,
            crate::views::menus::OPT_MIDI_ROUTING,
        );
        point(&mut a, &mut c, Hit::From(src.clone()));
        assert_eq!(a.routing.as_ref().unwrap().canvas.pos[&src], moved);
        a.mouse_down();
        point(&mut a, &mut c, Hit::Node(Source::Plugin(dst)));
        a.mouse_up();
        assert_eq!(a.state.project.midi_links.len(), 1);
        point(&mut a, &mut c, Hit::Arrange);
        a.mouse_down();
        a.mouse_up();
        a.paint(&mut c, None);
        let g = &a.routing.as_ref().unwrap().canvas;
        assert!(g.pos[&src].0 < g.pos[&Source::Plugin(dst)].0);
        let (x, y, u, v, _) = a.routing.as_ref().unwrap().wires[0];
        a.mouse_move((x + u) / 2., (y + v) / 2.);
        for _ in 0..2 {
            a.mouse_down();
            a.mouse_up();
        }
        assert!(a.routing.as_ref().unwrap().edit.is_some());
        a.routing_key(&Key::Named(NamedKey::Escape), false);
        a.routing_key(&Key::Character("z".into()), true);
        assert!(a.state.project.midi_links.is_empty());
        a.routing_key(&Key::Character("y".into()), true);
        assert_eq!(a.state.project.midi_links.len(), 1);
    }
    #[test]
    fn midi_workspace_diagnose_fix_and_undo() {
        let (mut a, mut c) = setup();
        crate::midi_cfg::Switch::Remote.set(true);
        let mut link = Link {
            from: Source::Device("Graph keys".into()),
            to: Owner::Channel(1),
            filter: Filter::default(),
        };
        link.filter.channel = 5;
        link.filter.transpose = 12;
        commit(&mut a, vec![link.clone()]).unwrap();
        point(&mut a, &mut c, Hit::Page(3));
        a.mouse_down();
        a.mouse_up();
        let send = |a: &mut App| {
            a.midi_events(vec![crate::midi_in::Ev { arrived: None,
                dev: "Graph keys".into(),
                msg: crate::midi_in::Msg::On {
                    ch: 2,
                    key: 48,
                    vel: 90,
                },
            }])
        };
        send(&mut a);
        assert_eq!(a.midi_play.trace[&0].2, 0);
        link.filter.channel = 0;
        point(&mut a, &mut c, Hit::Fix(0, link.filter));
        a.mouse_down();
        a.mouse_up();
        assert_eq!(a.state.project.midi_links, [link]);
        send(&mut a);
        assert_eq!(a.midi_play.trace[&0].2, 1);
        assert!(a.midi_play.lit().any(|v| v == (1, 60)));
        point(&mut a, &mut c, Hit::Undo);
        a.mouse_down();
        a.mouse_up();
        assert_eq!(a.state.project.midi_links[0].filter.channel, 5);
        assert!(a.midi_play.lit().next().is_none());
    }
}
