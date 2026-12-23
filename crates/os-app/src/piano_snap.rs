// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The piano roll's snap (the toolbar's magnet button): the Snap menu and Stock note lengths, and where notes, the
//! play-start marker, time selections and event-panel points land.
// spec: ui/piano-snap.md

use crate::app::State;
use crate::piano::{self, Geom};
use crate::piano_tools::NCmd;
use crate::playlist::{Cmd, Mark, PItem, Popup, Snap};
use crate::snap::EditorSnap;

/// From this zoom (px per beat) up, Line does not snap (§4: FL's maximum zoom; §8).
const NO_LINE_PPB: f32 = 768.0;
/// Line takes the smallest unit at least this wide (§4).
const LINE_MIN_PX: f32 = 10.0;
/// Events and Markers catch a target this close (§3).
const CATCH_PX: f32 = 5.0;

/// Line's unit at a zoom (§4): the smallest of step, 1/2 beat, beat and bar at least 10 px wide; one tick from
/// 768 px per beat up.
pub fn line_unit(ppq: u32, px_per_beat: f32) -> u32 {
    if px_per_beat >= NO_LINE_PPB {
        return 1;
    }
    let px = |u: u32| u as f32 * px_per_beat / ppq as f32;
    [ppq / 4, ppq / 2, ppq].into_iter().find(|&u| u > 0 && px(u) >= LINE_MIN_PX).unwrap_or(ppq * 4).max(1)
}

/// A setting's unit in ticks at a zoom, Main read as `global` (§3); None for (none), Events and Markers.
pub fn unit_of(snap: EditorSnap, global: Snap, ppq: u32, px_per_beat: f32) -> Option<u32> {
    match snap.grid(global)? {
        Snap::None => None,
        Snap::Line | Snap::Cell => Some(line_unit(ppq, px_per_beat)),
        sn => Some(sn.ticks(ppq, 0.0)),
    }
}

fn ppq(s: &State) -> u32 {
    u32::from(s.project.ppq.max(4))
}

/// The current setting's unit at the piano roll's zoom.
pub fn unit(s: &State) -> Option<u32> {
    unit_of(s.piano.snap, s.global_snap.now, ppq(s), s.piano.px_per_beat)
}

pub(crate) fn detail(s:&State)->Option<crate::detailed_grid::Grid>{
    crate::detailed_grid::Grid::new(s.piano.snap.grid(s.global_snap.now)?,s.global_snap.swing,0,ppq(s),unit(s)?)
}

/// What Events and Markers catch (§3): the starts and ends of the pattern's notes (the other channels' too while
/// ghost channels show), or its time markers. `skip`: notes being dragged.
fn targets(s: &State, skip: &[usize]) -> Vec<u32> {
    match s.piano.snap {
        EditorSnap::Events => {
            let ch = piano::channel(s);
            let ghosts = s.piano.ghosts && piano::active_clip(s).is_none();
            let notes = piano::notes(s);
            // Event snapping visits all notes. Index a large selection once
            // instead of scanning it again at every candidate.
            let excluded = if skip.len() > 8 {
                let mut mask = vec![false; notes.len()];
                for &i in skip {
                    if let Some(entry) = mask.get_mut(i) { *entry = true; }
                }
                Some(mask)
            } else { None };
            notes.iter().enumerate()
                .filter(|&(i, n)| (ghosts || Some(n.channel) == ch)
                    && !excluded.as_ref().map_or_else(|| skip.contains(&i), |mask| mask[i]))
                .flat_map(|(_, n)| [n.position, n.position + piano::shown_len(s, n)])
                .collect()
        }
        EditorSnap::Markers => s.project.pattern(s.pattern).map_or(Vec::new(), |p| p.markers.iter().map(|m| m.position).collect()),
        _ => Vec::new(),
    }
}

/// The target nearest `tick` within 5 px.
fn catch(targets: &[u32], tick: f32, ppt: f32) -> Option<u32> {
    targets
        .iter()
        .map(|&t| (t, (t as f32 - tick).abs() * ppt))
        .filter(|&(_, px)| px <= CATCH_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(t, _)| t)
}

