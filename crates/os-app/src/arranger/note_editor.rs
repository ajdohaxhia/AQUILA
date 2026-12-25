// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{
    Body, Form, Hit as ArrangerHit, PLAYERS, PlayerTab, generation, player_edit, workbench,
    workspace,
};
use crate::{
    app::{Action, App, Drag, State, Ui},
    dialog::DHit,
    piano::Lane,
};
use os_model::{Note, Pattern};
use os_ui::{Color, Rect};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Grid(u32, u32, usize, usize),
    Note(usize, bool),
    Velocity(usize),
    VelocityLane,
    Draw,
    Select,
    Snap,
    Zoom(i8),
    Fit,
    Pan(usize, u32, usize),
    Offset(usize),
    All,
    Delete,
    Erase(usize),
    Ruler(u32, u32),
    PitchZoom(i8, usize, usize, u16, u16),
    Shortcut(Shortcut),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Copy,
    Cut,
    Paste,
    Duplicate,
    Deselect,
    Invert,
    Random(bool),
    Color,
    Move(i32, i32, bool),
    Quantize(bool),
    Legato,
    Chop,
    Glue,
    DiscardLength,
    Mute(bool),
    ToggleSnap,
    Velocity(usize, i8),
    Span,
    Scroll(i8),
}
#[derive(Clone, Copy, Debug)]
enum Edit {
    Move(usize),
    Resize(usize),
    Velocity(usize),
    Marquee,
    Add,
    Pan(usize, u32, usize),
}
#[derive(Clone, Copy, Debug)]
struct Scene {
    rect: Rect,
    start: u32,
    end: u32,
    first: usize,
    rows: usize,
}
impl Scene {
    fn x(self, tick: u32) -> f32 {
        self.rect.x
            + (f64::from(tick) - f64::from(self.start)) as f32 * self.rect.w
                / (self.end - self.start) as f32
    }
    fn tick(self, x: f32) -> u32 {
        self.start
            + (((x - self.rect.x) / self.rect.w).clamp(0., 1.) * (self.end - self.start) as f32)
                .round() as u32
    }
    fn key(self, y: f32) -> u16 {
        let row = (((y - self.rect.y) / self.rect.h) * self.rows as f32)
            .floor()
            .clamp(0., self.rows.saturating_sub(1) as f32);
        (127 - self.first - row as usize) as u16
    }
    fn row_height(self) -> f32 {
        self.rect.h / self.rows as f32
    }
    fn note_rect(self, note: &Note, step: u32) -> Rect {
        let row = 127. - f32::from(note.key) - self.first as f32;
        let x = self.x(note.position);
        let width =
            self.x(note
                .position
                .saturating_add(if note.length == 0 { step } else { note.length }))
                - x;
        Rect::new(
            x,
            self.rect.y + self.row_height() * row + 1.,
            width.max(3.),
            (self.row_height() - 2.).max(1.),
        )
    }
}
#[derive(Debug)]
struct Gesture {
    edit: Edit,
    scene: Scene,
    origin: (f32, f32),
    at: (f32, f32),
    pattern: Pattern,
    selection: BTreeSet<usize>,
    velocity: Rect,
    additive: bool,
    delta: (i64, i32),
    limit: u32,
    moved: bool,
}
impl Gesture {
    fn length(&self, note: Note, step: u32) -> u32 {
        if note.length == 0 {
            step.min(self.limit.saturating_sub(note.position)).max(1)
        } else {
            note.length
        }
    }
    fn note(&self, index: usize, note: Note, step: u32) -> Note {
        if !self.selection.contains(&index) {
            return note;
        }
        let mut note = note;
        match self.edit {
            Edit::Move(_) => {
                note.position = (i64::from(note.position) + self.delta.0) as u32;
                note.key = (i32::from(note.key) + self.delta.1) as u16;
            }
            Edit::Resize(_) if self.delta.0 != 0 => {
                let length = self.length(note, step);
                note.length = (i64::from(length) + self.delta.0) as u32;
            }
            Edit::Velocity(_) if self.moved => {
                let value = (i32::from(note.velocity) + self.delta.1).clamp(1, 127) as u8;
                Lane::Velocity.set(&mut note, value);
            }
            _ => {}
        }
        note
    }
}
pub(super) struct View {
    context: Option<(usize, usize)>,
    pub(super) focused: bool,
    selected: BTreeSet<usize>,
    gesture: Option<Gesture>,
    marquee: bool,
    snap: usize,
    bars: usize,
    offset: Option<usize>,
    marker: Option<u32>,
    old_snap: usize,
    color: u8,
    row_height: f32,
}
impl Default for View {
    fn default() -> Self {
        Self {
            context: None,
            focused: false,
            selected: BTreeSet::new(),
            gesture: None,
            marquee: false,
            snap: 0,
            bars: 4,
            offset: None,
            marker: None,
            old_snap: 0,
            color: 0,
            row_height: 16.,
        }
    }
}
impl View {
    pub(super) fn reveal_selected_bar(&mut self) {
        self.offset = None;
    }
    pub(super) fn clear(&mut self) {
        self.focused = false;
        self.selected.clear();
        self.gesture = None;
    }
    fn context(&mut self, role: usize, section: usize) {
        if self.context != Some((role, section)) {
            self.clear();
            self.offset = None;
            self.marker = None;
            self.context = Some((role, section));
        }
    }
}
const SNAP: [(crate::playlist::Snap, &str); 4] = [
    (crate::playlist::Snap::Step, "Snap 1/16"),
    (crate::playlist::Snap::HalfBeat, "Snap 1/8"),
    (crate::playlist::Snap::Beat, "Snap 1/4"),
    (crate::playlist::Snap::None, "Snap off"),
];

