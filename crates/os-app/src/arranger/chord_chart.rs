// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use os_model::timeline::ArrangerChord;
use os_ui::Rect;
use std::{cell::RefCell, collections::BTreeSet};

pub(super) const PROGRESSIONS: [&str; 4] = ["I–V–vi–IV", "vi–IV–I–V", "i–VI–III–VII", "ii–V–I–vi"];
pub(super) const QUALITIES: [&str; 8] = ["Major", "minor", "7", "maj7", "m7", "dim", "aug", "sus4"];
const SUFFIXES: [&str; 8] = ["", "m", "7", "maj7", "m7", "dim", "aug", "sus4"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Chord,
    Progression(usize),
    Block(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Key(usize),
    Quality(usize),
    Bars,
    Source(Source),
    Add(Source),
    Drop(Source, u32),
    Span(u32, u32),
    Edge(u32, bool),
    Resize(u32, bool, u32),
    Slice(u32, u32),
    MoveBlock(u32, u32),
    Paint(u32, u32),
    ZoomSelection,
    ZoomAt(u32, u32, u32, bool),
    Select(u32),
    SelectAll,
    Deselect,
    InvertSelection,
    Copy,
    Cut,
    Paste,
    Duplicate,
    Remove,
    Follow,
    Undo,
    Redo,
}

#[derive(Clone)]
pub(super) struct Part {
    pub name: String,
    pub start: u32,
    pub end: u32,
}

#[derive(Default)]
struct Overview {
    revision: Option<(u16, usize, u16, usize, usize)>,
    parts: [Vec<Part>; PLAYERS],
}

#[derive(Clone)]
struct Selection {
    cursor: Option<u32>,
    ticks: BTreeSet<u32>,
}

struct Marquee {
    origin: (f32, f32),
    before: Selection,
    extend: bool,
    rect: Option<Rect>,
}

struct Edit {
    chords: Vec<ArrangerChord>,
    selection: Selection,
}

#[derive(Default)]
pub(super) struct View {
    pub key: usize,
    pub quality: usize,
    pub two_bars: bool,
    pub selected: Option<u32>,
    pub focused: bool,
    pub drag_at: Option<u32>,
    pub(super) zoom: Option<(u32, u32)>,
    brush: Option<ArrangerChord>,
    pub selection: BTreeSet<u32>,
    clipboard: Vec<ArrangerChord>,
    marquee: Option<Marquee>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    overview: RefCell<Overview>,
}

impl View {
    fn selection_state(&self) -> Selection {
        Selection {
            cursor: self.selected,
            ticks: self.selection.clone(),
        }
    }

    fn restore_selection(&mut self, selection: Selection) {
        self.selected = selection.cursor;
        self.selection = selection.ticks;
    }

    pub(super) fn marquee_rect(&self) -> Option<Rect> {
        self.marquee.as_ref()?.rect
    }

    pub fn symbol(&self) -> String {
        format!("{}{}", music::NAMES[self.key], SUFFIXES[self.quality])
    }
    pub fn overview_end(&self, s: &State) -> u32 {
        let parts = self.overview(s);
        parts.iter().flatten().map(|p| p.end).max().unwrap_or(0)
    }
    pub(super) fn overview(&self, s: &State) -> std::cell::Ref<'_, [Vec<Part>; PLAYERS]> {
        let stamp = s.project.arrangement().map(|a| {
            let address = |s: Option<&str>| s.map_or(0, |text| text.as_ptr() as usize);
            (
                a.number,
                s.history.at(),
                s.project.ppq,
                address(a.timeline.arranger.as_deref()),
                address(a.timeline.arranger_drafts.as_deref()),
            )
        });
        if self.overview.borrow().revision != stamp {
            let bar = s.project.bar_ticks().max(1);
            let mut pending = drafts::read(&s.project).players;
            let parts = std::array::from_fn(|role| {
                pending[role]
                    .take()
                    .and_then(|mut d| d.prepare(&s.project, role).then_some(d.cfg))
                    .or_else(|| playlist_player(&s.project, role))
                    .map_or_else(Vec::new, |cfg| section_parts(&cfg, bar))
            });
            *self.overview.borrow_mut() = Overview {
                revision: stamp,
                parts,
            };
        }
        std::cell::Ref::map(self.overview.borrow(), |overview| &overview.parts)
    }
    pub fn parts(&self, s: &State, f: &Form) -> [Vec<Part>; PLAYERS] {
        let mut parts = self.overview(s).clone();
        parts[f.edit_role] = section_parts(&f.cfg, f.bar);
        parts
    }
}

