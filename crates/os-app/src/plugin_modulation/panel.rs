// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Command, PARAMS_PER_PAGE, View};
use os_model::modulation::{Dock, Kind, MAX_SOURCES, Source};
use os_theme::Palette;
use os_ui::{Canvas, Font, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Add,
    Change,
    Cancel,
    Wave(Kind),
    Program(usize),
    Control(i8),
    Source(usize),
    Kind(Kind),
    Enabled,
    Remove,
    Rate(i8),
    Sync,
    Depth(i8),
    Graph,
    DrawLfo,
    Parameter(u16),
    Amount(u16, i8),
    AmountDrag(u16),
    Page(i8),
    Dock(Dock),
}

pub(crate) enum Preview<'a> {
    None,
    Source(usize, Option<u16>),
    Points(&'a [f64; 16]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Add,
    Change,
}
fn picker(v: &View) -> Option<Picker> {
    if v.data.sources.is_empty() {
        Some(Picker::Add)
    } else {
        v.picker
    }
}
const TILES: [Kind; 12] = [
    Kind::Sine,
    Kind::Follower,
    Kind::Sequencer,
    Kind::Random,
    Kind::Shape,
    Kind::AttackDecay,
    Kind::Morph,
    Kind::Fold,
    Kind::Macro,
    Kind::Crossfade,
    Kind::Hold,
    Kind::Formula,
];
const WAVES: [Kind; 4] = [Kind::Sine, Kind::Triangle, Kind::Saw, Kind::Square];
const OPS: [&str; 7] = ["Pass", "Sin", "Abs", "Invert", "Cube", "Drive", "Sign"];
pub(crate) fn panel_size(view: &View, editor: (f32, f32)) -> (f32, f32) {
    if view.data.dock.side() {
        (356., editor.1.max(612.))
    } else {
        (editor.0.max(646.), 322.)
    }
}
fn body(view: &View, r: Rect) -> (Rect, Rect) {
    let side = view.data.dock.side();
    let y = r.y + if side { 138. } else { 86. };
    let w = if side {
        r.w - 16.
    } else {
        (r.w - 350.).min(480.)
    };
    let editor = Rect::new(r.x + 8., y, w, 228.);
    let browser = if view.data.sources.is_empty() {
        Rect::new(r.x + 8., r.y + 34., r.w - 16., r.h - 42.)
    } else if side {
        Rect::new(
            editor.x,
            editor.bottom() + 8.,
            w,
            r.bottom() - editor.bottom() - 16.,
        )
    } else {
        Rect::new(
            editor.right() + 8.,
            y,
            r.right() - editor.right() - 16.,
            228.,
        )
    };
    (editor, browser)
}
fn parameter_rows(view: &View, r: Rect) -> impl Iterator<Item = (u16, Rect)> + '_ {
    let b = body(view, r).1;
    view.parameters.iter().enumerate().map(move |(i, p)| {
        (
            p.index,
            Rect::new(b.x + 6., b.y + 29. + i as f32 * 22., b.w - 12., 20.),
        )
    })
}
fn linked(view: &View, source: usize, parameter: u16) -> bool {
    view.data
        .routes
        .iter()
        .any(|r| r.source == source && r.parameter == parameter)
}
fn manual(k: Kind) -> bool {
    matches!(k, Kind::Follower | Kind::Macro | Kind::Crossfade)
}
fn knobs(s: &Source) -> Vec<(Part, &'static str, f32, String)> {
    let mut v = vec![];
    if !manual(s.kind) {
        let (value, text) = s.beats.map_or_else(
            || {
                (
                    ((s.hz / 0.01).log2() / 2000f64.log2()),
                    format!("{:.2} Hz", s.hz),
                )
            },
            |b| ((b.log2() + 4.) / 10., format!("{b} beats")),
        );
        v.push((Part::Rate(0), "Rate", value as f32, text));
    }
    let name = match s.kind {
        Kind::Follower => "Release",
        Kind::Random | Kind::Hold => "Seed",
        Kind::Morph => "Morph",
        Kind::Fold => "Fold",
        Kind::AttackDecay => "Attack",
        Kind::Macro => "Value",
        Kind::Crossfade => "A  /  B",
        Kind::Formula if s.program.contains(&5) => "Drive",
        _ => "",
    };
    if !name.is_empty() {
        let n = (s.control * 20.).round() as i32;
        let text = match s.kind {
            Kind::Follower => format!("{} ms", 20 + 24 * n),
            Kind::Random | Kind::Hold => n.to_string(),
            Kind::AttackDecay => format!("{:.1}%", 1. + 98. * s.control),
            _ => format!("{}%", 5 * n),
        };
        v.push((Part::Control(0), name, s.control as f32, text));
    }
    v.push((
        Part::Depth(0),
        "Depth",
        s.depth as f32,
        format!("{:.0}%", s.depth * 100.),
    ));
    v
}
pub(crate) fn parts(view: &View, r: Rect) -> Vec<(Rect, Part)> {
    let mut parts = Vec::new();
    for (i, dock) in Dock::ALL.into_iter().enumerate() {
        parts.push((
            Rect::new(r.right() - 172. + i as f32 * 41., r.y + 5., 39., 20.),
            Part::Dock(dock),
        ));
    }
    let (e, b) = body(view, r);
    let len = view.data.sources.len();
    if let Some(s) = view.data.sources.get(view.data.selected) {
        let cols = if view.data.dock.side() { 3 } else { 6 };
        let width = (r.w - 12.) / cols as f32;
        for i in 0..(len + 1).min(MAX_SOURCES) {
            let card = Rect::new(
                r.x + 8. + (i % cols) as f32 * width,
                r.y + 31. + (i / cols) as f32 * 52.,
                width - 4.,
                48.,
            );
            parts.push((card, if i == len { Part::Add } else { Part::Source(i) }));
        }
        parts.extend([
            (Rect::new(e.x + 6., e.y + 5., 54., 21.), Part::Enabled),
            (
                Rect::new(e.x + 64., e.y + 5., e.w - 130., 21.),
                Part::Change,
            ),
            (Rect::new(e.right() - 62., e.y + 5., 56., 21.), Part::Remove),
            (Rect::new(e.x + 7., e.y + 32., e.w - 14., 78.), Part::Graph),
        ]);
        let controls = knobs(s);
        let w = (e.w - 12.) / controls.len() as f32;
        for (i, (part, ..)) in controls.iter().enumerate() {
            let w = w.min(112.);
            let x = e.x + 6. + (i as f32 + 0.5) * (e.w - 12.) / controls.len() as f32 - w * 0.5;
            let step = |d| match part {
                Part::Depth(_) => Part::Depth(d),
                Part::Rate(_) => Part::Rate(d),
                _ => Part::Control(d),
            };
            parts.extend([
                (Rect::new(x, e.y + 165., 19., 23.), step(-1)),
                (Rect::new(x + w - 20., e.y + 165., 19., 23.), step(1)),
                (Rect::new(x + 20., e.y + 156., w - 41., 41.), *part),
            ]);
        }
        let mut x = e.x + 7.;
        if !manual(s.kind) {
            parts.push((Rect::new(x, e.y + 117., 48., 22.), Part::Sync));
            x += 52.;
        }
        let draw = super::can_draw_lfo(s.kind);
        if draw {
            parts.push((Rect::new(e.right() - 70., e.y + 117., 64., 22.), Part::DrawLfo));
        }
        if WAVES.contains(&s.kind) || s.kind == Kind::Formula {
            let count = if s.kind == Kind::Formula { 3 } else { 4 };
            let w = (e.right() - x - if draw { 72. } else { 4. }) / count as f32;
            for i in 0..count {
                parts.push((
                    Rect::new(x + i as f32 * w, e.y + 117., w - 3., 22.),
                    if count == 3 {
                        Part::Program(i)
                    } else {
                        Part::Wave(WAVES[i])
                    },
                ));
            }
        }
    }
    if picker(view).is_some() {
        if len > 0 {
            parts.push((Rect::new(b.right() - 53., b.y + 4., 47., 20.), Part::Cancel));
        }
        let cols = if b.w < 400. && b.h > 350. { 3 } else { 4 };
        let w = (b.w - 8.) / cols as f32;
        let h = (b.h - 30.) / (12 / cols) as f32;
        for (i, kind) in TILES.into_iter().enumerate() {
            parts.push((
                Rect::new(
                    b.x + 6. + (i % cols) as f32 * w,
                    b.y + 28. + (i / cols) as f32 * h,
                    w - 4.,
                    h - 5.,
                ),
                Part::Kind(kind),
            ));
        }
    } else {
        for (parameter, row) in parameter_rows(view, r) {
            let has_link = linked(view, view.data.selected, parameter);
            let mut target = row;
            if has_link {
                target.w -= 82.;
                parts.push((
                    Rect::new(row.right() - 78., row.y, 19., row.h),
                    Part::Amount(parameter, -1),
                ));
                parts.push((
                    Rect::new(row.right() - 19., row.y, 19., row.h),
                    Part::Amount(parameter, 1),
                ));
                if crate::workspace_visibility::shown(super::DRAG_DEPTH_VISIBILITY) {
                    parts.push((Rect::new(row.right() - 59., row.y, 40., row.h), Part::AmountDrag(parameter)));
                }
            }
            parts.push((target, Part::Parameter(parameter)));
        }
        if view.count > PARAMS_PER_PAGE {
            parts.push((
                Rect::new(b.right() - 102., b.y + 4., 20., 20.),
                Part::Page(-1),
            ));
            parts.push((
                Rect::new(b.right() - 26., b.y + 4., 20., 20.),
                Part::Page(1),
            ));
        }
    }
    parts
}
pub(crate) fn part_at(view: &View, r: Rect, x: f32, y: f32) -> Option<Part> {
    parts(view, r)
        .into_iter()
        .find(|(rect, _)| rect.contains(x, y))
        .map(|(_, part)| part)
}