fn step(view: &View, ppq: u16) -> u32 {
    SNAP[view.snap].0.ticks(u32::from(ppq), 256.).max(1)
}
fn snap_delta(delta: i64, step: u32) -> i64 {
    (delta as f64 / f64::from(step)).round() as i64 * i64::from(step)
}
fn section_bars(f: &Form) -> Vec<u32> {
    let (a, b) = f.cfg.ranges(f.bar)[f.section];
    let mut bars: Vec<_> = f
        .cfg
        .grid
        .lines(a, b, f.bar)
        .into_iter()
        .map(|t| t - a)
        .collect();
    if bars.is_empty() {
        bars.push(0);
    }
    bars.push(b.saturating_sub(a).max(1));
    bars
}
fn view_span(f: &Form, bars: &[u32]) -> (usize, usize) {
    let visible = f.notes.bars.min(bars.len() - 1);
    let offset = if f.notes.context == Some((f.edit_role, f.section)) {
        f.notes.offset
    } else {
        None
    };
    let first = offset
        .unwrap_or(f.bar_index as usize)
        .min(bars.len() - 1 - visible);
    (first, visible)
}
fn action(hit: Hit) -> Action {
    Action::Dlg(DHit::Arranger(ArrangerHit::Notes(hit)))
}
fn label(role: usize, key: u16) -> String {
    if role == 0 {
        let names = match key {
            35 | 36 => "Kick",
            37 => "Rim",
            38 | 40 => "Snare",
            39 => "Clap",
            41 | 43 => "Floor tom",
            42 => "Closed hat",
            44 => "Pedal hat",
            45 | 47 => "Mid tom",
            46 => "Open hat",
            48 | 50 => "High tom",
            49 | 57 => "Crash",
            51 | 59 => "Ride",
            52 => "China",
            53 => "Ride bell",
            54 => "Tambourine",
            55 => "Splash",
            56 => "Cowbell",
            _ => return crate::views::piano::key_name(i32::from(key)),
        };
        return names.into();
    }
    crate::views::piano::key_name(i32::from(key))
}
fn button(ui: &mut Ui, r: Rect, name: &str, hit: Hit, active: bool) {
    workspace::button(ui, r, name, ArrangerHit::Notes(hit), active);
}
pub(super) fn toolbar(ui: &mut Ui, r: Rect, f: &Form) {
    for (i, (name, hit, active)) in [
        ("Draw", Hit::Draw, !f.notes.marquee),
        ("Select", Hit::Select, f.notes.marquee),
        (SNAP[f.notes.snap].1, Hit::Snap, false),
        ("−", Hit::Zoom(-1), false),
        ("+", Hit::Zoom(1), false),
        ("Fit section", Hit::Fit, f.notes.bars == usize::MAX),
    ]
    .into_iter()
    .enumerate()
    {
        let spans = [
            (0., 0.17),
            (0.18, 0.36),
            (0.37, 0.60),
            (0.61, 0.69),
            (0.70, 0.78),
            (0.79, 1.),
        ];
        button(
            ui,
            workspace::col(r, spans[i].0, spans[i].1),
            name,
            hit,
            active,
        );
    }
}
pub(super) fn paint(ui: &mut Ui, area: Rect, s: &State, f: &Form, accent: Color) {
    let role = f.edit_role;
    let pattern = workspace::part(f, s, role, f.section);
    let notes = pattern.as_ref().map_or(&[][..], |p| p.notes.as_slice());
    let selected = if f.notes.context == Some((role, f.section)) {
        Some(&f.notes.selected)
    } else {
        None
    };
    let grid = workspace::row(area, 0.075, 0.76);
    let rows = (grid.h / f.notes.row_height).floor().clamp(3., 128.) as usize;
    let highest = notes
        .iter()
        .map(|n| n.key)
        .max()
        .unwrap_or(if role == 1 { 43 } else { 67 })
        .min(127) as usize;
    let lowest = notes
        .iter()
        .map(|n| n.key)
        .min()
        .unwrap_or(if role == 1 { 36 } else { 60 })
        .min(127) as usize;
    let top = if role == 0 {
        127 - (34 + rows).clamp(41, 53)
    } else {
        127usize.saturating_sub((highest + 2).min(lowest + rows - 2))
    };
    let first = f.lane_scroll[role].unwrap_or(top).min(128 - rows.min(128));
    let grid = workspace::scroll_list(
        ui,
        grid,
        super::ScrollList::Notes,
        first,
        rows.min(128),
        128,
    );
    let gutter = (area.w * 0.13).clamp(60., 110.);
    let body = Rect::new(grid.x + gutter, grid.y, (grid.w - gutter).max(1.), grid.h);
    let bars = section_bars(f);
    let (offset, visible) = view_span(f, &bars);
    let scene = Scene {
        rect: body,
        start: bars[offset],
        end: bars[offset + visible],
        first,
        rows: rows.min(128),
    };
    let unit = step(&f.notes, s.project.ppq);
    ui.hit(
        body,
        action(Hit::Grid(scene.start, scene.end, scene.first, scene.rows)),
        "Draw notes · Ctrl-drag to select · Shift-wheel to scroll bars",
    );
    for i in 0..scene.rows {
        let key = (127 - first - i) as u16;
        let row = Rect::new(
            grid.x,
            body.y + scene.row_height() * i as f32,
            grid.w,
            scene.row_height(),
        );
        let dark = crate::views::piano::is_black(i32::from(key));
        let color = ui.t.sunken.mix(ui.t.button, if dark { 0.06 } else { 0.28 });
        ui.c.fill_rect(row, color);
        ui.c.line(
            row.x,
            row.bottom(),
            row.right(),
            row.bottom(),
            1.,
            color.mix(ui.t.text, 0.12),
        );
        let name = Rect::new(row.x, row.y, gutter, row.h);
        workspace::text(ui, name, &label(role, key), ui.t.text, 12, false);
        if role == 0 {
            ui.hit(
                name,
                Action::Dlg(DHit::Arranger(ArrangerHit::HitDrum(key))),
                "Audition drum",
            );
        }
    }
    let lane = Rect::new(body.x, area.y + area.h * 0.78, body.w, area.h * 0.155);
    ui.c.fill_rect(lane, ui.t.sunken);
    ui.hit(
        lane,
        action(Hit::VelocityLane),
        "Drag a velocity bar to edit a note or selected notes",
    );
    workspace::text(
        ui,
        Rect::new(area.x, lane.y, gutter, lane.h),
        "Velocity",
        ui.t.text,
        12,
        true,
    );
    for (i, pair) in bars.windows(2).enumerate().skip(offset).take(visible) {
        let x = scene.x(pair[0]);
        let ruler = Rect::new(x, area.y, (scene.x(pair[1]) - x).max(1.), body.y - area.y);
        ui.hit(
            ruler,
            action(Hit::Ruler(pair[0], pair[1])),
            "Set the note paste position",
        );
        workspace::text(
            ui,
            Rect::new(x, area.y, (scene.x(pair[1]) - x).max(1.), body.y - area.y),
            &(i + 1).to_string(),
            ui.t.text,
            12,
            true,
        );
        ui.c.line(
            x,
            body.y,
            x,
            lane.bottom(),
            1.,
            ui.t.text.mix(ui.t.sunken, 0.47),
        );
        let start = pair[0];
        let stride = unit.max(u32::from(s.project.ppq).max(1) / 4);
        for tick in (start + stride..pair[1]).step_by(stride as usize) {
            let at = scene.x(tick);
            if scene.x(tick + stride) - at >= 4. {
                ui.c.line(
                    at,
                    body.y,
                    at,
                    body.bottom(),
                    1.,
                    ui.t.text.mix(ui.t.sunken, 0.21),
                );
            }
        }
    }
    if notes.is_empty() && f.needs_score {
        workspace::text(ui, body, "Preparing the section…", ui.t.text, 13, false);
    }
    let gesture = f.notes.gesture.as_ref();
    for (i, &note) in notes.iter().enumerate() {
        let note = gesture.map_or(note, |g| g.note(i, note, unit));
        let chosen = selected.is_some_and(|set| set.contains(&i));
        let ink = if chosen {
            accent.mix(ui.t.text, 0.42)
        } else {
            accent
        };
        if (scene.start..scene.end).contains(&note.position) {
            let x = scene.x(note.position);
            let value = Lane::Velocity.get(&note);
            let h = lane.h * f32::from(value) / 127.;
            let rect = Rect::new(x, lane.bottom() - h, 5., h).intersect(&lane);
            ui.c.fill_rect(rect, ink);
            ui.hit(
                Rect::new(x - 2., lane.y, 9., lane.h).intersect(&lane),
                action(Hit::Velocity(i)),
                format!("Velocity {value}"),
            );
        }
        let rect = scene.note_rect(&note, unit).intersect(&body);
        if rect.w <= 0. || rect.h <= 0. {
            continue;
        }
        ui.c.fill_rrect(
            rect,
            2.,
            if note.muted() {
                ink.mix(ui.t.sunken, 0.65)
            } else {
                ink
            },
        );
        ui.hit(
            rect,
            action(Hit::Note(i, false)),
            format!(
                "{} · drag to move · Shift-click to select",
                label(role, note.key)
            ),
        );
        if rect.w >= 7. && scene.x(note.position.saturating_add(note.length.max(1))) <= body.right()
        {
            let edge = Rect::new(rect.right() - 4., rect.y, 4., rect.h);
            ui.c.fill_rect(edge, ink.mix(ui.t.sunken, 0.32));
            ui.hit(edge, action(Hit::Note(i, true)), "Drag note end to resize");
        }
    }
    if let Some(g) = gesture.filter(|g| matches!(g.edit, Edit::Marquee) && g.moved) {
        let rect = box_from(g.origin, g.at).intersect(&body);
        ui.c.fill_rect(rect, accent.with_alpha(45));
        ui.c.stroke_rrect(rect, 1., 1., accent);
    }
    if let Some(at) = f.notes.marker.filter(|at| {
        f.notes.context == Some((role, f.section)) && (scene.start..scene.end).contains(at)
    }) {
        let x = scene.x(at);
        ui.c.line(x, area.y, x, lane.bottom(), 1., accent);
    }
    let (start, _) = f.cfg.ranges(f.bar)[f.section];
    if let Some(at) = f
        .preview_tick
        .or(f.host_tick)
        .and_then(|at| at.checked_sub(start))
        .filter(|at| (scene.start..scene.end).contains(at))
    {
        let x = scene.x(at);
        ui.c.line(x, body.y, x, lane.bottom(), 1.4, ui.t.text);
    }
    let rail = Rect::new(
        body.x,
        area.y + area.h * 0.95,
        body.w,
        (area.h * 0.05).max(7.),
    );
    ui.c.fill_rrect(rail, 2., ui.t.sunken);
    let count = bars.len() - 1;
    let travel = (rail.w - 16.).max(1.) / count as f32;
    let thumb = Rect::new(
        rail.x + offset as f32 * travel,
        rail.y,
        16. + visible as f32 * travel,
        rail.h,
    );
    ui.c.fill_rrect(thumb.inset(1.), 2., ui.t.button.mix(accent, 0.48));
    if visible < count {
        ui.hit(
            Rect::new(rail.x, rail.y, thumb.x - rail.x, rail.h),
            action(Hit::Offset(offset.saturating_sub(visible))),
            "Scroll back",
        );
        ui.hit(
            Rect::new(
                thumb.right(),
                rail.y,
                (rail.right() - thumb.right()).max(0.),
                rail.h,
            ),
            action(Hit::Offset((offset + visible).min(count - visible))),
            "Scroll forward",
        );
        ui.hit(
            thumb,
            action(Hit::Pan(
                offset,
                (1000. / travel).round() as u32,
                count - visible,
            )),
            "Drag to scroll notes",
        );
    }
}
fn box_from(a: (f32, f32), b: (f32, f32)) -> Rect {
    Rect::new(
        a.0.min(b.0),
        a.1.min(b.1),
        (a.0 - b.0).abs(),
        (a.1 - b.1).abs(),
    )
}