fn section_parts(cfg: &Settings, bar: u32) -> Vec<Part> {
    if cfg.no_parts {
        return Vec::new();
    }
    cfg.ranges(bar)
        .into_iter()
        .zip(&cfg.sections)
        .filter(|((start, end), _)| end > start)
        .map(|((start, end), section)| Part {
            name: section.name.clone(),
            start,
            end,
        })
        .collect()
}

pub(super) fn data(project: &Project) -> &[ArrangerChord] {
    project
        .arrangement()
        .map_or(&[][..], |a| &a.timeline.arranger_chords)
}

pub(super) fn insert(chart: &mut Vec<ArrangerChord>, chord: ArrangerChord) {
    let end = chord.end();
    let mut right = Vec::new();
    chart.retain_mut(|old| {
        let old_end = old.end();
        if old_end <= chord.tick || old.tick >= end {
            return true;
        }
        if old_end > end {
            right.push(ArrangerChord {
                tick: end,
                length: old_end - end,
                symbol: old.symbol.clone(),
            });
        }
        if old.tick < chord.tick {
            old.length = chord.tick - old.tick;
            true
        } else {
            false
        }
    });
    chart.extend(right);
    chart.push(chord);
    chart.sort_by_key(|c| c.tick);
}

pub(super) fn can_edit(f: &Form) -> bool {
    f.independent && f.edit_role != 0 && crate::workspace_visibility::shown(CHART_VISIBLE)
}