pub(crate) fn command(view: &View, part: Part) -> Option<Command> {
    let selected = view.data.selected;
    Some(match part {
        Part::Add | Part::Change | Part::Cancel => return None,
        Part::Program(op) => Command::Program(selected, op),
        Part::Control(d) => Command::Control(selected, d),
        Part::Kind(kind) if picker(view) == Some(Picker::Add) => Command::Add(kind),
        Part::Wave(kind) => Command::Kind(selected, kind),
        Part::Source(index) => Command::Select(index),
        Part::Kind(kind) => Command::Kind(selected, kind),
        Part::Enabled => Command::Enabled(selected),
        Part::Remove => Command::Remove(selected),
        Part::Rate(delta) => Command::Rate(selected, delta),
        Part::Sync => Command::Sync(selected),
        Part::Depth(delta) => Command::Depth(selected, delta),
        Part::Parameter(parameter) if linked(view, selected, parameter) => {
            Command::Unlink(selected, parameter)
        }
        Part::Parameter(parameter) => Command::Link(selected, parameter),
        Part::Amount(parameter, delta) => Command::Amount(selected, parameter, delta),
        Part::Page(delta) => Command::Page(delta),
        Part::Dock(dock) => Command::Dock(dock),
        Part::DrawLfo => Command::DrawLfo(selected),
        Part::Graph | Part::AmountDrag(_) => return None,
    })
}