pub(crate) fn enabled(f: &Form) -> bool {
    f.independent && !f.cfg.no_parts && crate::workspace_visibility::shown(super::NOTES_VISIBLE)
}

fn form_mut(app: &mut App) -> Option<&mut Form> {
    match app.state.dialogs.last_mut().map(|m| &mut m.body) {
        Some(Body::Arranger(f)) if enabled(f) => Some(f),
        _ => None,
    }
}

pub(crate) fn press(app: &mut App, hit: Hit) {
    let source = app.hits.iter().rev().find_map(|h| match h.action {
        Action::Dlg(DHit::Arranger(ArrangerHit::Notes(Hit::Grid(start, end, first, rows)))) => {
            Some(Scene {
                rect: h.rect,
                start,
                end,
                first,
                rows,
            })
        }
        _ => None,
    });
    let velocity = app
        .hits
        .iter()
        .rev()
        .find(|h| h.action == action(Hit::VelocityLane))
        .map(|h| h.rect);
    let at = app.mouse;
    let (shift, ctrl) = (app.shift, app.ctrl);
    let Some(mut modal) = app.state.dialogs.pop() else {
        return;
    };
    let started = if let Body::Arranger(f) = &mut modal.body
        && enabled(f)
        && f.player_tab == PlayerTab::Edit
        && !f.menu_open()
        && let (Some(scene), Some(velocity)) = (source, velocity)
    {
        begin(f, &app.state, hit, scene, velocity, at, shift, ctrl)
    } else {
        false
    };
    app.state.dialogs.push(modal);
    if started {
        app.drag = Some(Drag::ArrangerNotes);
    }
    app.invalidate();
}