pub(super) fn command(app: &mut App, f: &mut Form, hit: Hit) {
    let copy_drag = app.shift;
    let s = &mut app.state;
    if !can_edit(f) || s.project.arrangement().map_or(0, |a| a.number) != f.origin {
        return;
    }
    if hit == Hit::Follow && f.edit_role != 0 {
        f.cfg.ignore_arranger_chords = !f.cfg.ignore_arranger_chords;
        f.draft_dirty = true;
        drafts::save(app, f);
        return;
    }
    let zoom_limit = match hit {
        Hit::ZoomAt(..) => f.cfg.grid.advance(0, f.song_bounds(s).2, f.bar),
        _ => 0,
    };
    let view = &mut f.chord_editor;
    if matches!(hit, Hit::Span(..) | Hit::Edge(..)) {
        return;
    }
    f.notes.focused = false;
    f.styles.search_focus = false;
    view.focused = true;
    match hit {
        Hit::Key(key) if key < music::NAMES.len() => {
            view.brush = None;
            view.key = key;
            return;
        }
        Hit::Quality(quality) if quality < SUFFIXES.len() => {
            view.brush = None;
            view.quality = quality;
            return;
        }
        Hit::Bars => {
            view.brush = None;
            view.two_bars = !view.two_bars;
            return;
        }
        Hit::Select(tick) => {
            view.selection.clear();
            view.selected = Some(f.cfg.grid.floor(tick, f.bar));
            return;
        }
        Hit::Source(Source::Block(tick)) => {
            view.brush = data(&s.project).iter().find(|c| c.tick == tick).cloned();
            if !view.selection.contains(&tick) {
                view.selection = BTreeSet::from([tick]);
            }
            view.selected = Some(tick);
            return;
        }
        Hit::SelectAll | Hit::InvertSelection => {
            view.selection = data(&s.project)
                .iter()
                .filter(|c| hit == Hit::SelectAll || !view.selection.contains(&c.tick))
                .map(|c| c.tick)
                .collect();
            return;
        }
        Hit::ZoomAt(a, b, tick, inward) => {
            let current = b.saturating_sub(a).max(1);
            let length = if inward {
                current
                    .div_ceil(2)
                    .max(u32::from(s.project.ppq).div_ceil(4).max(1))
            } else {
                current.saturating_mul(2)
            };
            let offset =
                (u64::from(tick.saturating_sub(a)) * u64::from(length) / u64::from(current)) as u32;
            let limit = zoom_limit.max(1);
            let length = length.min(limit);
            let start = tick
                .saturating_sub(offset)
                .min(limit.saturating_sub(length));
            f.chord_editor.zoom = Some((start, start + length));
            f.fit_song = false;
            f.view_bar = f.cfg.grid.number(start, f.bar).saturating_sub(1);
            f.zoom_bars = (f.cfg.grid.number(start + length - 1, f.bar) - f.view_bar).max(1);
            return;
        }
        Hit::ZoomSelection => {
            let mut picked = data(&s.project)
                .iter()
                .filter(|c| view.selection.contains(&c.tick));
            if let Some(first) = picked.next() {
                let end = picked.last().unwrap_or(first).end();
                let margin = ((end - first.tick) / 8).max(1);
                let start = first.tick.saturating_sub(margin);
                let end = end.saturating_add(margin);
                view.zoom = Some((start, end));
                f.fit_song = false;
                f.view_bar = f.cfg.grid.number(start, f.bar).saturating_sub(1);
                f.zoom_bars = (f.cfg.grid.number(end.saturating_sub(1), f.bar) - f.view_bar).max(1);
            }
            return;
        }
        Hit::Deselect => {
            view.selection.clear();
            return;
        }
        _ => {}
    }
    let previous = data(&s.project).to_vec();
    let prior_selection = view.selection_state();
    let mut next = previous.clone();
    match hit {
        Hit::Undo | Hit::Redo => {
            let (from, to) = if hit == Hit::Undo {
                (&mut view.undo, &mut view.redo)
            } else {
                (&mut view.redo, &mut view.undo)
            };
            let Some(value) = from.pop() else { return };
            to.push(Edit {
                chords: previous.clone(),
                selection: prior_selection.clone(),
            });
            next = value.chords;
            view.restore_selection(value.selection);
        }
        Hit::Copy | Hit::Cut | Hit::Duplicate => {
            let chords: Vec<_> = previous
                .iter()
                .filter(|c| view.selection.contains(&c.tick))
                .cloned()
                .collect();
            let Some(origin) = chords.first().map(|c| c.tick) else {
                return;
            };
            if hit == Hit::Duplicate {
                let start = chords.last().unwrap().end();
                let Some(copied) = shift_chords(chords, i64::from(start) - i64::from(origin))
                else {
                    return;
                };
                replace_selection(view, &mut next, copied, start);
            } else {
                view.clipboard = shift_chords(chords, -i64::from(origin)).unwrap_or_default();
                if hit == Hit::Copy {
                    return;
                }
                next.retain(|c| !view.selection.contains(&c.tick));
                view.selection.clear();
                view.selected = Some(origin);
            }
        }
        Hit::Paste => {
            if view.clipboard.is_empty() {
                return;
            }
            let start = view.selected.unwrap_or(s.playlist.pos);
            let Some(chords) = shift_chords(view.clipboard.clone(), i64::from(start)) else {
                return;
            };
            replace_selection(view, &mut next, chords, start);
        }
        Hit::Remove => {
            next.retain(|c| !view.selection.contains(&c.tick));
            view.selection.clear();
        }
        Hit::Resize(from, left, to) => {
            let Some(i) = next.iter().position(|c| c.tick == from) else {
                return;
            };
            let mut chord = next.remove(i);
            let (a, b) = if left {
                (to.min(chord.end() - 1), chord.end())
            } else {
                (from, to.max(from + 1))
            };
            if (a, b) == (from, chord.end()) {
                return;
            }
            chord.tick = a;
            chord.length = b - a;
            replace_selection(view, &mut next, vec![chord], a);
        }
        Hit::Slice(from, at) => {
            let Some(i) = next
                .iter()
                .position(|c| c.tick == from && from < at && at < c.end())
            else {
                return;
            };
            let right = ArrangerChord {
                tick: at,
                length: next[i].end() - at,
                symbol: next[i].symbol.clone(),
            };
            next[i].length = at - from;
            next.insert(i + 1, right);
            view.selection = BTreeSet::from([from, at]);
            view.selected = Some(at);
        }
        Hit::Paint(start, end) => {
            let mut brush = Vec::new();
            let (mut at, last) = (start.min(end), start.max(end));
            let mut blocks = previous.iter().peekable();
            let symbol = view
                .brush
                .as_ref()
                .map_or_else(|| view.symbol(), |c| c.symbol.clone());
            while at <= last {
                while blocks.peek().is_some_and(|c| c.end() <= at) {
                    blocks.next();
                }
                if let Some(c) = blocks.peek()
                    && c.tick <= at
                {
                    at = c.end();
                    if at == u32::MAX {
                        break;
                    }
                    continue;
                }
                let end = view
                    .brush
                    .as_ref()
                    .map_or_else(
                        || {
                            f.cfg
                                .grid
                                .advance(at, if view.two_bars { 2 } else { 1 }, f.bar)
                        },
                        |c| at.saturating_add(c.length),
                    )
                    .min(blocks.peek().map_or(u32::MAX, |c| c.tick));
                if end <= at {
                    break;
                }
                if brush.len() == 1024 {
                    f.message = "Brush stroke exceeds 1,024 chords.".into();
                    return;
                }
                brush.push(ArrangerChord {
                    tick: at,
                    length: end - at,
                    symbol: symbol.clone(),
                });
                at = end;
            }
            if brush.is_empty() {
                return;
            }
            view.selection = brush.iter().map(|c| c.tick).collect();
            view.selected = view.selection.first().copied();
            next.extend(brush);
            next.sort_by_key(|c| c.tick);
        }
        Hit::MoveBlock(from, start) => {
            move_blocks(view, &previous, &mut next, from, start, copy_drag);
        }
        Hit::Add(source) | Hit::Drop(source, _) => {
            let pointer = match hit {
                Hit::Drop(_, tick) => tick,
                _ => view.selected.unwrap_or_else(|| {
                    if f.cfg.no_parts {
                        s.playlist.pos
                    } else {
                        f.cfg.bar_cursor(f.section, f.bar_index, f.bar)
                    }
                }),
            };
            let start = f.cfg.grid.floor(pointer, f.bar);
            match source {
                Source::Block(from) => {
                    move_blocks(view, &previous, &mut next, from, start, copy_drag)
                }
                Source::Chord | Source::Progression(_) => {
                    let names = match source {
                        Source::Chord => vec![view.symbol()],
                        Source::Progression(i) => music::progression_in(view.key, i, f.cfg.scale).to_vec(),
                        _ => unreachable!(),
                    };
                    let mut at = start;
                    view.selection.clear();
                    for symbol in names {
                        let end = f
                            .cfg
                            .grid
                            .advance(at, if view.two_bars { 2 } else { 1 }, f.bar);
                        if end <= at {
                            break;
                        }
                        insert(
                            &mut next,
                            ArrangerChord {
                                tick: at,
                                length: end - at,
                                symbol,
                            },
                        );
                        view.selection.insert(at);
                        at = end;
                    }
                    view.selected = Some(start);
                }
            }
        }
        _ => return,
    }
    if next == previous {
        return;
    }
    if !matches!(hit, Hit::Undo | Hit::Redo) {
        if view.undo.len() >= 16 {
            view.undo.remove(0);
        }
        view.undo.push(Edit {
            chords: previous,
            selection: prior_selection,
        });
        view.redo.clear();
    }
    let snapshot = Snap::ScoreArrangement(
        s.project.arrangements.clone(),
        s.project.current_arrangement,
        s.song_mode,
    );
    history::record(s, "Edit Arranger chord chart", snapshot);
    pl::arr_mut(s).timeline.arranger_chords = next;
    s.piano.dirty = true;
}