/// The nearest visible snap target within a small screen-space distance.
pub(crate) fn nearby(s: &State, g: &Geom, tick: f32, threshold: f32) -> Option<u32> {
    let close = |target: u32| (g.x_of(target as f32) - g.x_of(tick)).abs() <= threshold;
    let Some(unit) = unit(s) else {
        return catch(&targets(s, &[]), tick, g.ppt);
    };
    if s.piano.snap.grid(s.global_snap.now) == Some(Snap::Bar) {
        let region = g.bars.partition_point(|r| r.0 as f32 <= tick).saturating_sub(1);
        let &(start, length, _) = g.bars.get(region)?;
        let nearest = ((tick - start as f32).max(0.) / length as f32).round() as u32;
        let next = g.bars.get(region + 1).map_or(u32::MAX, |r| r.0);
        let target = start.saturating_add(nearest.saturating_mul(length)).min(next);
        return close(target).then_some(target);
    }
    if let Some(grid)=detail(s){
        let t=grid.snap(tick.into(),false);
        return close(t).then_some(t);
    }
    let nearest = (tick.max(0.) / unit as f32).round() as u32;
    let target = nearest.saturating_mul(unit);
    close(target).then_some(target)
}

/// General editor clicks use the nearest unit (§5), or the containing unit in Cell mode. Without a unit,
/// use the tick under the pointer unless Events or Markers catches a nearby target. Alt bypasses snapping.
pub fn place(s: &State, g: &Geom, tick: f32, alt: bool) -> u32 {
    let t = tick.max(0.0);
    if alt {
        return t as u32;
    }
    if let Some(c) = catch(&targets(s, &[]), t, g.ppt) {
        return c;
    }
    if let Some(grid)=detail(s){return grid.snap(t.into(),s.piano.snap.grid(s.global_snap.now)==Some(Snap::Cell));}
    match unit(s) {
        Some(u) if s.piano.snap.grid(s.global_snap.now) == Some(Snap::Cell) => t as u32 / u * u,
        Some(u) => (t / u as f32).round() as u32 * u,
        None => t as u32,
    }
}

/// New notes start in the grid cell the pointer is over. Alt, Events and Markers retain their own placement rules.
pub fn place_note(s: &State, g: &Geom, tick: f32, alt: bool) -> u32 {
    let Some(unit) = unit(s).filter(|_| !alt) else {
        return place(s, g, tick, alt);
    };
    let tick = tick.max(0.0) as u32;
    let position = if let Some(grid)=detail(s) {grid.snap(tick.into(),true)} else if s.piano.snap.grid(s.global_snap.now) == Some(Snap::Bar) {
        let region = g.bars.partition_point(|&(start, _, _)| start <= tick).saturating_sub(1);
        let (start, length, _) = g.bars[region];
        start + (tick - start) / length * length
    } else {
        tick - tick % unit
    };
    // The first visible cell of a trimmed clip can start before its source range.
    g.source_window.map_or(position, |(start, _)| position.max(start.ceil() as u32))
}