fn begin(
    f: &mut Form,
    s: &State,
    hit: Hit,
    scene: Scene,
    velocity: Rect,
    at: (f32, f32),
    shift: bool,
    ctrl: bool,
) -> bool {
    f.notes.context(f.edit_role, f.section);
    f.notes.focused = true;
    if f.needs_score && f.draft.is_none() {
        f.message = "Preparing the section…".into();
        return false;
    }
    let pattern = workspace::part(f, s, f.edit_role, f.section)
        .map(|p| p.into_owned())
        .unwrap_or_default();
    let edit = match hit {
        Hit::Grid(..) if ctrl || f.notes.marquee => Edit::Marquee,
        Hit::Grid(..) => {
            f.notes.selected.clear();
            Edit::Add
        }
        Hit::Note(i, _) | Hit::Velocity(i) if i >= pattern.notes.len() => return false,
        Hit::Note(i, _) | Hit::Velocity(i) if shift => {
            if !f.notes.selected.remove(&i) {
                f.notes.selected.insert(i);
            }
            return false;
        }
        Hit::Note(i, length) => {
            if length {
                Edit::Resize(i)
            } else {
                Edit::Move(i)
            }
        }
        Hit::Velocity(i) => Edit::Velocity(i),
        Hit::Pan(offset, scale, limit) => Edit::Pan(offset, scale, limit),
        _ => return false,
    };
    if let Edit::Move(i) | Edit::Resize(i) | Edit::Velocity(i) = edit {
        f.notes.color = pattern.notes[i].group & 0x0f;
        if !f.notes.selected.contains(&i) {
            f.notes.selected = BTreeSet::from([i]);
        }
    }
    let limit = *section_bars(f).last().unwrap();
    f.notes.gesture = Some(Gesture {
        edit,
        scene,
        origin: at,
        at,
        pattern,
        selection: f.notes.selected.clone(),
        velocity,
        moved: false,
        additive: shift,
        delta: (0, 0),
        limit,
    });
    true
}

pub(crate) fn motion(app: &mut App, at: (f32, f32)) {
    let bypass = app.alt;
    let ppq = app.state.project.ppq;
    let Some(f) = form_mut(app) else { return };
    let unit = if bypass { 1 } else { step(&f.notes, ppq) };
    let Some(g) = &mut f.notes.gesture else {
        return;
    };
    g.at = at;
    let (dx, dy) = (at.0 - g.origin.0, at.1 - g.origin.1);
    g.moved |= dx.abs().max(dy.abs()) > 2.;
    if !g.moved {
        return;
    }
    // Preserve a note's offset from the grid when moving or resizing it.
    let dt = snap_delta(
        (dx * (g.scene.end - g.scene.start) as f32 / g.scene.rect.w).round() as i64,
        unit,
    );
    let selected = || g.selection.iter().filter_map(|&i| g.pattern.notes.get(i));
    g.delta = match g.edit {
        Edit::Move(_) => {
            let first = selected().map(|n| n.position).min().unwrap_or(0);
            let last = selected()
                .map(|n| n.position.saturating_add(n.length.max(1)).min(g.limit))
                .max()
                .unwrap_or(g.limit);
            let bottom = selected().map(|n| n.key).min().unwrap_or(0);
            let top = selected().map(|n| n.key).max().unwrap_or(127).min(127);
            let dk = ((-dy / g.scene.row_height()).round() as i32)
                .clamp(-i32::from(bottom), 127 - i32::from(top));
            (dt.clamp(-i64::from(first), i64::from(g.limit - last)), dk)
        }
        Edit::Resize(_) => {
            let lo = selected()
                .map(|n| 1 - i64::from(g.length(*n, unit)))
                .max()
                .unwrap_or(0);
            let hi = selected()
                .map(|n| i64::from(g.limit) - i64::from(n.position) - i64::from(g.length(*n, unit)))
                .min()
                .unwrap_or(0);
            (dt.clamp(lo.min(hi), hi), 0)
        }
        Edit::Velocity(i) => {
            let value = (127. * (g.velocity.bottom() - at.1) / g.velocity.h)
                .round()
                .clamp(1., 127.) as i32;
            (0, value - i32::from(g.pattern.notes[i].velocity))
        }
        Edit::Pan(offset, scale, limit) => {
            f.notes.offset = Some(
                offset
                    .saturating_add_signed((dx * scale as f32 / 1000.).round() as isize)
                    .min(limit),
            );
            (0, 0)
        }
        Edit::Add | Edit::Marquee => (0, 0),
    };
    app.invalidate();
}