fn move_blocks(
    view: &mut View,
    previous: &[ArrangerChord],
    next: &mut Vec<ArrangerChord>,
    from: u32,
    start: u32,
    copy: bool,
) {
    let picked = |c: &ArrangerChord| {
        c.tick == from || (view.selection.contains(&from) && view.selection.contains(&c.tick))
    };
    let chords: Vec<_> = previous.iter().filter(|c| picked(c)).cloned().collect();
    let Some(first) = chords.first() else {
        return;
    };
    let delta = (i64::from(start) - i64::from(from)).max(-i64::from(first.tick));
    if delta == 0 {
        return;
    }
    let Some(chords) = shift_chords(chords, delta) else {
        return;
    };
    if !copy {
        next.retain(|c| !picked(c));
    }
    replace_selection(view, next, chords, (i64::from(from) + delta) as u32);
}

fn shift_chords(mut chords: Vec<ArrangerChord>, delta: i64) -> Option<Vec<ArrangerChord>> {
    for chord in &mut chords {
        chord.tick = u32::try_from(i64::from(chord.tick) + delta).ok()?;
        chord.tick.checked_add(chord.length)?;
    }
    Some(chords)
}

fn replace_selection(
    view: &mut View,
    chart: &mut Vec<ArrangerChord>,
    chords: Vec<ArrangerChord>,
    start: u32,
) {
    view.selection = chords.iter().map(|c| c.tick).collect();
    view.selected = Some(start);
    for chord in chords {
        insert(chart, chord);
    }
}

