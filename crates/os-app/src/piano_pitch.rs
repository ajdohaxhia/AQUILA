// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Per-note pitch editing over the Piano Roll's own timeline and key geometry.

use crate::{
    app::{Action, App, State, Ui},
    history::{self, Snap},
    piano::{self, Geom},
    playlist::{Cmd, Mark, PItem, Popup},
};
use os_model::{
    Note,
    mpe::{Curve, Expression, Point},
};
use os_ui::{Font, Rect};

pub(crate) const VISIBILITY: &str = "visible_piano-pitch-draw";
pub(crate) const POINTS_VISIBILITY: &str = "visible_piano-pitch-points";
const GRID: f32 = 1024.;
const POINT_SNAP_PX: f32 = 5.;
const POINT_SPACING: f32 = 0.0002;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Brush {
    #[default]
    Draw,
    Points,
    Vibrato,
}

impl Brush {
    fn name(self) -> &'static str {
        match self {
            Self::Draw => "Draw",
            Self::Points => "Points",
            Self::Vibrato => "Vibrato",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Toggle,
    OpenPoints,
    Brush(Brush),
    Curve(Curve),
    Range(u8),
    Snap,
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    Command(Command),
    BrushMenu(Rect),
    CurveMenu(Rect),
    Slide(usize, Rect),
    RangeMenu(Rect),
    Note(usize),
    Point(usize, usize),
}

#[derive(Default)]
pub struct UiState {
    pub open: bool,
    via_points: bool,
    brush: Brush,
    curve: Curve,
    range: u8,
    snap: bool,
    free_points: bool,
    gesture: Option<Gesture>,
}

struct Gesture {
    pattern: u16,
    index: usize,
    note: Note,
    geom: Geom,
    before: Expression,
    draft: Expression,
    start: (f32, f32),
    stroke: Vec<Point>,
    bend: Option<(f32, f32)>,
    point: Option<usize>,
    cursor: Option<(f32, f32)>,
}

pub fn shown(s: &State) -> bool {
    s.pitch_draw.open
        && crate::workspace_visibility::shown(if s.pitch_draw.via_points {
            POINTS_VISIBILITY
        } else {
            VISIBILITY
        })
}

pub(crate) fn points_active(s: &State) -> bool {
    shown(s) && s.pitch_draw.brush == Brush::Points
}

fn range(s: &State) -> u8 {
    if s.pitch_draw.range == 0 {
        24
    } else {
        s.pitch_draw.range
    }
}

fn editable(n: &Note) -> bool {
    !n.slide() && n.length != 0
}

const CURVES: [(Curve, &str); 5] = [
    (Curve::Linear, "Linear"), (Curve::EaseIn, "Ease In"), (Curve::EaseOut, "Ease Out"),
    (Curve::Smooth, "Smooth"), (Curve::Stepped, "Stepped"),
];

pub fn handle(app: &mut App, hit: Hit) {
    let menu = match hit {
        Hit::Command(command) => {
            command_run(app, command);
            return;
        }
        Hit::BrushMenu(rect) => {
            let choices = [Brush::Draw, Brush::Points, Brush::Vibrato];
            let entries = choices
                .into_iter()
                .map(|b| {
                    PItem::new(b.name(), Cmd::PitchDraw(Command::Brush(b)))
                        .mark(Mark::Radio(app.state.pitch_draw.brush == b))
                })
                .collect();
            (rect, entries)
        }
        Hit::Slide(index, rect) => {
            let s = &mut app.state;
            let Some(note) = piano::notes(s).get(index).copied() else { return };
            let curve = s.project.mpe.get(note.expression).map_or_else(Curve::default, |e| e.pitch_curve);
            s.piano.select_notes(s.pattern, note.channel, vec![index]);
            s.pitch_draw.curve = curve;
            return handle(app, Hit::CurveMenu(rect));
        }
        Hit::CurveMenu(rect) => {
            let entries = CURVES.into_iter().map(|(curve, label)| {
                PItem::new(label, Cmd::PitchDraw(Command::Curve(curve)))
                    .mark(Mark::Radio(curve == app.state.pitch_draw.curve))
            }).collect();
            (rect, entries)
        }
        Hit::RangeMenu(rect) => {
            let entries = [2, 12, 24, 48, 96]
                .into_iter()
                .map(|n| {
                    PItem::new(format!("±{n} semitones"), Cmd::PitchDraw(Command::Range(n)))
                        .mark(Mark::Radio(range(&app.state) == n))
                })
                .collect();
            (rect, entries)
        }
        Hit::Note(_) | Hit::Point(..) => return,
    };
    let (rect, items) = menu;
    app.state.playlist.popup = Some(Popup {
        x: rect.x,
        y: rect.bottom(),
        items,
        sub: None,
        scroll: [0; 2],
        cascade: Vec::new(),
    });
    app.damage_piano();
}

pub fn command_run(app: &mut App, c: Command) {
    finish(app, false);
    let s = &mut app.state;
    match c {
        Command::Toggle => {
            s.pitch_draw.open = !shown(s) || points_active(s);
            s.pitch_draw.via_points = false;
            if s.pitch_draw.brush == Brush::Points {
                s.pitch_draw.brush = Brush::Draw;
            }
        }
        Command::OpenPoints => {
            s.pitch_draw.open = !points_active(s);
            if !s.pitch_draw.open {
                app.damage_piano();
                return;
            }
            s.pitch_draw.via_points = true;
            s.pitch_draw.brush = Brush::Points;
            if let [index] = s.piano.selection(s.pattern, piano::channel(s)).as_slice()
                && let Some(note) = piano::notes(s).get(*index)
                && let Some(e) = s
                    .project
                    .mpe
                    .get(note.expression)
                    .filter(|e| !e.lanes[0].is_empty())
            {
                s.pitch_draw.curve = e.pitch_curve;
            }
        }
        Command::Brush(b) => s.pitch_draw.brush = b,
        Command::Curve(curve) => {
            s.pitch_draw.curve = curve;
            let selection = s.piano.selection(s.pattern, piano::channel(s));
            let edits = selection
                .iter()
                .copied()
                .filter(|_| !points_active(s) || selection.len() == 1)
                .filter_map(|i| {
                    let note = piano::notes(s).get(i)?;
                    let mut expression = s
                        .project
                        .mpe
                        .get(note.expression)
                        .cloned()
                        .unwrap_or_default();
                    if expression.pitch_curve == curve
                        || (!note.slide() && expression.lanes[0].is_empty())
                    {
                        return None;
                    }
                    expression.pitch_curve = curve;
                    if !note.slide() && curve != Curve::Stepped {
                        // Choosing a curve also changes imported hold segments to the chosen interpolation.
                        for point in &mut expression.lanes[0] {
                            point.smooth = true;
                        }
                    }
                    Some((i, expression))
                })
                .collect::<Vec<_>>();
            if !edits.is_empty() {
                let snap = Snap::pattern(s, s.pattern);
                history::record(s, "Shape note pitch", snap);
                for (i, expression) in edits {
                    write_expression(s, i, expression);
                }
            }
        }
        Command::Range(r) => s.pitch_draw.range = r,
        Command::Snap if points_active(s) => s.pitch_draw.free_points = !s.pitch_draw.free_points,
        Command::Snap => s.pitch_draw.snap = !s.pitch_draw.snap,
        Command::Clear => {
            let edits = s
                .piano
                .selection(s.pattern, piano::channel(s))
                .into_iter()
                .filter_map(|i| {
                    let mut expression = s
                        .project
                        .mpe
                        .get(piano::notes(s).get(i)?.expression)?
                        .clone();
                    if expression.lanes[0].is_empty() && expression.pitch_curve.is_linear() {
                        return None;
                    }
                    expression.lanes[0].clear();
                    expression.pitch_curve = Curve::Linear;
                    Some((i, expression))
                })
                .collect::<Vec<_>>();
            if !edits.is_empty() {
                let snap = Snap::pattern(s, s.pattern);
                history::record(s, "Clear note pitch", snap);
                for (i, expression) in edits {
                    write_expression(s, i, expression);
                }
            }
        }
    }
    app.damage_piano();
}

fn write_expression(s: &mut State, index: usize, expression: Expression) {
    let id = if expression.pitch_curve.is_linear() && expression.lanes.iter().all(Vec::is_empty) {
        0
    } else {
        s.project.mpe.add(expression)
    };
    piano::pattern_mut(s).notes[index].expression = id;
    s.piano.dirty = true;
}

pub fn paint_toolbar(ui: &mut Ui, s: &State, rect: Rect) {
    let t = ui.t;
    ui.c.fill_rect(rect, t.sunken);
    ui.c.line(
        rect.x,
        rect.bottom() - 0.5,
        rect.right(),
        rect.bottom() - 0.5,
        1.,
        t.toolbar_edge,
    );
    let mut x = rect.x + 6.;
    let mut button = |ui: &mut Ui, width, name: &str, hit, hint: &str, on, menu| {
        let r = Rect::new(x, rect.y + 3., width, rect.h - 6.);
        x = r.right() + 5.;
        let hover = ui.hit(r, Action::PitchDraw(hit), hint.to_owned());
        ui.c.fill_rrect(
            r,
            3.,
            if hover {
                t.button_hi
            } else if on {
                t.brand_lit(os_ui::Color::rgb(0x3d9edc)).with_alpha(150)
            } else {
                t.button
            },
        );
        let label = if menu {
            Rect::new(r.x, r.y, r.w - 10., r.h)
        } else {
            r
        };
        ui.c.text_center(Font::new(11), label, t.text, name);
        if menu {
            os_ui::kit::triangle(
                ui.c,
                r.right() - 8.,
                r.cy(),
                2.5,
                os_ui::kit::Dir::Down,
                t.text_dim,
            );
        }
    };
    let y = rect.y + 3.;
    let h = rect.h - 6.;
    let tools_end = if rect.w >= 525. {
        for brush in [Brush::Draw, Brush::Points, Brush::Vibrato] {
            button(
                ui,
                54.,
                brush.name(),
                Hit::Command(Command::Brush(brush)),
                "Switch pitch editing tool",
                s.pitch_draw.brush == brush,
                false,
            );
        }
        rect.x + 6. + 3. * 59.
    } else {
        let tool = Rect::new(rect.x + 6., y, 84., h);
        button(
            ui,
            tool.w,
            s.pitch_draw.brush.name(),
            Hit::BrushMenu(tool),
            "Choose freehand drawing, movable points, or vibrato",
            false,
            true,
        );
        tool.right() + 5.
    };
    let shape = Rect::new(tools_end, y, 70., h);
    button(
        ui,
        shape.w,
        "Curve",
        Hit::CurveMenu(shape),
        "Choose the interpolation for pitch curves or selected slide notes",
        false,
        true,
    );
    let bend = Rect::new(shape.right() + 5., y, 83., h);
    // The bend menu opens under its chip, to the right of the drawing tools.
    button(
        ui,
        bend.w,
        &format!("Bend ±{}", range(s)),
        Hit::RangeMenu(bend),
        "Limit how far a note can bend in Pitch Draw",
        false,
        true,
    );
    let points = points_active(s);
    let snap_on = if points {
        !s.pitch_draw.free_points
    } else {
        s.pitch_draw.snap
    };
    let snap_label = if snap_on {
        if points { "Snap soft" } else { "Snap grid" }
    } else {
        "Snap free"
    };
    button(
        ui,
        68.,
        snap_label,
        Hit::Command(Command::Snap),
        if points {
            "Catch nearby time-grid lines and the note's zero bend. Hold Alt for free placement."
        } else {
            "Snap to the Piano Roll time grid and semitones. Hold Alt for free placement."
        },
        snap_on,
        false,
    );
    button(
        ui,
        68.,
        "Clear bend",
        Hit::Command(Command::Clear),
        "Clear pitch curves on the selected notes",
        false,
        false,
    );

    let sel = s.piano.selection(s.pattern, piano::channel(s));
    if x + 205. < rect.right()
        && let [index] = sel.as_slice()
        && let Some(note) = piano::notes(s).get(*index)
    {
        let beat = f32::from(s.project.ppq.max(1));
        let label = format!(
            "{}     Velocity {}     Start {:.2}     Length {:.2} beats",
            crate::views::piano::key_name(i32::from(note.key)),
            note.velocity,
            note.position as f32 / beat + 1.,
            note.length as f32 / beat
        );
        ui.c.line(x, y + 2., x, y + h - 2., 1., t.toolbar_edge);
        ui.c.text_clip(
            Font::new(11),
            x + 9.,
            y + 3.,
            rect.right() - x - 14.,
            t.text_dim,
            &label,
        );
    }
}

fn note_x(g: &Geom, n: &Note, at: f32) -> f32 {
    g.x_of(n.position as f32 + n.length as f32 * at)
}

fn key_y(g: &Geom, key: f32) -> f32 {
    let i = g.keys.partition_point(|k| *k as f32 > key);
    let hi = i.saturating_sub(1).min(g.keys.len() - 2);
    let a = g.keys[hi] as f32;
    let b = g.keys[hi + 1] as f32;
    let row = hi as f32 + (a - key) / (a - b);
    g.grid.y + (row + 0.5) * g.row - g.scroll_y
}

fn key_at(g: &Geom, y: f32) -> f32 {
    let index = (y - g.grid.y + g.scroll_y) / g.row - 0.5;
    let i = (index.floor() as usize).min(g.keys.len() - 2);
    let a = g.keys[i] as f32;
    a + (g.keys[i + 1] as f32 - a) * (index - i as f32)
}

fn cast(g: &Geom, n: &Note, p: Point) -> (f32, f32) {
    (note_x(g, n, p.at), key_y(g, f32::from(n.key) + p.value))
}

fn control(at: f32, value: f32) -> Point {
    Point {
        at,
        value,
        smooth: true,
    }
}

pub fn paint_note(
    ui: &mut Ui,
    s: &State,
    g: &Geom,
    index: usize,
    n: &Note,
    selected: bool,
) -> bool {
    if g.keys.len() < 2 || !g.keys.contains(&i32::from(n.key)) {
        return false;
    }
    if n.slide() && n.length > 0 {
        return paint_slide(ui, s, g, index, n, selected);
    }
    if !editable(n) {
        return false;
    }
    let Some(body) = g.note_rect(n) else {
        return true;
    };
    let clip = Rect::new(body.x, g.grid.y, body.w, g.grid.h).intersect(&g.grid);
    if clip.is_empty() {
        return true;
    }
    let preview = s
        .pitch_draw
        .gesture
        .as_ref()
        .filter(|e| e.pattern == s.pattern && e.index == index);
    let curve = preview
        .map(|e| &e.draft)
        .or_else(|| s.project.mpe.get(n.expression));
    let start = n.position as f32;
    let len = n.length as f32;
    let from = ((g.tick_at(clip.x) - start) / len).clamp(0., 1.);
    let to = ((g.tick_at(clip.right()) - start) / len).clamp(from, 1.);
    let value = |at| curve.map_or(0., |e| e.value(0, at));
    let lane = curve.map(|e| e.lanes[0].as_slice()).unwrap_or(&[]);
    let first = lane.partition_point(|p| p.at <= from);
    let last = lane.partition_point(|p| p.at < to);
    let shape = curve.map_or_else(Curve::default, |e| e.pitch_curve);
    let muted_segment = |p: &Point| !p.smooth || shape == Curve::Stepped;
    let add_segment = |path: &mut Vec<_>, a: f32, b: f32| {
        if shape.is_linear() || shape == Curve::Stepped || b <= a {
            return;
        }
        for i in 1..12 {
            let at = a + (b - a) * i as f32 / 12.;
            path.push(cast(g, n, control(at, value(at))));
        }
    };
    let mut path = Vec::with_capacity(last.saturating_sub(first) * 2 + 2);
    let mut previous = from;
    path.push(cast(g, n, control(from, value(from))));
    for i in first..last {
        let p = lane[i];
        add_segment(&mut path, previous, p.at);
        previous = p.at;
        if i > 0 && muted_segment(&lane[i - 1]) {
            path.push(cast(g, n, control(p.at, lane[i - 1].value)));
        }
        path.push(cast(g, n, p));
    }
    // Render the vertical side of a stepped segment ending at the clip boundary.
    add_segment(&mut path, previous, to);
    let end_value = value(to);
    if let Some(b) = lane.get(last).filter(|b| b.at == to)
        && let Some(a) = last
            .checked_sub(1)
            .and_then(|i| lane.get(i))
            .filter(|a| muted_segment(a))
    {
        path.push(cast(g, n, control(b.at, a.value)));
    }
    path.push(cast(g, n, control(to, end_value)));

    let points = points_active(s);
    let ribbon_width = if points {
        (g.row * 0.24).clamp(2.8, 6.5)
    } else {
        (g.row * 0.5).clamp(4.5, 16.)
    };
    // Keep the original grab area even where the pitch curve is thin.
    let hit_half = (g.row * 0.43).clamp(3.5, 14.);
    let base_y = key_y(g, f32::from(n.key));
    let color = if n.muted() {
        ui.t.text_dim
    } else {
        if points {
            crate::piano_note_mode::color(ui.t, n.group & 15)
        } else {
            ui.t.brand_lit(os_ui::Color::rgb(0x3d9edc))
        }
    };
    let rim = color.mix(
        os_ui::Color::rgb(0xe5f5ff),
        if selected {
            0.62
        } else if points {
            0.10
        } else {
            0.27
        },
    );
    let body_color = color.shade(if selected { 0.05 } else { -0.12 });
    let match_note_colors =
        crate::workspace_visibility::shown(crate::views::piano::CONTROL_NOTE_COLORS);
    let point_color = if match_note_colors { rim } else { os_ui::Color::rgb(0xf4cd78) };
    ui.c.push_clip(clip);
    if !lane.is_empty() {
        ui.c.line(
            clip.x,
            base_y,
            clip.right(),
            base_y,
            1.,
            color.with_alpha(85),
        );
    }
    ui.c.rounded_polyline(&path, ribbon_width + 1., rim);
    ui.c.rounded_polyline(&path, ribbon_width - 1., body_color);
    if let Some((ink, value)) = crate::synthwave::note(s, index) {
        ui.c.rounded_polyline(&path, ribbon_width - 2., ink.with_alpha(value / 2));
        ui.c.rounded_polyline(&path, 1.5, ink.shade(0.35).with_alpha(value));
    }
    if crate::views::piano::pitch_labels_shown(s)
        && (ribbon_width >= 9. || points && selected) && clip.w >= 44. && from <= 0.0001
    {
        let label = crate::views::piano::key_name(i32::from(n.key));
        let r = Rect::new(path[0].0 + 7., path[0].1 - 5., (clip.w - 14.).min(34.), 12.);
        if points {
            ui.c.text_clip(
                Font::new(10),
                r.x,
                path[0].1 - 16.,
                clip.w - 9.,
                ui.t.text,
                &label,
            );
        } else {
            ui.c.text_center(Font::new(9), r, ui.t.sunken, &label);
        }
    }
    for w in path.windows(2) {
        let [(x1, y1), (x2, y2)] = [w[0], w[1]];
        // Keep the hit area close to a diagonal even at high horizontal zoom.
        let steps = ((y2 - y1).abs() / (hit_half * 2.)).ceil().clamp(1., 32.) as usize;
        for i in 0..steps {
            let a = i as f32 / steps as f32;
            let b = (i + 1) as f32 / steps as f32;
            let (y0, y_end) = (y1 + (y2 - y1) * a, y1 + (y2 - y1) * b);
            let r = Rect::span(
                x1 + (x2 - x1) * a - 2.,
                x1 + (x2 - x1) * b + 2.,
                y0.min(y_end) - hit_half - 2.,
                y0.max(y_end) + hit_half + 2.,
            )
            .intersect(&clip);
            if !r.is_empty() {
                ui.hit(
                    r,
                    Action::PitchDraw(Hit::Note(index)),
                    if points {
                        "Click to add a pitch point, then drag it to shape the note"
                    } else {
                        "Drag on this note to edit its pitch"
                    },
                );
            }
        }
    }
    if selected {
        let mut previous = f32::NEG_INFINITY;
        for (i, &p) in lane
            .iter()
            .enumerate()
            .skip(first.saturating_sub(1))
            .take(last + 1 - first.saturating_sub(1))
        {
            let (x, y) = cast(g, n, p);
            let r = Rect::new(x - 5., y - 5., 10., 10.).intersect(&clip);
            if !r.is_empty() && (x - previous >= 7. || p.at >= 0.9999) {
                previous = x;
                ui.c.fill_circle(x, y, 3., point_color);
                ui.c.stroke_circle(x, y, 3., 1., body_color.shade(-0.35));
                ui.hit(
                    r,
                    Action::PitchDraw(Hit::Point(index, i)),
                    format!("{} · right-click to remove", pitch_label(n, p.value)),
                );
            }
        }
    }
    ui.c.pop_clip();
    for (at, x) in [(from, clip.x), (to, clip.right())]
        .into_iter()
        .filter(|_| !points)
    {
        if (at <= 0.0001 || at >= 0.9999) && g.grid.x + 3. < x && x < g.grid.right() - 3. {
            let y = key_y(g, f32::from(n.key) + value(at));
            let radius = (hit_half * 0.55).clamp(3.5, 6.);
            ui.c.fill_circle(x, y, radius + 1., color);
            let face = if match_note_colors { rim } else { os_ui::Color::rgb(0xc5eeff) };
            ui.c.fill_circle(x, y, radius - 0.5, face);
        }
    }
    true
}

fn paint_slide(ui: &mut Ui, s: &State, g: &Geom, index: usize, note: &Note, selected: bool) -> bool {
    let source = piano::notes(s).iter().filter(|n| {
        n.channel == note.channel && n.group & 15 == note.group & 15 && !n.muted() && !n.slide()
            && n.position <= note.position && n.position.saturating_add(n.length) > note.position
    }).map(|n| n.key).max();
    let Some(source) = source else { return false };
    let Some(body) = g.note_rect(note) else { return true };
    let clip = Rect::new(body.x, g.grid.y, body.w, g.grid.h).intersect(&g.grid);
    if clip.is_empty() { return true; }
    let from = ((g.tick_at(clip.x) - note.position as f32) / note.length as f32).clamp(0., 1.);
    let to = ((g.tick_at(clip.right()) - note.position as f32) / note.length as f32).clamp(from, 1.);
    let shape = s.project.mpe.get(note.expression).map_or_else(Curve::default, |e| e.pitch_curve);
    let source = f32::from(source);
    let span = f32::from(note.key) - source;
    let mut points = Vec::with_capacity(26);
    for i in 0..=24 {
        let t = from + (to - from) * i as f32 / 24.;
        if shape == Curve::Stepped && t == 1. {
            points.push((note_x(g, note, t), key_y(g, source)));
        }
        points.push((note_x(g, note, t), key_y(g, source + span * shape.progress(t))));
    }
    let color = ui.t.brand_lit(os_ui::Color::rgb(0xf0b875));
    ui.c.push_clip(g.grid);
    ui.c.rounded_polyline(&points, if selected { 4. } else { 2.5 }, color);
    if to == 1. {
        ui.c.fill_circle(note_x(g, note, 1.), key_y(g, f32::from(note.key)), 3., color);
    }
    for segment in points.windows(2) {
        let [(ax, ay), (bx, by)] = [segment[0], segment[1]];
        let hit = Rect::span(ax - 4., ay.min(by) - 5., bx + 4., ay.max(by) + 5.).intersect(&g.grid);
        if !hit.is_empty() {
            ui.hit(hit, Action::PitchDraw(Hit::Slide(index, hit)), "Choose the slide transition curve");
        }
    }
    ui.c.pop_clip();
    true
}

fn pitch_label(note: &Note, value: f32) -> String {
    let cents = (value * 100.).round() as i32;
    let semitones = cents / 100;
    let remainder = cents % 100;
    let name = crate::views::piano::key_name(i32::from(note.key) + semitones);
    let offset = if cents == 0 {
        "0.00 st".into()
    } else {
        format!("{:+.2} st", cents as f32 / 100.)
    };
    if remainder == 0 {
        format!("{offset} · {name}")
    } else {
        format!("{offset} · {name} {remainder:+} c")
    }
}

pub(crate) fn drag_readout(s: &State, g: &Geom) -> Option<((f32, f32), String)> {
    let event = s
        .pitch_draw
        .gesture
        .as_ref()
        .filter(|e| e.pattern == s.pattern)?;
    let (at, value) = event.cursor?;
    Some((
        cast(g, &event.note, control(at, value)),
        pitch_label(&event.note, value),
    ))
}

pub(crate) fn paint_readout(ui: &mut Ui, s: &State, g: &Geom) {
    let Some(((x, y), label)) = drag_readout(s, g) else {
        return;
    };
    let font = Font::new(12).bold();
    let w = (ui.c.text_width(font, &label) + 16.).min(g.grid.w);
    let h = 23.;
    if g.grid.h < h || w < 16. {
        return;
    }
    let left = (x + 12.).clamp(g.grid.x, g.grid.right() - w);
    let top = (y - h - 8.).clamp(g.grid.y, g.grid.bottom() - h);
    let badge = Rect::new(left, top, w, h);
    ui.c.fill_rrect(badge, 4., ui.t.sunken);
    ui.c.stroke_rrect(badge, 4., 1., ui.t.accent);
    ui.c.text_clip(font, left + 8., top + 5., w - 16., ui.t.text, &label);
}

fn pointer(s: &State, e: &Gesture, (x, y): (f32, f32), alt: bool) -> (f32, f32) {
    let mut tick = e.geom.tick_at(x);
    let base = f32::from(e.note.key);
    let mut value = key_at(&e.geom, y) - base;
    let points = points_active(s);
    let mut snapped = false;
    if points && !s.pitch_draw.free_points && !alt {
        let start = e.note.position;
        let end = start.saturating_add(e.note.length);
        if let Some(grid) = crate::piano_snap::nearby(s, &e.geom, tick, POINT_SNAP_PX)
            .filter(|&grid| (start..=end).contains(&grid))
        {
            tick = grid as f32;
            snapped = true;
        }
        if (key_y(&e.geom, base) - y).abs() <= POINT_SNAP_PX && value.abs() <= 0.24 {
            value = 0.;
        }
    } else if !points && s.pitch_draw.snap && !alt {
        tick = crate::piano_snap::place(s, &e.geom, tick, false) as f32;
        value = value.round();
    }
    let start = e.note.position as f32;
    let len = e.note.length as f32;
    if let Some((a, b)) = e.geom.source_window {
        tick = tick.clamp(a, b);
    }
    let at = ((tick - start) / len).clamp(0., 1.);
    let limit = f32::from(range(s));
    (
        if snapped {
            at
        } else {
            (at * GRID).round() / GRID
        },
        value.clamp(-limit, limit),
    )
}

pub fn begin(app: &mut App, hit: Hit, right: bool) {
    let (index, point) = match hit {
        Hit::Note(i) => (i, None),
        Hit::Point(i, p) => (i, Some(p)),
        _ => return,
    };
    finish(app, false);
    let s = &mut app.state;
    let Some(&note) = piano::notes(s)
        .get(index)
        .filter(|n| editable(n) && Some(n.channel) == piano::channel(s))
    else {
        return;
    };
    let geom = Geom::new(s, crate::views::piano::grid_rect(s));
    if geom.keys.len() < 2 {
        return;
    }
    let selection = s.piano.selection(s.pattern, Some(note.channel));
    if !selection.contains(&index) || points_active(s) && selection.len() != 1 {
        s.piano.select_notes(s.pattern, note.channel, vec![index]);
    }
    let before = s
        .project
        .mpe
        .get(note.expression)
        .cloned()
        .unwrap_or_default();
    if points_active(s) && !before.lanes[0].is_empty() {
        s.pitch_draw.curve = before.pitch_curve;
    }
    let mut event = Gesture {
        pattern: s.pattern,
        index,
        note,
        geom,
        draft: before.clone(),
        before,
        start: (0., 0.),
        stroke: Vec::new(),
        bend: None,
        point,
        cursor: None,
    };
    event.start = pointer(s, &event, app.mouse, app.alt);
    if app.alt && !right && point.is_none() && crate::workspace_visibility::shown("visible_piano-pitch-bend") {
        let at = event.start.0;
        let lane = &event.before.lanes[0];
        let split = lane.partition_point(|p| p.at <= at);
        let left = split.checked_sub(1).map_or(0., |i| lane[i].at);
        let right = lane.get(split).map_or(1., |p| p.at);
        if right - left > POINT_SPACING { event.bend = Some((left, right)); }
    }
    if right {
        if let Some(p) = point.and_then(|i| event.draft.lanes[0].get(i)) {
            let at = p.at;
            event.draft.remove(0, at);
            s.pitch_draw.gesture = Some(event);
            finish(app, true);
        }
        app.damage_piano();
        return;
    }
    s.pitch_draw.gesture = Some(event);
    if point.is_none() && app.state.pitch_draw.brush == Brush::Points {
        motion(app);
    } else {
        app.damage_piano();
    }
}

fn splice(e: &mut Gesture, points: &[Point], blend: f32) {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return;
    };
    let left = (first.at - blend).max(0.);
    let right = (last.at + blend).min(1.);
    let mut result = Vec::with_capacity(e.before.lanes[0].len() + points.len() + 2);
    result.extend(e.before.lanes[0].iter().copied().filter(|p| p.at < left));
    if left < first.at {
        result.push(control(left, e.before.value(0, left)));
    }
    result.extend_from_slice(points);
    if right > last.at {
        let original = &e.before.lanes[0];
        let smooth = original
            .partition_point(|p| p.at <= right)
            .checked_sub(1)
            .and_then(|i| original.get(i))
            .is_none_or(|p| p.smooth);
        result.push(Point {
            at: right,
            value: e.before.value(0, right),
            smooth,
        });
    }
    result.extend(e.before.lanes[0].iter().copied().filter(|p| p.at > right));
    e.draft.lanes[0] = result;
}