pub(crate) fn finish(app: &mut App) {
    let at = app.mouse;
    motion(app, at);
    let Some(mut modal) = app.state.dialogs.pop() else {
        return;
    };
    if let Body::Arranger(f) = &mut modal.body
        && let Some(g) = f.notes.gesture.take()
    {
        let unit = step(&f.notes, app.state.project.ppq);
        let mut next = None;
        match g.edit {
            Edit::Marquee => {
                if !g.additive {
                    f.notes.selected.clear();
                }
                if g.moved {
                    let bounds = box_from(g.origin, g.at).intersect(&g.scene.rect);
                    f.notes
                        .selected
                        .extend(g.pattern.notes.iter().enumerate().filter_map(|(i, n)| {
                            let overlap = g.scene.note_rect(n, unit).intersect(&bounds);
                            (overlap.w > 0. && overlap.h > 0.).then_some(i)
                        }));
                }
            }
            Edit::Add if !g.moved && g.scene.rect.contains(at.0, at.1) => {
                let mut pattern = g.pattern;
                let tick = g.scene.tick(at.0).min(g.limit - 1);
                let bar = section_bars(f)
                    .into_iter()
                    .take_while(|&a| a <= tick)
                    .last()
                    .unwrap_or(0);
                let start = (bar + (tick - bar) / unit * unit).min(g.limit - 1);
                let len = unit.max(u32::from(app.state.project.ppq) / 4);
                f.notes.selected = BTreeSet::from([pattern.notes.len()]);
                pattern.notes.push(Note {
                    key: g.scene.key(at.1),
                    length: len.min(g.limit - start),
                    ..Note::step(0, start)
                });
                next = Some(pattern);
            }
            Edit::Move(_) | Edit::Resize(_) | Edit::Velocity(_) if g.moved && g.delta != (0, 0) => {
                let mut pattern = g.pattern.clone();
                for &i in &g.selection {
                    if let Some(note) = pattern.notes.get_mut(i) {
                        *note = g.note(i, *note, unit);
                    }
                }
                next = Some(pattern);
            }
            _ => {}
        }
        if let Some(pattern) = next {
            report_stage(app, f, pattern);
        }
    }
    app.state.dialogs.push(modal);
    app.invalidate();
}

fn report_stage(app: &mut App, f: &mut Form, pattern: Pattern) {
    if let Err(e) = stage(app, f, pattern) {
        f.notes.selected.clear();
        f.message = e;
    }
}

fn stage(app: &mut App, f: &mut Form, mut pattern: Pattern) -> Result<(), String> {
    let role = f.edit_role;
    let section = f.section;
    if f.worker.is_some() || f.analysis_error.is_some() {
        return Err("Finish reading the guide before editing its part.".into());
    }
    if f.origin != app.state.project.arrangement().map_or(0, |a| a.number) {
        return Err("Reopen the Arranger for this Playlist.".into());
    }
    if f.cfg.detached.contains(&(section, role)) {
        return Err("This part was unlinked. Edit its clip in the Playlist.".into());
    }
    let (a, b) = f.cfg.ranges(f.bar)[section];
    player_edit::slice(&mut pattern, 0, b - a);
    let prior = f.section_state();
    f.touched
        .retain(|(index, e)| *index != section || e.role != role);
    player_edit::normalize(&mut f.cfg, &app.state.project, section, role);
    let target = &mut f.cfg.sections[section];
    target.repeat_cycle = None;
    target.direction.follow_harmony = false;
    target.held[role] = Some(pattern);
    target.drum_source = None;
    target.direction.keep[role] = true;
    target.direction.edits.retain(|e| e.role != role);
    target.mask |= 1 << role;
    f.cfg.mask |= 1 << role;
    let draft = match generation(app, f) {
        Ok(draft) => draft,
        Err(e) => {
            f.cfg = prior.cfg;
            f.touched = prior.touched;
            return Err(e);
        }
    };
    let resume = f.preview_tick.or(f.preview_from);
    f.remember_edit(prior);
    f.draft = Some(draft);
    f.previous = None;
    f.index_draft();
    f.needs_score = false;
    f.message = "Notes edited · Apply to save".into();
    super::drafts::save(app, f);
    if let Some(at) = resume {
        workbench::stop(app, f);
        if let Ok(start) = super::play_from(app, f, f.draft.as_ref().unwrap(), Some(at)) {
            f.preview_from = Some(start);
        }
    }
    Ok(())
}