pub(crate) fn click_block(app: &mut App, from: u32, pointer: Option<u32>) {
    let Some(Body::Arranger(f)) = app.state.dialogs.last().map(|m| &m.body) else {
        return;
    };
    let hit = if f.slicing {
        let Some(tick) = pointer else {
            return;
        };
        Hit::Slice(from, app.arranger_slice_tick(tick))
    } else if f.extra_tool == Some(pl::PlTool::Zoom) {
        Hit::ZoomSelection
    } else if f.extra_tool == Some(pl::PlTool::Delete) {
        Hit::Remove
    } else {
        return;
    };
    super::command(app, super::Hit::Chart(hit));
}

pub(crate) fn press(app: &mut App, hit: Hit, x: f32, y: f32) -> bool {
    use crate::{app::Drag, dialog::Body};
    if !matches!(
        hit,
        Hit::Span(..) | Hit::Edge(..) | Hit::Source(Source::Block(_))
    ) {
        return false;
    }
    let Some(tick) = app.arranger_chord_tick(x, y) else {
        return false;
    };
    let Some(Body::Arranger(f)) = app.state.dialogs.last().map(|m| &m.body) else {
        return false;
    };
    if !can_edit(f) {
        return false;
    }
    let select = f.select_tool
        || app.ctrl
        || crate::input_bindings::arranger_marquee(
            !matches!(hit, Hit::Span(..)),
            matches!(hit, Hit::Edge(..)),
            app.ctrl,
            app.alt,
            app.shift,
        );
    if !select {
        if let Hit::Edge(from, left) = hit {
            let edge = data(&app.state.project)
                .iter()
                .find(|c| c.tick == from)
                .map(|c| if left { c.tick } else { c.end() });
            if let Some(edge) = edge
                && app.begin_arranger_edge(super::Hit::Chart(hit), edge, x)
            {
                super::command(app, super::Hit::Chart(Hit::Source(Source::Block(from))));
                return true;
            }
        } else if matches!(hit, Hit::Span(..)) && f.extra_tool == Some(pl::PlTool::Paint) {
            let start = app.arranger_slice_tick(tick);
            app.drag = Some(Drag::ArrangerChordBrush { start });
            return true;
        }
        return false;
    }
    let Some(Body::Arranger(f)) = app.state.dialogs.last_mut().map(|m| &mut m.body) else {
        return false;
    };
    let view = &mut f.chord_editor;
    let before = view.selection_state();
    f.notes.focused = false;
    f.styles.search_focus = false;
    view.focused = true;
    if !app.shift {
        view.selection.clear();
    }
    let at = match hit {
        Hit::Source(Source::Block(at)) | Hit::Edge(at, _) => {
            if !view.selection.insert(at) {
                view.selection.remove(&at);
            }
            at
        }
        _ => f.cfg.grid.floor(tick, f.bar),
    };
    view.selected = Some(at);
    view.marquee = Some(Marquee {
        origin: (x, y),
        before,
        extend: app.shift,
        rect: None,
    });
    app.drag = Some(Drag::ArrangerChordMarquee);
    app.invalidate();
    true
}

