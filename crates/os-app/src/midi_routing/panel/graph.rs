// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use std::collections::{HashMap, HashSet, VecDeque};
type Point = (f32, f32);
const KEY: &str = "midi_graph_positions_v1";
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Layout {
    project: u64,
    positions: Vec<(Source, Point)>,
    pan: Point,
    zoom: f32,
}
fn saved() -> Vec<Layout> {
    crate::settings_file::get(KEY)
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}
#[derive(Default)]
pub(super) struct Graph {
    project: u64,
    pub(super) pos: HashMap<Source, Point>,
    outputs: HashSet<Source>,
    order: Vec<Source>,
    edges: Vec<(Source, Owner)>,
    area: Option<Rect>,
    pan: Point,
    zoom: f32,
    moving: Option<(Option<Source>, Point, Point)>,
    dirty: bool,
    manual: bool,
    focus: Option<Source>,
}
impl Graph {
    pub(super) fn new(s: &State, focus: Option<Source>) -> Self {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.path.hash(&mut h);
        if s.path.is_none() {
            for c in &s.project.channels {
                (c.index, &c.name).hash(&mut h);
            }
        }
        let project = h.finish();
        let mut g = Self {
            project,
            zoom: 1.,
            focus,
            ..Self::default()
        };
        if let Some(l) = saved().into_iter().find(|l| l.project == project) {
            g.pan = l.pan;
            g.zoom = l.zoom.clamp(0.35, 1.6);
            g.pos = l.positions.into_iter().collect();
            g.manual = !g.pos.is_empty();
        }
        g
    }
    pub(super) fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let mut list = saved();
        list.retain(|l| l.project != self.project);
        list.truncate(7);
        let positions = if self.manual {
            self.pos.iter().map(|(k, v)| (k.clone(), *v)).collect()
        } else {
            vec![]
        };
        list.push(Layout {
            project: self.project,
            positions,
            pan: self.pan,
            zoom: self.zoom,
        });
        if let Ok(v) = serde_json::to_string(&list) {
            crate::settings_file::write(KEY, &v);
        }
        self.dirty = false;
    }
    pub(super) fn reset(&mut self) {
        self.pos.clear();
        self.order.clear();
        self.pan = (0., 0.);
        self.zoom = 1.;
        self.manual = false;
        self.dirty = true;
    }
    fn update(&mut self, s: &State) {
        let mut nodes = sources(s);
        self.outputs = nodes.iter().cloned().collect();
        let mut seen = self.outputs.clone();
        let mut edges: Vec<_> = s
            .project
            .midi_links
            .iter()
            .map(|l| (l.from.clone(), l.to))
            .collect();
        edges.extend(
            patch::manual(&s.project)
                .into_iter()
                .map(|(a, d)| (Source::Plugin(a), d)),
        );
        for v in destinations(&s.project)
            .into_iter()
            .map(Source::Plugin)
            .chain(
                edges
                    .iter()
                    .flat_map(|(a, b)| [a.clone(), Source::Plugin(*b)]),
            )
        {
            if seen.insert(v.clone()) {
                nodes.push(v);
            }
        }
        if self.order == nodes && self.edges == edges {
            return;
        }
        self.order = nodes;
        self.edges = edges;
        if !self.manual {
            self.pos.clear();
        }
        self.pos.retain(|k, _| seen.contains(k));
        // Longest dependency depth for connected nodes. Cycles in imported
        // numbered ports remain reachable in the last column.
        let mut incoming = vec![0usize; self.order.len()];
        let mut next = vec![vec![]; self.order.len()];
        let index: HashMap<_, _> = self.order.iter().enumerate().map(|(i, k)| (k, i)).collect();
        for (src, dst) in &self.edges {
            let j = index[&Source::Plugin(*dst)];
            incoming[j] += 1;
            next[index[src]].push(j);
        }
        let mut depth = vec![0usize; self.order.len()];
        let mut q = VecDeque::new();
        let mut loose = vec![];
        for (i, &n) in incoming.iter().enumerate() {
            if n == 0 {
                if next[i].is_empty() {
                    loose.push(i)
                } else {
                    q.push_back(i)
                }
            }
        }
        let mut rows = vec![0usize; self.order.len() + 1];
        let mut layout = vec![];
        while let Some(i) = q.pop_front() {
            layout.push((i, depth[i]));
            for &j in &next[i] {
                depth[j] = depth[j].max(depth[i] + 1);
                incoming[j] -= 1;
                if incoming[j] == 0 {
                    q.push_back(j);
                }
            }
        }
        let last = layout.iter().map(|v| v.1 + 1).max().unwrap_or(0);
        layout.extend(
            incoming
                .iter()
                .enumerate()
                .filter(|(_, n)| **n != 0)
                .map(|(i, _)| (i, last)),
        );
        let columns = if self.area.is_some_and(|r| r.w < 740.) {
            2
        } else {
            3
        };
        layout.extend(loose.into_iter().enumerate().map(|(j, i)| (i, j % columns)));
        for (i, col) in layout {
            let k = &self.order[i];
            let x = 22. + col as f32 * 249.;
            let mut y = 20. + rows[col] as f32 * 78.;
            rows[col] += 1;
            if self.pos.contains_key(k) {
                continue;
            }
            if self.manual {
                while self
                    .pos
                    .values()
                    .any(|&(a, b)| (x - a).abs() < 190. && (y - b).abs() < 61.)
                {
                    y += 78.;
                }
            }
            self.pos.insert(k.clone(), (x, y));
        }
    }
    pub(super) fn find(&mut self, p: &Project, query: &str) -> bool {
        let term = query.trim().to_lowercase();
        self.focus = self
            .order
            .iter()
            .find(|k| source(p, k).to_lowercase().contains(&term))
            .cloned();
        self.focus.is_some()
    }
    fn node(&self, k: &Source) -> Rect {
        let (x, y) = self.pos[k];
        let a = self.area.unwrap();
        Rect::new(
            a.x + self.pan.0 + x * self.zoom,
            a.y + self.pan.1 + y * self.zoom,
            181. * self.zoom,
            55. * self.zoom,
        )
    }
    pub(super) fn inside(&self, (x, y): Point) -> bool {
        self.area.is_some_and(|r| r.contains(x, y))
    }
    pub(super) fn zoom(&mut self, point: Point, d: i16) {
        let Some(area) = self.area else { return };
        let z = (self.zoom * if d > 0 { 1.15 } else { 1. / 1.15 }).clamp(0.35, 1.6);
        let (x, y) = (point.0 - area.x, point.1 - area.y);
        self.pan = (
            x - (x - self.pan.0) * z / self.zoom,
            y - (y - self.pan.1) * z / self.zoom,
        );
        self.zoom = z;
        self.dirty = true;
    }
    pub(super) fn start(&mut self, k: Option<Source>, m: Point) {
        let pos = k.as_ref().map_or(self.pan, |v| self.pos[v]);
        self.moving = Some((k, m, pos));
    }
    pub(super) fn is_moving(&self) -> bool {
        self.moving.is_some()
    }
    pub(super) fn motion(&mut self, m: Point) {
        if let Some((k, a, b)) = &self.moving {
            let (dx, dy) = (m.0 - a.0, m.1 - a.1);
            if let Some(k) = k {
                self.pos
                    .insert(k.clone(), (b.0 + dx / self.zoom, b.1 + dy / self.zoom));
                self.manual = true;
            } else {
                self.pan = (b.0 + dx, b.1 + dy);
            }
            self.dirty = true;
        }
    }
    pub(super) fn finish(&mut self, cancel: bool) -> bool {
        let Some((k, _, b)) = self.moving.take() else {
            return false;
        };
        if cancel {
            if let Some(k) = k {
                self.pos.insert(k, b);
            } else {
                self.pan = b;
            }
        }
        true
    }
}
impl Panel {
    pub(crate) fn motion(&mut self, m: Point) {
        if !self.window.motion(m) {
            self.canvas.motion(m);
        }
    }
    pub(super) fn workspace(
        &mut self,
        c: &mut Canvas,
        s: &State,
        m: &crate::midi_play::Play,
        b: Rect,
    ) {
        let p = &s.project;
        let search = if self.search.is_empty() {
            "Find a node · Enter"
        } else {
            &self.search
        }
        .to_owned();
        button(
            self,
            c,
            rect(b.x, b.y, b.w - 360.),
            &search,
            Hit::Search,
            self.focus == Some(Focus::Search),
        );
        for (i, (label, h)) in [
            ("Arrange", Hit::Arrange),
            ("+ Instrument", Hit::Add),
            ("+ Hardware", Hit::Hardware),
            ("Map", Hit::Page(0)),
        ]
        .into_iter()
        .enumerate()
        {
            button(
                self,
                c,
                rect(b.right() - 355. + i as f32 * 90., b.y, 87.),
                label,
                h,
                false,
            );
        }
        let area = Rect::new(b.x, b.y + 35., b.w, b.h - 78.);
        let g = &mut self.canvas;
        g.area = Some(area);
        g.update(s);
        if let Some(k) = g.focus.take().filter(|k| g.pos.contains_key(k)) {
            let r = g.node(&k);
            g.pan.0 += area.cx() - r.cx();
            g.pan.1 += area.cy() - r.cy();
        }
        c.fill_rrect(area, 6., Color::rgb(0x101419));
        c.push_clip(area);
        for (j, (src, dst)) in self.canvas.edges.iter().enumerate() {
            let a = self.canvas.node(src);
            let d = self.canvas.node(&Source::Plugin(*dst));
            let (x, y, u, v) = (a.right(), a.cy(), d.x, d.cy());
            let direct = p.midi_links.get(j);
            let live = if direct.is_some() {
                self.live(m, j)
            } else {
                self.legacy.live(src, *dst)
            };
            let ink = if live {
                LIVE
            } else if direct.is_none() {
                WARM
            } else if direct.unwrap().filter.bypass {
                FIELD
            } else if self.selected == Some(j) {
                WHITE
            } else {
                BLUE
            };
            let t = if live || self.selected == Some(j) {
                3.
            } else {
                1.7
            };
            let mut line = |x, y, u, v| {
                c.line(x, y, u, v, t, ink);
                if direct.is_some() {
                    self.wires.push((x, y, u, v, j));
                }
            };
            if u > x + 20. {
                line(x, y, u, v);
            } else {
                let middle = if (y - v).abs() < a.h + 12. {
                    a.bottom().max(d.bottom()) + 10.
                } else {
                    (y + v) * 0.5
                };
                line(x, y, x + 12., y);
                line(x + 12., y, x + 12., middle);
                line(x + 12., middle, u - 12., middle);
                line(u - 12., middle, u - 12., v);
                line(u - 12., v, u, v);
            }
        }
        for k in &self.canvas.order {
            let r = self.canvas.node(k);
            let clipped = r.intersect(&area);
            if clipped.w <= 0. || clipped.h <= 0. {
                continue;
            }
            let input = match k {
                Source::Device(_) => None,
                Source::Plugin(o) => Some(*o),
            };
            let output = self.canvas.outputs.contains(k);
            let selected = self.from.as_ref() == Some(k) || input.is_some() && self.to == input;
            c.fill_rrect(r, 6., PANEL);
            c.stroke_rrect(r, 6., 1., if selected { LIVE } else { FIELD });
            self.hits.push((clipped, Hit::Node(k.clone())));
            let kind = match k {
                Source::Device(_) => "CONTROLLER",
                Source::Plugin(Owner::Effect(..)) => "EFFECT",
                _ if output => "INSTRUMENT",
                _ => "DESTINATION",
            };
            if r.h >= 39. {
                text(
                    c,
                    Rect::new(r.x + 6., r.y + 3., r.w - 12., 18.),
                    kind,
                    if selected { LIVE } else { SUB },
                    10,
                );
            }
            text(
                c,
                Rect::new(
                    r.x + 6.,
                    if r.h >= 39. { r.cy() - 7. } else { r.y },
                    r.w - 12.,
                    r.h.min(27.),
                ),
                &source(p, k),
                WHITE,
                (13. * self.canvas.zoom).clamp(9., 15.) as u16,
            );
            for (x, h, on) in [
                (r.x, input.map(Hit::To), input.is_some() && self.to == input),
                (
                    r.right(),
                    output.then(|| Hit::From(k.clone())),
                    self.from.as_ref() == Some(k),
                ),
            ] {
                if let Some(h) = h {
                    c.fill_rrect(
                        Rect::new(x - 5., r.cy() - 5., 10., 10.),
                        5.,
                        if on { LIVE } else { BLUE },
                    );
                    let hit = Rect::new(x - 12., r.cy() - 12., 24., 24.).intersect(&area);
                    if hit.w > 0. && hit.h > 0. {
                        self.hits.push((hit, h));
                    }
                }
            }
        }
        if let Some((_, pos)) = self.drag {
            c.line(pos.0, pos.1, self.mouse.0, self.mouse.1, 2., LIVE);
        }
        c.pop_clip();
        self.actions(c, p, b);
    }
}