/// A move's or resize's distance (§5, §8): rounded to the unit, whole ticks without one; for Events and Markers
/// the dragged edge (at `from`) goes to a target within 5 px. Alt: no snapping. `skip`: the dragged notes.
pub fn delta(s: &State, g: &Geom, from: u32, dt: f32, alt: bool, skip: &[usize]) -> i64 {
    if alt {
        return dt.round() as i64;
    }
    if let Some(c) = catch(&targets(s, skip), from as f32 + dt, g.ppt) {
        return i64::from(c) - i64::from(from);
    }
    if let Some(grid)=detail(s){
        let origin=if s.global_snap.absolute {from} else {grid.snap(from.into(),false)};
        return i64::from(grid.snap(f64::from(origin)+f64::from(dt),false))-i64::from(origin);
    }
    if s.global_snap.absolute && unit(s).is_some(){
        if s.piano.snap.grid(s.global_snap.now)==Some(Snap::Bar){
            let t=(from as f32+dt).max(0.);
            let i=g.bars.partition_point(|r|r.0 as f32<=t).saturating_sub(1);
            let (start,length,_)=g.bars[i];
            let line=start.saturating_add((((t-start as f32)/length as f32).round() as u32).saturating_mul(length));
            return i64::from(line.min(g.bars.get(i+1).map_or(u32::MAX,|r|r.0)))-i64::from(from);
        }
        let u=unit(s).unwrap();
        return ((f64::from(from)+f64::from(dt))/f64::from(u)).round() as i64*i64::from(u)-i64::from(from);
    }
    match unit(s) {
        Some(u) => (dt / u as f32).round() as i64 * i64::from(u),
        None => dt.round() as i64,
    }
}

/// The start of the unit `tick` is in (the tick itself without a unit): the event panel's channel lanes set a
/// point in every unit the pointer crosses (§8).
pub fn cell(s: &State, tick: f32) -> u32 {
    let t = tick.max(0.0) as u32;
    if let Some(grid)=detail(s){return grid.snap(t.into(),true);}
    unit(s).map_or(t, |u| t - t % u)
}