pub(super) fn command(app: &mut App, f: &mut Form, hit: Hit) {
    if !enabled(f) || f.player_tab != PlayerTab::Edit {
        return;
    }
    f.notes.context(f.edit_role, f.section);
    f.notes.focused = true;
    let bars = section_bars(f);
    let (offset, visible) = view_span(f, &bars);
    let total = bars.len() - 1;
    match hit {
        Hit::Draw | Hit::Select => {
            f.notes.marquee = hit == Hit::Select;
            f.notes.focused = true;
        }
        Hit::Snap => f.notes.snap = (f.notes.snap + 1) % SNAP.len(),
        Hit::Fit => {
            f.notes.bars = usize::MAX;
            f.notes.offset = Some(0);
        }
        Hit::Zoom(dir) => {
            f.notes.bars = if dir > 0 {
                visible.div_ceil(2)
            } else {
                visible.saturating_mul(2).min(total)
            };
            let fraction = app
                .hits
                .iter()
                .rev()
                .find(|h| {
                    matches!(
                        h.action,
                        Action::Dlg(DHit::Arranger(ArrangerHit::Notes(Hit::Grid(..))))
                    )
                })
                .filter(|h| h.rect.contains(app.mouse.0, app.mouse.1))
                .map_or(0., |h| (app.mouse.0 - h.rect.x) / h.rect.w);
            let shift = ((visible as f32 - f.notes.bars as f32) * fraction).round() as isize;
            f.notes.offset = Some(
                offset
                    .saturating_add_signed(shift)
                    .min(total - f.notes.bars),
            );
        }
        Hit::Offset(n) => f.notes.offset = Some(n.min(total - visible)),
        Hit::Ruler(a, b) => {
            if let Some(rect) = app
                .hits
                .iter()
                .rev()
                .find(|h| h.action == action(hit))
                .map(|h| h.rect)
            {
                let fraction = ((app.mouse.0 - rect.x) / rect.w).clamp(0., 1.);
                let unit = step(&f.notes, app.state.project.ppq);
                let delta = (fraction * (b - a) as f32) as u32;
                f.notes.marker = Some(a + ((delta / unit) * unit).min(b - a - 1));
            }
            f.notes.focused = true;
        }
        Hit::Shortcut(cmd) => shortcut(app, f, cmd, &bars),
        Hit::PitchZoom(dir, first, rows, height, fraction) => {
            f.notes.row_height = (f.notes.row_height
                * crate::piano::ROW_ZOOM_STEP.powi(i32::from(dir)))
            .clamp(8., 40.);
            let new_rows = (f32::from(height) / f.notes.row_height)
                .floor()
                .clamp(3., 128.) as usize;
            let share = f32::from(fraction) / 1000.;
            let anchor = first + (rows as f32 * share).floor() as usize;
            f.lane_scroll[f.edit_role] = Some(
                anchor
                    .saturating_sub((new_rows as f32 * share).floor() as usize)
                    .min(128 - new_rows),
            );
        }
        Hit::All => {
            if let Some(part) = workspace::part(f, &app.state, f.edit_role, f.section) {
                f.notes.selected = part
                    .notes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, n)| (n.position < bars[total]).then_some(i))
                    .collect();
            }
        }
        Hit::Delete | Hit::Erase(_) => {
            let Some(mut part) =
                workspace::part(f, &app.state, f.edit_role, f.section).map(|p| p.into_owned())
            else {
                return;
            };
            let before = part.notes.len();
            let mut i = 0;
            part.notes.retain(|_| {
                let erase = if let Hit::Erase(index) = hit {
                    i == index
                } else {
                    f.notes.selected.contains(&i)
                };
                i += 1;
                !erase
            });
            if part.notes.len() != before {
                f.notes.selected.clear();
                report_stage(app, f, part);
            }
        }
        _ => {}
    }
}

pub(crate) fn wheel(app: &mut App, dx: f32, dy: f32, shift: bool, ctrl: bool) -> bool {
    let at = app.mouse;
    let alt = app.alt;
    let area = app.top_hit(at.0, at.1).and_then(|h| match h.action {
        Action::Dlg(DHit::Arranger(ArrangerHit::Notes(hit))) => Some(hit),
        _ => None,
    });
    let grid = app.hits.iter().rev().find_map(|h| match h.action {
        Action::Dlg(DHit::Arranger(ArrangerHit::Notes(Hit::Grid(_, _, first, rows))))
            if h.rect.contains(at.0, at.1) =>
        {
            Some((h.rect, first, rows))
        }
        _ => None,
    });
    let Some(f) = form_mut(app) else {
        return false;
    };
    if f.menu_open()
        || !(grid.is_some()
            || matches!(
                area,
                Some(Hit::Ruler(..) | Hit::Velocity(..) | Hit::VelocityLane)
            ))
        || !(ctrl || alt || shift || dx.abs() > dy.abs())
    {
        return false;
    }
    if f.notes.gesture.is_some() {
        return true;
    }
    let delta = if dx.abs() > dy.abs() { dx } else { dy };
    if delta == 0. {
        return true;
    }
    let dir = if delta > 0. { 1 } else { -1 };
    let hit = match (ctrl, alt, area, grid) {
        (true, _, _, _) | (_, true, Some(Hit::Ruler(..)), _) => Hit::Zoom(dir),
        (_, true, Some(Hit::Note(i, _)), _) => Hit::Shortcut(Shortcut::Velocity(i, dir)),
        (_, true, _, Some((rect, first, rows))) => Hit::PitchZoom(
            dir,
            first,
            rows,
            rect.h.round() as u16,
            (((at.1 - rect.y) / rect.h).clamp(0., 1.) * 1000.).round() as u16,
        ),
        _ => {
            let (offset, _) = view_span(f, &section_bars(f));
            Hit::Offset(offset.saturating_add_signed(-isize::from(dir)))
        }
    };
    super::command(app, ArrangerHit::Notes(hit));
    true
}

pub(crate) fn cancel(app: &mut App) -> bool {
    let active = matches!(app.drag, Some(Drag::ArrangerNotes));
    let Some(f) = form_mut(app) else {
        return false;
    };
    if !active && (!f.notes.focused || f.notes.selected.is_empty()) {
        return false;
    }
    if active {
        f.notes.gesture = None;
        app.drag = None;
    } else {
        f.notes.clear();
    }
    app.invalidate();
    true
}

pub(crate) fn cursor(app: &App) -> Option<crate::app::Cursor> {
    use crate::{app::Cursor, playlist::PlTool, playlist_tools};
    if matches!(app.drag, Some(Drag::ArrangerNotes)) {
        let Some(Body::Arranger(f)) = app.state.dialogs.last().map(|m| &m.body) else {
            return None;
        };
        return match f.notes.gesture.as_ref()?.edit {
            Edit::Move(_) => Some(Cursor::Playlist(PlTool::Draw, playlist_tools::GRABBING)),
            Edit::Resize(_) => Some(Cursor::EwResize),
            Edit::Velocity(_) => Some(Cursor::NsResize),
            _ => None,
        };
    }
    if app.drag.is_some() {
        return None;
    }
    match app.top_hit(app.mouse.0, app.mouse.1).map(|h| &h.action) {
        Some(Action::Dlg(DHit::Arranger(ArrangerHit::Notes(Hit::Note(_, true))))) => {
            Some(Cursor::EwResize)
        }
        Some(Action::Dlg(DHit::Arranger(ArrangerHit::Notes(Hit::Note(_, false))))) => {
            Some(Cursor::Playlist(PlTool::Draw, playlist_tools::GRAB))
        }
        Some(Action::Dlg(DHit::Arranger(ArrangerHit::Notes(Hit::Velocity(_))))) => {
            Some(Cursor::NsResize)
        }
        _ => None,
    }
}