pub(crate) fn marquee(app: &mut App, x: f32, y: f32) {
    use crate::{
        app::Action,
        dialog::{Body, DHit},
    };
    let Some(Body::Arranger(f)) = app.state.dialogs.last_mut().map(|m| &mut m.body) else {
        return;
    };
    let Some(drag) = f.chord_editor.marquee.as_mut() else {
        return;
    };
    let (x0, y0) = drag.origin;
    if drag.rect.is_none() && (x - x0).hypot(y - y0) < 3. {
        return;
    }
    let rect = Rect::new(
        x.min(x0),
        y.min(y0),
        (x - x0).abs().max(1.),
        (y - y0).abs().max(1.),
    );
    let mut ticks: BTreeSet<_> = app
        .hits
        .iter()
        .filter_map(|h| {
            let Action::Dlg(DHit::Arranger(super::Hit::Chart(Hit::Source(Source::Block(tick))))) =
                h.action
            else {
                return None;
            };
            (h.rect.x < rect.right()
                && h.rect.right() > rect.x
                && h.rect.y < rect.bottom()
                && h.rect.bottom() > rect.y)
                .then_some(tick)
        })
        .collect();
    if drag.extend {
        ticks = drag
            .before
            .ticks
            .symmetric_difference(&ticks)
            .copied()
            .collect();
    }
    f.chord_editor.selection = ticks;
    drag.rect = Some(rect);
    app.invalidate();
}

pub(crate) fn finish_marquee(app: &mut App, cancel: bool) {
    app.drag = None;
    if let Some(crate::dialog::Body::Arranger(f)) =
        app.state.dialogs.last_mut().map(|m| &mut m.body)
        && let Some(drag) = f.chord_editor.marquee.take()
    {
        if cancel {
            f.chord_editor.restore_selection(drag.before);
        } else if drag.rect.is_some()
            && let Some(&first) = f.chord_editor.selection.first()
        {
            f.chord_editor.selected = Some(first);
        }
    }
    app.invalidate();
}

pub(crate) fn key(app: &mut App, key: &winit::keyboard::Key, ctrl: bool, alt: bool, shift: bool) {
    use crate::playlist::{Cmd, PlTool};
    use winit::keyboard::{Key, NamedKey};
    let run = |app: &mut App, hit| super::command(app, super::Hit::Chart(hit));
    let mapped = crate::input_bindings::arranger_keys(&app.state, key, ctrl, alt, shift);
    let hit = match key {
        Key::Named(NamedKey::Space) if mapped.is_none() => {
            super::command(app, super::Hit::PlaylistTransport);
            return;
        }
        Key::Named(NamedKey::Escape) if mapped.is_none() => {
            if let Some(crate::dialog::Body::Arranger(f)) =
                app.state.dialogs.last().map(|m| &m.body)
                && f.chord_editor.selection.is_empty()
            {
                super::command(app, super::Hit::PlayerTab(PlayerTab::Instrument));
                return;
            }
            Hit::Deselect
        }
        Key::Named(NamedKey::Delete | NamedKey::Backspace) if mapped.is_none() && !ctrl && !alt => {
            Hit::Remove
        }
        Key::Character(k)
            if mapped.is_none()
                && ctrl
                && !alt
                && (k.eq_ignore_ascii_case("y") || shift && k.eq_ignore_ascii_case("z")) =>
        {
            Hit::Redo
        }
        _ => {
            let commands = mapped.unwrap_or_else(|| {
                if ctrl
                    && (shift || alt)
                    && matches!(key,Key::Character(k) if k.eq_ignore_ascii_case("c"))
                {
                    return Vec::new();
                }
                pl::clip_shortcut(key, ctrl, alt, shift)
                    .or_else(|| match key {
                        Key::Character(k) if !ctrl && !alt => PlTool::from_letter(k).map(Cmd::Tool),
                        _ => None,
                    })
                    .into_iter()
                    .collect()
            });
            for cmd in commands {
                let hit = match cmd {
                    Cmd::SelectAll => Hit::SelectAll,
                    Cmd::Deselect => Hit::Deselect,
                    Cmd::InvertSelection => Hit::InvertSelection,
                    Cmd::Copy => Hit::Copy,
                    Cmd::Cut => Hit::Cut,
                    Cmd::Paste => Hit::Paste,
                    Cmd::Duplicate => Hit::Duplicate,
                    Cmd::Delete => Hit::Remove,
                    Cmd::Undo => Hit::Undo,
                    Cmd::ZoomSelection => Hit::ZoomSelection,
                    Cmd::Tool(tool) => {
                        if let Some(timeline) = clip_edit::tool_hit(tool) {
                            super::command(app, timeline);
                        }
                        continue;
                    }
                    Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomAll => {
                        let timeline = match cmd {
                            Cmd::ZoomIn => super::Hit::ZoomSong(1),
                            Cmd::ZoomOut => super::Hit::ZoomSong(-1),
                            _ => super::Hit::FitSong,
                        };
                        super::command(app, timeline);
                        continue;
                    }
                    _ => continue,
                };
                run(app, hit);
            }
            return;
        }
    };
    run(app, hit);
}