/// The Snap menu (§2). The caller opens it 11 px left of and below the button's centre (§1).
pub fn snap_menu(s: &State, x: f32, y: f32) -> Popup {
    let now = s.piano.snap;
    let radio = |p: EditorSnap| PItem::new(p.label(), Cmd::Piano(NCmd::Snap(p))).mark(Mark::Radio(now == p));
    let mut items = vec![radio(EditorSnap::Main), PItem::sep(), radio(EditorSnap::Grid(Snap::Line)), radio(EditorSnap::Grid(Snap::Cell)), PItem::sep()];
    items.extend(Snap::MENU.iter().filter(|sn| !matches!(sn, Snap::Line | Snap::Cell)).map(|&sn| radio(EditorSnap::Grid(sn))));
    items.extend([PItem::sep(), radio(EditorSnap::Events), radio(EditorSnap::Markers)]);
    crate::detailed_grid::Control::Piano.append(s,&mut items);
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// The right-click menu (§7): the length of the next notes drawn.
pub fn lengths_menu(x: f32, y: f32) -> Popup {
    let mut items = vec![PItem::head("Stock note lengths")];
    items.extend(Snap::MENU.iter().filter(|sn| !matches!(sn, Snap::Line | Snap::Cell | Snap::None)).map(|&sn| PItem::new(sn.label(), Cmd::Piano(NCmd::StockLength(sn)))));
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Pick a Snap menu entry (kept in the user folder, §8).
pub fn set(s: &mut State, p: EditorSnap) -> String {
    s.piano.snap = p;
    crate::snap::save(s);
    format!("Piano roll snap: {}", p.label())
}

pub fn wheel(s: &mut State, delta: f32) -> String {
    let choices: Vec<_> = std::iter::once(EditorSnap::Main)
        .chain(Snap::MENU.iter().copied().map(EditorSnap::Grid))
        .chain([EditorSnap::Events, EditorSnap::Markers]).collect();
    let current = choices.iter().position(|v| *v == s.piano.snap).unwrap_or(0) as i32;
    let steps = (delta.abs().round().max(1.0) * delta.signum()) as i32;
    set(s, choices[(current + steps).clamp(0, choices.len() as i32 - 1) as usize])
}

/// Pick a stock note length: the next notes drawn get it, the snap is unchanged (§7).
pub fn set_length(s: &mut State, sn: Snap) -> String {
    s.piano.last_len = sn.ticks(ppq(s), 0.0);
    format!("New notes: {}", sn.label())
}

/// The button's hint (§8).
pub fn hint(s: &State) -> String {
    format!("Snap to grid: {} (right-click: stock note lengths)", s.piano.snap.label())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_follows_the_zoom() {
        // §4 at PPQ 96: a step down to 10 px wide, then 1/2 beat, beat, bar; none at FL's maximum zoom.
        assert_eq!(line_unit(96, 768.0), 1);
        assert_eq!(line_unit(96, 1600.0), 1);
        assert_eq!(line_unit(96, 747.8), 24);
        assert_eq!(line_unit(96, 96.0), 24);
        assert_eq!(line_unit(96, 40.0), 24);
        assert_eq!(line_unit(96, 39.0), 48);
        assert_eq!(line_unit(96, 20.0), 48);
        assert_eq!(line_unit(96, 19.0), 96);
        assert_eq!(line_unit(96, 10.0), 96);
        assert_eq!(line_unit(96, 6.0), 384);
        // The fixed units at PPQ 96 and the settings without one.
        let u = |p: EditorSnap| unit_of(p, Snap::Line, 96, 96.0);
        assert_eq!(u(EditorSnap::Main), Some(24));
        assert_eq!(u(EditorSnap::Grid(Snap::Cell)), Some(24));
        assert_eq!(u(EditorSnap::Grid(Snap::SixthStep)), Some(4));
        assert_eq!(u(EditorSnap::Grid(Snap::ThirdStep)), Some(8));
        assert_eq!(u(EditorSnap::Grid(Snap::ThirdBeat)), Some(32));
        assert_eq!(u(EditorSnap::Grid(Snap::Bar)), Some(384));
        assert_eq!(u(EditorSnap::Grid(Snap::None)), None);
        assert_eq!(u(EditorSnap::Events), None);
        assert_eq!(u(EditorSnap::Markers), None);
        // Main reads the global snap with the piano roll's rules.
        assert_eq!(unit_of(EditorSnap::Main, Snap::Beat, 96, 96.0), Some(96));
        assert_eq!(unit_of(EditorSnap::Main, Snap::Cell, 96, 20.0), Some(48));
        assert_eq!(unit_of(EditorSnap::Main, Snap::None, 96, 96.0), None);
    }

    #[test]
    fn note_placement_uses_signature_bars_and_the_visible_clip_start() {
        let mut app = crate::app::App::new(None);
        let s = &mut app.state;
        s.project.ppq = 96;
        s.piano.snap = EditorSnap::Grid(Snap::Bar);
        let mut g = Geom::new(s, os_ui::Rect::new(0., 0., 1000., 400.));
        g.bars = vec![(0, 384, 96), (384, 144, 48)];
        assert_eq!(place_note(s, &g, 383.9, false), 0);
        assert_eq!(place_note(s, &g, 527.9, false), 384);
        assert_eq!(place_note(s, &g, 528.1, false), 528);

        s.piano.snap = EditorSnap::Grid(Snap::Step);
        g.source_window = Some((13., 100.));
        assert_eq!(place_note(s, &g, 20., false), 13);
        assert_eq!(place_note(s, &g, 47.9, false), 24);
        assert_eq!(place_note(s, &g, 47.9, true), 47);
    }

    #[test]
    fn menus_match_the_spec() {
        let app = crate::app::App::new(None);
        let s = &app.state;
        let labels = |p: &Popup| p.items.iter().map(|i| if i.sep { "-".to_string() } else { i.label.to_string() }).collect::<Vec<_>>().join(",");
        assert_eq!(
            labels(&snap_menu(s, 0.0, 0.0)),
            "Main,-,Line,Cell,-,(none),1/6 step,1/4 step,1/3 step,1/2 step,Step,1/6 beat,1/4 beat,1/3 beat,1/2 beat,Beat,Bar,-,Events,Markers,-,Custom division...,Grid swing: 0%...,Snap relative to grid,Swing presets"
        );
        let l = labels(&lengths_menu(0.0, 0.0));
        assert_eq!(l, "Stock note lengths,1/6 step,1/4 step,1/3 step,1/2 step,Step,1/6 beat,1/4 beat,1/3 beat,1/2 beat,Beat,Bar");
    }
}