pub fn motion(app: &mut App) -> bool {
    let s = &mut app.state;
    let Some(mut e) = s.pitch_draw.gesture.take() else {
        return false;
    };
    let (mut at, value) = pointer(s, &e, app.mouse, app.alt);
    let limit = f32::from(range(s));
    if let Some((left, right)) = e.bend {
        let delta = value - e.start.1;
        e.draft = e.before.clone();
        if delta.abs() > f32::EPSILON {
            let points = (0..=16).map(|i| {
                let t = i as f32 / 16.;
                let x = if i == 16 { right } else { left + (right-left)*t };
                if i == 16 && let Some(p) = e.before.lanes[0].iter().find(|p| p.at == right) { return *p; }
                let base = e.before.value(0, x);
                control(x, if i == 0 { base } else { (base + 4.*t*(1.-t)*delta).clamp(-limit, limit) })
            }).collect::<Vec<_>>();
            splice(&mut e, &points, 0.);
        }
        at = e.start.0;
    } else if let Some(i) = e.point {
        e.draft = e.before.clone();
        if i < e.draft.lanes[0].len() {
            let lane = &mut e.draft.lanes[0];
            let old = lane[i];
            if points_active(s) {
                let left = i
                    .checked_sub(1)
                    .map_or(0., |j| (lane[j].at + POINT_SPACING).min(old.at));
                let right = lane
                    .get(i + 1)
                    .map_or(1., |p| (p.at - POINT_SPACING).max(old.at));
                at = if old.at == 0. || old.at == 1. {
                    old.at
                } else {
                    at.clamp(left, right)
                };
            }
            lane.remove(i);
            e.draft.set(0, at, value, old.smooth);
        }
    } else {
        match s.pitch_draw.brush {
            Brush::Draw => {
                let point = control(at, value);
                if e.stroke.is_empty() {
                    e.stroke.push(control(e.start.0, e.start.1));
                }
                if let Some(prior) = e.stroke.last().copied() {
                    let a = prior.at.min(at);
                    let b = prior.at.max(at);
                    e.stroke.retain(|p| p.at < a || p.at > b);
                    if prior.at != at {
                        e.stroke.push(prior);
                    }
                }
                e.stroke.push(point);
                let mut points = e.stroke.clone();
                points.sort_unstable_by(|a, b| a.at.total_cmp(&b.at));
                splice(&mut e, &points, 0.06);
            }
            Brush::Points => {
                e.draft = e.before.clone();
                if e.draft.lanes[0].is_empty() {
                    e.draft.set(0, 0., 0., true);
                    e.draft.set(0, 1., 0., true);
                }
                e.draft.set(0, at, value, true);
            }
            Brush::Vibrato => {
                let a = at.min(e.start.0);
                let b = at.max(e.start.0);
                e.draft = e.before.clone();
                if b - a > 2. / GRID {
                    let depth = (value - e.start.1).abs();
                    let points = (0..=128)
                        .map(|i| {
                            let t = i as f32 / 128.;
                            let at = a + (b - a) * t;
                            let edge = (8. * t.min(1. - t)).min(1.);
                            let value = e.before.value(0, at)
                                + depth * edge * (4. * std::f32::consts::TAU * t).sin();
                            control(at, value.clamp(-limit, limit))
                        })
                        .collect::<Vec<_>>();
                    splice(&mut e, &points, 1. / GRID);
                }
            }
        }
    }
    if e.bend.is_none() && e.point.is_none() && !matches!(s.pitch_draw.brush, Brush::Vibrato) {
        e.draft.pitch_curve = s.pitch_draw.curve;
    }
    e.cursor = Some((at, if e.bend.is_some() { e.draft.value(0, at) } else { value }));
    s.pitch_draw.gesture = Some(e);
    app.damage_piano();
    true
}

pub fn finish(app: &mut App, commit: bool) -> bool {
    let s = &mut app.state;
    let Some(event) = s.pitch_draw.gesture.take() else {
        return false;
    };
    if commit
        && event.before != event.draft
        && s.pattern == event.pattern
        && piano::notes(s).get(event.index) == Some(&event.note)
    {
        let snap = Snap::pattern(s, s.pattern);
        history::record(s, "Draw note pitch", snap);
        write_expression(s, event.index, event.draft);
    }
    app.damage_piano();
    true
}