pub(crate) fn graph_value(r: Rect, x: f32, y: f32) -> (usize, f64) {
    let index = ((x - r.x) / r.w * 16.).floor().clamp(0., 15.) as usize;
    let value = f64::from((r.cy() - y) / (r.h * 0.44)).clamp(-1., 1.);
    (index, value)
}

fn short_kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Sine => "Sine",
        Kind::Triangle => "Triangle",
        Kind::Saw => "Saw",
        Kind::Square => "Square",
        Kind::Shape => "Drawn LFO",
        Kind::Sequencer => "Steps",
        Kind::Follower => "Follower",
        Kind::AttackDecay => "AD",
        Kind::Hold => "S & H",
        Kind::Fold => "Fold",
        Kind::Macro => "Macro",
        _ => kind.label(),
    }
}

fn dial(c: &mut Canvas, p: &Palette, x: f32, y: f32, r: f32, v: f32) {
    c.fill_circle(x, y, r, p.sunken);
    c.arc(x, y, r, 2.35, 4.72, 2.5, p.splitter_dark);
    c.arc(x, y, r, 2.35, v * 4.72, 2.5, p.accent);
    let a = 2.35 + v * 4.72;
    c.line(
        x,
        y,
        x + (r - 4.) * a.cos(),
        y + (r - 4.) * a.sin(),
        2.,
        p.text,
    );
}
fn paint_graph(
    c: &mut Canvas,
    palette: &Palette,
    r: Rect,
    source: &Source,
    preview: Option<&[f64; 16]>,
) {
    c.fill_rrect(r, 4., palette.sunken);
    c.line(r.x, r.cy(), r.right(), r.cy(), 1., palette.splitter_dark);
    // Display the editable shape at full scale, including when its depth is zero or the source is bypassed.
    let curve = Source {
        enabled: true,
        depth: 1.,
        phase: 0.,
        points: preview.copied().unwrap_or(source.points),
        ..source.clone()
    };
    let ink = if source.enabled {
        palette.accent
    } else {
        palette.text_dim
    };
    if source.kind == Kind::Follower {
        for i in 0..48 {
            let point = |i: i32| {
                let t = i as f32 / 48.;
                (
                    r.x + t * r.w,
                    r.bottom()
                        - r.h * (0.05 + 0.9 * (-t * 5. / (0.2 + source.control as f32)).exp()),
                )
            };
            let (x, y) = point(i);
            let (a, b) = point(i + 1);
            c.line(x, y, a, b, 1.8, ink);
        }
        return;
    }
    let (segments, stepped) = match source.kind {
        Kind::Sequencer => (16, true),
        Kind::Hold => (8, true),
        Kind::Square => (2, true),
        Kind::Shape => (16, false),
        _ => (96, false),
    };
    let position = |i| i as f64 / f64::from(segments);
    let y = |value: f64| r.cy() - value as f32 * r.h * 0.44;
    let mut trace = Vec::with_capacity(segments as usize + 17);
    for i in 0..segments {
        let left = position(i);
        let right = position(i + 1);
        let x1 = r.x + left as f32 * r.w;
        let x2 = r.x + right as f32 * r.w;
        let y1 = y(curve.value(left));
        let y2 = y(curve.value(if right == 1. && source.kind == Kind::Saw {
            1. - f64::EPSILON
        } else {
            right
        }));
        trace.push((x1, y1));
        if stepped {
            trace.push((x2, y1));
        } else if right == 1. {
            trace.push((x2, y2));
        }
        if source.kind == Kind::Shape {
            c.fill_circle(x1 + 1., y1, 2., ink);
        }
    }
    c.rounded_polyline(&trace, 1.5, ink);
}