pub(crate) fn keyboard(app: &mut App, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
    use winit::keyboard::{Key, NamedKey::*};
    let shift = app.shift;
    if app.repeat && !crate::piano_tools::repeats(key, ctrl, alt, shift) {
        return true;
    }
    let hit = if let Some(dir) = crate::piano_tools::zoom_direction(key, ctrl, alt, shift) {
        Hit::Zoom(dir)
    } else {
        let cmd = match key {
            Key::Named(Delete) if !ctrl && !alt => {
                super::command(app, ArrangerHit::Notes(Hit::Delete));
                return true;
            }
            Key::Named(Backspace) if !ctrl && !alt => Shortcut::ToggleSnap,
            Key::Named(Enter) if ctrl && !alt && !shift => Shortcut::Span,
            Key::Named(ArrowLeft | ArrowRight) => {
                let dir = if *key == Key::Named(ArrowLeft) { -1 } else { 1 };
                match (ctrl, alt, shift) {
                    (true, false, true) => Shortcut::Move(dir, 0, true),
                    (false, true, false) => Shortcut::Move(dir, 0, false),
                    (false, false, true) => Shortcut::Move(dir, 0, false),
                    (false, false, false) => Shortcut::Scroll(dir as i8),
                    _ => return false,
                }
            }
            Key::Named(ArrowUp | ArrowDown) if !alt && (ctrl ^ shift) => {
                let dir = if *key == Key::Named(ArrowUp) { 1 } else { -1 };
                Shortcut::Move(0, dir * if ctrl { 12 } else { 1 }, false)
            }
            Key::Character(c) => match (c.to_ascii_lowercase().as_str(), ctrl, alt, shift) {
                ("a", true, false, false) => {
                    super::command(app, ArrangerHit::Notes(Hit::All));
                    return true;
                }
                ("z", true, false, _) | ("y", true, false, false) => {
                    super::command(
                        app,
                        if shift || c.eq_ignore_ascii_case("y") {
                            ArrangerHit::RedoSection
                        } else {
                            ArrangerHit::UndoSection
                        },
                    );
                    return true;
                }
                ("c", true, false, false) => Shortcut::Copy,
                ("x", true, false, false) => Shortcut::Cut,
                ("v", true, false, false) => Shortcut::Paste,
                ("b", true, false, false) => Shortcut::Duplicate,
                ("d", true, false, false) => Shortcut::Deselect,
                ("d", false, false, false) if !app.typing_on() => {
                    if crate::prefs::text("piano_d_duplicate").as_deref() == Some("0") {
                        super::command(app, ArrangerHit::Notes(Hit::Delete));
                        return true;
                    } else {
                        Shortcut::Duplicate
                    }
                }
                ("p", false, false, false) => {
                    super::command(app, ArrangerHit::Notes(Hit::Draw));
                    return true;
                }
                ("e", false, false, false) => {
                    super::command(app, ArrangerHit::Notes(Hit::Select));
                    return true;
                }
                ("i", false, false, true) => Shortcut::Invert,
                ("r", false, false, true) => Shortcut::Random(false),
                ("m", false, false, true) => Shortcut::Random(true),
                ("c", false, false, true) => Shortcut::Color,
                ("q", true, false, false) => Shortcut::Quantize(false),
                ("q", false, false, true) => Shortcut::Quantize(true),
                ("l", true, false, false) => Shortcut::Legato,
                ("u", true, false, false) => Shortcut::Chop,
                ("g", true, false, false) => Shortcut::Glue,
                ("d", false, false, true) => Shortcut::DiscardLength,
                ("m", false, true, _) => Shortcut::Mute(!shift),
                _ => return false,
            },
            _ => return false,
        };
        let single_tick = alt && matches!(key, Key::Named(ArrowLeft | ArrowRight));
        let cmd = if single_tick && let Shortcut::Move(dir, dk, wrap) = cmd {
            Shortcut::Move(dir.saturating_mul(2), dk, wrap)
        } else {
            cmd
        };
        Hit::Shortcut(cmd)
    };
    super::command(app, ArrangerHit::Notes(hit));
    true
}