/// Generate per-placement note pitches in the rendering copy. Stored MIDI, clip
/// positions, drum parts, and other uses of the same source pattern stay intact.
pub(crate) fn apply_to_playback(project: &mut Project) {
    let Some(arr) = project.arrangement() else {
        return;
    };
    if arr.timeline.arranger_chords.is_empty() {
        return;
    }
    let Some(sessions) = arr
        .timeline
        .arranger
        .as_deref()
        .and_then(|text| serde_json::from_str::<PlayerSessions>(text).ok())
    else {
        return;
    };
    let patterns: std::collections::HashMap<_,_> = sessions
        .players
        .into_iter()
        .skip(1)
        .flatten()
        .filter(|cfg| !cfg.ignore_arranger_chords && cfg.valid())
        .flat_map(|cfg| {
            cfg.links.into_iter().filter(|l|(1..PLAYERS).contains(&l.role))
                .map(move |l|(l.number,cfg.sections[l.section].direction.protected.clone()))
        })
        .collect();
    if patterns.is_empty() {
        return;
    }
    let mut next = project.patterns.iter().map(|p| p.number).max().unwrap_or(0);
    let chart = &arr.timeline.arranger_chords;
    let edits: Vec<_> = arr
        .clips
        .iter()
        .chain(&arr.timeline.arranger_clips)
        .enumerate()
        .filter_map(|(index, clip)| {
            let ClipSource::Pattern(number) = clip.source else {
                return None;
            };
            let protected=patterns.get(&number)?;
            if !chart
                    .iter()
                    .any(|c| c.tick < clip.end() && c.end() > clip.position)
            {
                return None;
            }
            let mut pattern = project.pattern(number)?.clone();
            let offset = clip.window.map_or(0., |w| f64::from(w.0.max(0.)));
            let rate = clip.pattern_rate();
            if !voicing::transpose_with(&mut pattern, false, false, |position| {
                let local = ((f64::from(position) - offset) / rate).max(0.);
                if local >= f64::from(clip.length) || protected.iter().any(|&(a,b)|(a..b).contains(&(local as u32))) {
                    return None;
                }
                let tick = clip.position.saturating_add(local as u32);
                let i = chart.partition_point(|c| c.tick <= tick);
                chart
                    .get(i.checked_sub(1)?)
                    .filter(|c| tick < c.end())
                    .map(|c| c.symbol.as_str())
            }) {
                return None;
            }
            next = next.checked_add(1)?;
            pattern.number = next;
            Some((index, pattern))
        })
        .collect();
    let Some(arr) = project.arrangement_mut() else {
        return;
    };
    let mut clips = arr
        .clips
        .iter_mut()
        .chain(&mut arr.timeline.arranger_clips)
        .enumerate();
    let mut patterns = Vec::with_capacity(edits.len());
    for (index, pattern) in edits {
        if let Some((_, clip)) = clips.find(|(i, _)| *i == index) {
            clip.source = ClipSource::Pattern(pattern.number);
            patterns.push(pattern);
        }
    }
    project.patterns.extend(patterns);
}