pub(crate) fn paint(c: &mut Canvas, palette: &Palette, view: &View, r: Rect, preview: Preview<'_>) {
    c.fill_rrect(r, 5., palette.window_body);
    c.stroke_rrect(r, 5., 1., palette.window_border);
    let label = Font::new(10);
    let selected = view.data.selected;
    let source = view.data.sources.get(selected);
    let dragged = match preview {
        Preview::Source(source, _) => Some(source),
        _ => None,
    };
    let drop_target = match preview {
        Preview::Source(_, target) => target,
        _ => None,
    };
    let points = match preview {
        Preview::Points(points) => Some(points),
        _ => None,
    };
    let (e, b) = body(view, r);
    let picker = picker(view);
    c.text(
        Font::new(12).bold(),
        r.x + 9.,
        r.y + 6.,
        palette.text,
        &format!("Modulators   {} / {}", view.data.sources.len(), MAX_SOURCES),
    );
    let surface = palette.window_body.mix(palette.text, 0.055);
    c.fill_rrect(b, 6., palette.sunken);
    let title = match picker {
        Some(Picker::Add) => "Add Modulator".to_owned(),
        Some(Picker::Change) => "Replace Modulator".to_owned(),
        None => format!(
            "Targets   ·   {} linked",
            view.data
                .routes
                .iter()
                .filter(|v| v.source == selected)
                .count()
        ),
    };
    c.text(
        Font::new(11).bold(),
        b.x + 10.,
        b.y + 6.,
        palette.text,
        &title,
    );
    if picker.is_none() {
        if view.count == 0 {
            c.text_center(label, b, palette.text_dim, "No automatable parameters");
        }
        if view.count > PARAMS_PER_PAGE {
            c.text_center(
                label,
                Rect::new(b.right() - 82., b.y + 4., 56., 20.),
                palette.text,
                &format!(
                    "{} / {}",
                    view.data.parameter_page + 1,
                    view.count.div_ceil(PARAMS_PER_PAGE)
                ),
            );
        }
        c.text_center(
            label,
            Rect::new(b.x, b.y + 205., b.w, 21.),
            palette.text_dim,
            "Drag a card here or click Link",
        );
        for (param, row) in parameter_rows(view, r) {
            if let Some(route) = view
                .data
                .routes
                .iter()
                .find(|v| v.source == selected && v.parameter == param)
            {
                let amount = Rect::new(row.right() - 59., row.y, 40., row.h);
                if crate::workspace_visibility::shown(super::DRAG_DEPTH_VISIBILITY) {
                    let bar = Rect::new(amount.x + 3., amount.bottom() - 4., amount.w - 6., 2.);
                    c.fill_rect(bar, palette.splitter_dark);
                    let offset = route.amount as f32 * bar.w * 0.5;
                    c.fill_rect(Rect::new(bar.cx() + offset.min(0.), bar.y, offset.abs(), bar.h), palette.accent);
                }
                c.text_center(
                    label,
                    amount,
                    palette.accent,
                    &format!("{:+.0}%", route.amount * 100.),
                );
            }
        }
    }
    if let Some(s) = source {
        c.fill_rrect(e, 6., surface);
        c.stroke_rrect(e, 6., 1., palette.splitter_dark);
        let hint = match s.kind {
            Kind::Follower => "Master output  ·  5 ms attack",
            Kind::Macro => "Link several targets to one knob",
            Kind::Crossfade => "New links alternate between A and B",
            Kind::Random => "Smooth random motion",
            Kind::Hold => "Eight held values per cycle",
            Kind::Shape | Kind::Sequencer => "Draw on the graph to edit",
            Kind::Morph => "Sine to saw",
            Kind::Fold => "Fold the sine wave",
            Kind::AttackDecay => "Attack / decay balance",
            _ => "",
        };
        if !hint.is_empty() {
            let skip = if manual(s.kind) { 0. } else { 54. };
            c.text_center(
                label,
                Rect::new(e.x + skip, e.y + 117., e.w - skip - if super::can_draw_lfo(s.kind) { 72. } else { 0. }, 22.),
                palette.text_dim,
                hint,
            );
        }
        let controls = knobs(s);
        let w = (e.w - 12.) / controls.len() as f32;
        for (i, (_, name, v, value)) in controls.iter().enumerate() {
            let x = e.x + 6. + w * i as f32;
            c.text_center(
                label.bold(),
                Rect::new(x, e.y + 140., w, 16.),
                palette.text_dim,
                name,
            );
            dial(c, palette, x + w * 0.5, e.y + 176., 17., *v);
            c.text_center(
                Font::new(11).bold(),
                Rect::new(x, e.y + 198., w, 22.),
                palette.text,
                value,
            );
        }
    }
    for (rect, part) in parts(view, r) {
        match part {
            Part::Source(i) => {
                let s = &view.data.sources[i];
                let active = dragged.unwrap_or(selected) == i;
                c.fill_rrect(
                    rect,
                    5.,
                    if active {
                        surface.mix(palette.accent, 0.13)
                    } else {
                        surface
                    },
                );
                if active {
                    c.stroke_rrect(rect, 5., 1.5, palette.accent);
                }
                c.text_clip(
                    label.bold(),
                    rect.x + 7.,
                    rect.y + 4.,
                    rect.w - 12.,
                    if s.enabled {
                        palette.text
                    } else {
                        palette.text_dim
                    },
                    &format!("{}   {}", i + 1, short_kind(s.kind)),
                );
                paint_graph(
                    c,
                    palette,
                    Rect::new(rect.x + 5., rect.y + 21., rect.w - 10., 22.),
                    s,
                    None,
                );
                continue;
            }
            Part::Add => {
                c.fill_rrect(rect, 5., surface);
                c.stroke_rrect(rect, 5., 1., palette.splitter_dark);
                c.text_center(Font::new(25).bold(), rect, palette.accent, "+");
                continue;
            }
            Part::Kind(k) => {
                let active = picker == Some(Picker::Change)
                    && source.is_some_and(|s| {
                        s.kind == k || (k == Kind::Sine && WAVES.contains(&s.kind))
                    });
                c.fill_rrect(
                    rect,
                    5.,
                    if active {
                        surface.mix(palette.accent, 0.18)
                    } else {
                        surface
                    },
                );
                if active {
                    c.stroke_rrect(rect, 5., 1., palette.accent);
                }
                let x = rect.cx();
                let y = rect.cy() - 9.;
                let ink = palette.accent;
                match k {
                    Kind::Macro => dial(c, palette, x, y, 12., 0.68),
                    Kind::Formula => c.text_center(
                        Font::new(17).bold(),
                        Rect::new(rect.x, y - 13., rect.w, 26.),
                        ink,
                        "ƒ(x)",
                    ),
                    Kind::Follower | Kind::Sequencer => {
                        for (i, h) in (if k == Kind::Follower {
                            [22., 17., 12., 8., 5.]
                        } else {
                            [10., 22., 14., 6., 16.]
                        })
                        .into_iter()
                        .enumerate()
                        {
                            c.fill_rrect(
                                Rect::new(x - 14. + i as f32 * 6., y + 11. - h, 4., h),
                                1.,
                                ink,
                            );
                        }
                    }
                    Kind::Crossfade => {
                        for sign in [-1., 1.] {
                            c.line(x - 13., y + sign * 9., x + 13., y - sign * 9., 2., ink);
                        }
                    }
                    Kind::Random => {
                        c.stroke_rrect(Rect::new(x - 11., y - 11., 22., 22.), 4., 2., ink);
                        for (dx, dy) in [(0., 0.), (-5., -5.), (5., 5.), (-5., 5.), (5., -5.)] {
                            c.fill_circle(x + dx, y + dy, 1.6, ink);
                        }
                    }
                    _ => {
                        let sample = |i: usize| {
                            let t = i as f32 / 36.;
                            let v = match k {
                                Kind::Sine => (t * std::f32::consts::TAU).sin(),
                                Kind::AttackDecay => 1. - 2. * (t - 0.5).abs(),
                                Kind::Shape => (1. - t).powi(3) * 2. - 1.,
                                Kind::Hold => {
                                    if (10..26).contains(&i) {
                                        1.
                                    } else {
                                        -1.
                                    }
                                }
                                Kind::Fold => (t * 15.).sin().asin() * 0.64,
                                Kind::Morph => (t * 12.).sin() * (1. - t) + t * (2. * t - 1.),
                                _ => 0.,
                            };
                            (
                                x - 16. + t * 32.,
                                y + if k == Kind::AttackDecay {
                                    10. - v * 20.
                                } else {
                                    -v * 10.
                                },
                            )
                        };
                        c.rounded_polyline(&std::array::from_fn::<_, 37, _>(sample), 2.4, ink);
                    }
                }
                let name = match k {
                    Kind::Sine => "LFO",
                    Kind::Follower => "Env follower",
                    Kind::Sequencer => "Step mod",
                    Kind::Shape => "Shaper",
                    Kind::Hold => "S & H",
                    Kind::Fold => "Wavefold",
                    _ => k.label(),
                };
                c.text_center(
                    if rect.w > 96. {
                        Font::new(11).bold()
                    } else {
                        label
                    },
                    Rect::new(rect.x, y + 15., rect.w, 18.),
                    palette.text,
                    name,
                );
                continue;
            }
            Part::Rate(0) | Part::Depth(0) | Part::Control(0) => continue,
            _ => {}
        }
        if let Part::Graph = part {
            if let Some(source) = source {
                paint_graph(c, palette, rect, source, points);
            }
            continue;
        }
        if let Part::Parameter(parameter) = part {
            let hover = drop_target == Some(parameter);
            let is_linked = linked(view, selected, parameter);
            c.fill_rrect(rect, 3., palette.sunken);
            if hover || is_linked {
                c.stroke_rrect(rect, 3., 1., palette.accent);
            }
            if let Some(entry) = view
                .parameters
                .iter()
                .find(|entry| entry.index == parameter)
            {
                let action = if hover {
                    "Drop"
                } else if is_linked {
                    "Unlink"
                } else {
                    "Link"
                };
                let action_rect = Rect::new(rect.right() - 39., rect.y, 37., rect.h);
                c.text_clip(
                    label,
                    rect.x + 5.,
                    rect.y + 2.,
                    (rect.w - 48.).max(1.),
                    palette.text,
                    &entry.name,
                );
                c.text_center(
                    label,
                    action_rect,
                    if hover || is_linked {
                        palette.accent
                    } else {
                        palette.text_dim
                    },
                    action,
                );
            }
            continue;
        }
        if matches!(part, Part::AmountDrag(_)) { continue; }
        let highlighted = match part {
            Part::Dock(d) => view.data.dock == d,
            Part::Wave(k) => source.is_some_and(|s| s.kind == k),
            Part::Enabled => source.is_some_and(|s| s.enabled),
            _ => false,
        };
        c.fill_rrect(
            rect,
            4.,
            if highlighted {
                palette.button_hi.mix(palette.accent, 0.15)
            } else {
                palette.window_body.mix(palette.sunken, 0.55)
            },
        );
        if highlighted {
            c.stroke_rrect(rect, 4., 1., palette.accent);
        }
        let text = match part {
            Part::Dock(d) => d.label().into(),
            Part::Cancel => "Cancel".into(),
            Part::Enabled => if highlighted { "On" } else { "Bypass" }.into(),
            Part::Change => format!("{}  ▾", source.unwrap().kind.label()),
            Part::Remove => "Remove".into(),
            Part::DrawLfo => "Draw LFO".into(),
            Part::Rate(d) | Part::Depth(d) | Part::Control(d) | Part::Amount(_, d) => {
                if d < 0 { "−" } else { "+" }.into()
            }
            Part::Sync => if source.unwrap().beats.is_some() {
                "Sync"
            } else {
                "Hz"
            }
            .into(),
            Part::Program(i) => format!("{}  {}", i + 1, OPS[source.unwrap().program[i] as usize]),
            Part::Wave(k) => short_kind(k).into(),
            Part::Page(d) => if d < 0 { "‹" } else { "›" }.into(),
            _ => unreachable!(),
        };
        c.text_center(label, rect, palette.text, &text);
    }
}