fn shortcut(app: &mut App, f: &mut Form, cmd: Shortcut, bars: &[u32]) {
    use crate::piano_tools as piano;
    let end = *bars.last().unwrap();
    let unit = step(&f.notes, app.state.project.ppq);
    match cmd {
        Shortcut::ToggleSnap => {
            if f.notes.snap == SNAP.len() - 1 {
                f.notes.snap = f.notes.old_snap;
            } else {
                f.notes.old_snap = f.notes.snap;
                f.notes.snap = SNAP.len() - 1;
            }
            return;
        }
        Shortcut::Scroll(dir) => {
            let (offset, visible) = view_span(f, bars);
            f.notes.offset = Some(
                offset
                    .saturating_add_signed(isize::from(dir))
                    .min(bars.len() - 1 - visible),
            );
            return;
        }
        Shortcut::Deselect => {
            f.notes.selected.clear();
            return;
        }
        _ => {}
    }
    let mut part = workspace::part(f, &app.state, f.edit_role, f.section)
        .map(|p| p.into_owned())
        .unwrap_or_default();
    let candidates: Vec<usize> = (0..part.notes.len())
        .filter(|&i| part.notes[i].position < end)
        .collect();
    let explicit = !f.notes.selected.is_empty();
    let targets: BTreeSet<usize> = candidates
        .iter()
        .copied()
        .filter(|i| !explicit || f.notes.selected.contains(i))
        .collect();
    let selected: Vec<Note> = targets.iter().map(|&i| part.notes[i]).collect();
    let before = part.notes.clone();
    match cmd {
        Shortcut::Invert => {
            f.notes.selected = candidates
                .into_iter()
                .filter(|i| !f.notes.selected.contains(i))
                .collect();
            return;
        }
        Shortcut::Color => {
            f.notes.selected = candidates
                .into_iter()
                .filter(|&i| part.notes[i].group & 0x0f == f.notes.color)
                .collect();
            return;
        }
        Shortcut::Random(half) => {
            if candidates.is_empty() {
                return;
            }
            let rng = &mut app.state.piano.rng;
            let one = candidates[(piano::next(rng) % candidates.len() as u64) as usize];
            f.notes.selected = if half {
                candidates
                    .into_iter()
                    .filter(|_| piano::next(rng) & 1 != 0)
                    .collect()
            } else {
                BTreeSet::new()
            };
            if f.notes.selected.is_empty() {
                f.notes.selected.insert(one);
            }
            return;
        }
        Shortcut::Span => {
            if explicit && let Some(at) = selected.iter().map(|n| n.position).min() {
                f.notes.marker = Some(at);
                let first = bars.partition_point(|&b| b <= at).saturating_sub(1);
                f.notes.offset = Some(first);
            }
            return;
        }
        Shortcut::Copy | Shortcut::Cut => {
            if selected.is_empty() || (cmd == Shortcut::Cut && !explicit) {
                return;
            }
            app.state.piano.clipboard = selected;
            if cmd == Shortcut::Copy {
                f.message = "Notes copied".into();
                return;
            }
            retain_other_notes(&mut part, &targets);
            f.notes.selected.clear();
        }
        Shortcut::Paste | Shortcut::Duplicate => {
            let clip = if cmd == Shortcut::Paste {
                &app.state.piano.clipboard
            } else {
                &selected
            };
            let Some(first) = clip.iter().map(|n| n.position).min() else {
                return;
            };
            let mut at = if cmd == Shortcut::Duplicate {
                clip.iter()
                    .map(|n| n.position.saturating_add(n.length.max(unit)))
                    .max()
                    .unwrap_or(first)
            } else {
                f.notes
                    .marker
                    .unwrap_or_else(|| bars.get(f.bar_index as usize).copied().unwrap_or(0))
            };
            if cmd == Shortcut::Paste
                && part.notes.iter().enumerate().any(|(i, m)| {
                    !f.notes.selected.contains(&i)
                        && clip.iter().any(|n| {
                            n.key == m.key
                                && (m.position..m.position.saturating_add(m.length.max(unit)))
                                    .contains(&at.saturating_add(n.position - first))
                        })
                })
            {
                at = at.saturating_add(unit);
            }
            if at >= end {
                f.message = "Choose a paste position inside the section".into();
                return;
            }
            let begin = part.notes.len();
            part.notes.extend(clip.iter().filter_map(|n| {
                let mut n = *n;
                n.position = at.saturating_add(n.position - first);
                (n.position < end).then_some(n)
            }));
            f.notes.selected = (begin..part.notes.len()).collect();
            if cmd == Shortcut::Duplicate {
                f.notes.marker = Some(at);
            }
        }
        Shortcut::Move(dir, dk, wrap) => {
            let dt = if dir.abs() == 2 {
                i64::from(dir.signum())
            } else {
                i64::from(dir) * i64::from(unit)
            };
            for &i in &targets {
                let n = &mut part.notes[i];
                let key = i32::from(n.key) + dk;
                let tick = i64::from(n.position) + dt;
                let last = end.saturating_sub(n.length.max(1));
                if (0..=127).contains(&key) {
                    n.key = key as u16;
                    n.position = if wrap {
                        tick.rem_euclid(i64::from(end)) as u32
                    } else {
                        tick.clamp(0, i64::from(last)) as u32
                    };
                }
            }
        }
        Shortcut::Quantize(starts) => {
            for &i in &targets {
                part.notes[i] = piano::quantize(part.notes[i], unit, 1., starts);
            }
        }
        Shortcut::Velocity(index, delta) => {
            let Some(note) = part.notes.get_mut(index) else {
                return;
            };
            if f.notes.selected.contains(&index) {
                for &i in &f.notes.selected {
                    if let Some(n) = part.notes.get_mut(i) {
                        n.velocity = n.velocity.saturating_add_signed(delta).clamp(1, 127);
                    }
                }
            } else {
                note.velocity = note.velocity.saturating_add_signed(delta).clamp(1, 127);
            }
        }
        Shortcut::Mute(on) => {
            for &i in &targets {
                part.notes[i].set_muted(on);
            }
        }
        Shortcut::DiscardLength => {
            for &i in &targets {
                part.notes[i].length = if f.notes.snap == SNAP.len() - 1 {
                    0
                } else {
                    unit
                };
            }
        }
        Shortcut::Legato | Shortcut::Chop | Shortcut::Glue => {
            let replacement = match cmd {
                Shortcut::Legato => piano::legato(selected, end),
                Shortcut::Chop => piano::chop_from_start(selected, unit),
                _ => piano::glue(selected),
            };
            retain_other_notes(&mut part, &targets);
            let next = part.notes.len();
            part.notes.extend(replacement);
            if explicit {
                f.notes.selected = (next..part.notes.len()).collect();
            }
        }
        _ => {}
    }
    if part.notes != before {
        report_stage(app, f, part);
    }
}

fn retain_other_notes(part: &mut Pattern, targets: &BTreeSet<usize>) {
    let mut i = 0;
    part.notes.retain(|_| {
        let remove = targets.contains(&i);
        i += 1;
        !remove
    });
}
