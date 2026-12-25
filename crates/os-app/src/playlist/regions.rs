// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

#[cfg(test)]
mod tests;
// Playlist ranges. During a drag only the preview changes. Release rotates two
// adjacent half-open intervals so no destination material is overwritten.
use super::*;
use crate::history::Snap as Undo;
use os_model::timeline::{Region, TempoMap, TempoPoint};

pub const VISIBILITY: &str = "visible_playlist-regions";
const FADES: &str = "region_cut_fades";
const COLORS: [(&str, u32); 6] = [
    ("Teal", 0x29716d),
    ("Blue", 0x365d99),
    ("Rose", 0x96405b),
    ("Violet", 0x735299),
    ("Amber", 0x905423),
    ("Green", 0x42723a),
];

pub fn shown() -> bool {
    crate::workspace_visibility::shown(VISIBILITY)
}
pub fn all(s: &State) -> &[Region] {
    &crate::scoring::data(s).regions
}
pub fn height(s: &State) -> f32 {
    if !all(s).is_empty() && shown() {
        20.
    } else {
        0.
    }
}
fn fades() -> bool {
    crate::settings_file::flag(FADES, true)
}
pub fn name(s: &State, index: Option<usize>) -> String {
    index.and_then(|i| all(s).get(i)).map_or_else(
        || format!("Region {}", all(s).len() + 1),
        |r| r.name.clone(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Add,
    Rename(usize),
    Color(usize, u32),
    Remove(usize),
    Select(usize),
    Export(Option<usize>),
    ExportLoop,
    Fades,
}

pub fn menu(s: &State, index: Option<usize>) -> Vec<PItem> {
    use self::Command::*;
    let item = |title: &'static str, cmd| PItem::new(title, Cmd::Region(cmd));
    let mut items = Vec::new();
    if let Some(i) = index
        && let Some(r) = all(s).get(i)
    {
        items.extend([
            item("Select region", Select(i)),
            item("Rename...", Rename(i)),
            PItem::sub(
                "Color",
                COLORS
                    .into_iter()
                    .map(|(label, color)| {
                        item(label, Color(i, color)).mark(Mark::Radio(r.color == color))
                    })
                    .collect(),
            ),
            item("Export this region...", Export(Some(i))),
            item("Remove region (keep clips)", Remove(i)),
            PItem::sep(),
        ]);
    }
    items.push(item("Create from time selection...", Add));
    if !all(s).is_empty() {
        if index.is_none() {
            items.push(PItem::sub(
                "Select region",
                all(s)
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        PItem::new(format!("{}  {}", i + 1, r.name), Cmd::Region(Select(i)))
                    })
                    .collect(),
            ));
        }
        items.push(item("Export all regions...", Export(None)));
    }
    items.push(item("5 ms fades at audio cuts", Fades).mark(Mark::Check(fades())));
    items
}

/// Use the actual selection, including unsnapped endpoints. A matching saved
/// region gets its own commands, never the region merely under the pointer.
pub(super) fn loop_menu(s: &mut State, (x, y): (f32, f32)) {
    let Some((a, b)) = s.project.playlist_loop.filter(|&(a, b)| a < b) else { return };
    let saved = all(s).iter().position(|r| (r.start, r.end) == (a, b));
    let mut items = menu(s, saved);
    items.retain(|item| item.cmd != Cmd::Region(Command::Add));
    if saved.is_none() {
        let create = if overlaps(s, None, a, b) {
            PItem::new("Create region (overlaps another region)", Cmd::Region(Command::Add)).off()
        } else {
            PItem::new("Create region...", Cmd::Region(Command::Add))
        };
        items.splice(0..0, [
            create,
            PItem::new("Export loop...", Cmd::Region(Command::ExportLoop)),
            PItem::sep(),
        ]);
    }
    items.insert(0, PItem::head("Regions"));
    s.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
}

fn snapshot(s: &mut State, title: &'static str, clips_too: bool) {
    arr_mut(s);
    let snap = Undo::Several(vec![
        Undo::Scoring(
            s.project.arrangement_index(),
            crate::scoring::data(s).clone(),
        ),
        Undo::RegionSelection(s.project.playlist_loop),
    ]);
    if clips_too {
        snapshot_with(s, title, snap);
    } else {
        crate::history::record(s, title, snap);
    }
}

/// Ripple the labels along with the ordinary Playlist insert/delete time commands.
pub(super) fn time_edit(s: &mut State, a: u32, b: u32, insert: bool) {
    if all(s).is_empty() {
        super::snapshot(s);
        return;
    }
    snapshot(s, if insert { "Insert time" } else { "Delete time" }, true);
    let len = b - a;
    let collapse = |t: u32| t.min(a) + t.saturating_sub(b);
    arr_mut(s).timeline.regions.retain_mut(|r| {
        if insert {
            if r.start >= a {
                r.start = r.start.saturating_add(len);
            }
            if r.end > a {
                r.end = r.end.saturating_add(len);
            }
        } else {
            r.start = collapse(r.start);
            r.end = collapse(r.end);
        }
        r.start < r.end
    });
}

pub fn run(app: &mut App, cmd: Command) -> Option<String> {
    use self::Command::*;
    let at = app.mouse;
    app.invalidate();
    let s = &mut app.state;
    match cmd {
        Fades => crate::settings_file::set_flag(FADES, !fades()),
        Add => {
            let Some((a, b)) = s.project.playlist_loop.filter(|&(a, b)| a < b) else {
                return Some("Right-drag the Playlist ruler to select a time range first.".into());
            };
            if overlaps(s, None, a, b) {
                return Some(
                    "Select a range outside existing regions, or resize their edges first.".into(),
                );
            }
            start_edit(s, EditTarget::Region(None, a, b), at);
        }
        Rename(i) => {
            if let Some(r) = all(s).get(i) {
                start_edit(s, EditTarget::Region(Some(i), r.start, r.end), at);
            }
        }
        Select(i) => {
            if let Some(r) = all(s).get(i) {
                s.project.playlist_loop = Some((r.start, r.end));
            }
        }
        Remove(i) => {
            if i < all(s).len() {
                snapshot(s, "Remove region", false);
                arr_mut(s).timeline.regions.remove(i);
            }
        }
        Color(i, c) => {
            if all(s).get(i).is_some_and(|r| r.color != c) {
                snapshot(s, "Color region", false);
                arr_mut(s).timeline.regions[i].color = c;
            }
        }
        Export(index) => app.open_region_export(index),
        ExportLoop => app.open_loop_export(),
    }
    None
}

fn overlaps(s: &State, skip: Option<usize>, a: u32, b: u32) -> bool {
    a >= b
        || all(s)
            .iter()
            .enumerate()
            .any(|(i, r)| Some(i) != skip && r.start < b && a < r.end)
}
pub fn commit(s: &mut State, index: Option<usize>, a: u32, b: u32, text: &str) {
    if overlaps(s, index, a, b) {
        s.message = Some("Playlist regions cannot overlap.".into());
        return;
    }
    let name = if text.is_empty() {
        name(s, index)
    } else {
        text.chars().take(128).collect()
    };
    if let Some(i) = index {
        if all(s).get(i).is_none_or(|r| r.name == name) {
            return;
        }
        snapshot(s, "Rename region", false);
        arr_mut(s).timeline.regions[i].name = name;
    } else {
        snapshot(s, "Create region", false);
        let list = &mut arr_mut(s).timeline.regions;
        let color = COLORS[list.len() % COLORS.len()].1;
        list.push(Region {
            start: a,
            end: b,
            name,
            color,
        });
        list.sort_by_key(|r| r.start);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Start,
    Body,
    End,
}
#[derive(Clone, Copy, Debug)]
pub struct Gesture {
    index: usize,
    x: f32,
    part: Part,
}
pub fn press(app: &mut App, g: &PGeom, right: bool) {
    let (x, y) = app.mouse;
    let s = &mut app.state;
    let hit = all(s)
        .iter()
        .position(|r| x >= g.x_of(r.start as f32) && x < g.x_of(r.end as f32));
    if right {
        s.playlist.popup = Some(Popup {
            x,
            y,
            items: menu(s, hit),
            sub: None,
            scroll: [0; 2],
            cascade: Vec::new(),
        });
    } else if let Some(i) = hit {
        let r = &all(s)[i];
        let (a, b) = (g.x_of(r.start as f32), g.x_of(r.end as f32));
        let grip = ((b - a) * 0.2).min(5.);
        let part = if x - a < grip {
            Part::Start
        } else if b - x < grip {
            Part::End
        } else {
            Part::Body
        };
        app.drag = Some(Drag::Pl(PlDrag::Region(Gesture { index: i, x, part })));
    }
    app.invalidate();
}

impl Gesture {
    pub fn preview(self, s: &State, g: &PGeom, x: f32, alt: bool) -> Option<Overlay> {
        if (x - self.x).abs() < crate::hold::SLOP {
            return None;
        }
        let list = all(s);
        let r = list.get(self.index)?;
        let t = snap_round(s, g, g.tick_at(x), alt);
        let (a, b) = (r.start, r.end);
        let (start, end, edge) = match self.part {
            Part::Start => {
                let t = t.clamp(self.index.checked_sub(1).map_or(0, |i| list[i].end), b - 1);
                (t, b, t)
            }
            Part::End => {
                let t = t.clamp(
                    a + 1,
                    list.get(self.index + 1).map_or(u32::MAX, |next| next.start),
                );
                (a, t, t)
            }
            Part::Body => {
                // Dropping within another region inserts at its nearest boundary.
                let at = list
                    .iter()
                    .find(|other| other.start < t && t < other.end)
                    .map_or(t, |other| {
                        if t - other.start < other.end - t {
                            other.start
                        } else {
                            other.end
                        }
                    });
                if (a..=b).contains(&at) {
                    return None;
                }
                let start = if at < a { at } else { at - (b - a) };
                (start, start + (b - a), at)
            }
        };
        Some(Overlay::Region(start, end, edge))
    }
    pub fn finish(self, s: &mut State, g: &PGeom, x: f32, alt: bool) {
        let Some(r) = all(s).get(self.index) else {
            return;
        };
        let (a, b) = (r.start, r.end);
        let Some(Overlay::Region(start, end, edge)) = self.preview(s, g, x, alt) else {
            if (self.x - x).abs() < crate::hold::SLOP {
                s.project.playlist_loop = Some((a, b));
            }
            return;
        };
        if (a, b) == (start, end) {
            return;
        }
        if self.part == Part::Body {
            if let Err(e) = rotate(s, a, b, edge) {
                s.message = Some(e.into());
                return;
            }
        } else {
            snapshot(s, "Resize region", false);
            let r = &mut arr_mut(s).timeline.regions[self.index];
            r.start = start;
            r.end = end;
        }
        s.project.playlist_loop = Some((start, end));
    }
}

// Insert tempo anchors at cuts and make ramp end values explicit before moving
// any points, so the new neighbour cannot change a ramp's slope.
fn anchor_tempos(points: &mut Vec<TempoPoint>, cuts: [u32; 3], map: &TempoMap) {
    if points.is_empty() {
        return;
    }
    for tick in cuts {
        if let Err(i) = points.binary_search_by_key(&tick, |p| p.tick) {
            let ramp = i > 0 && i < points.len() && points[i - 1].ramp;
            points.insert(
                i,
                TempoPoint {
                    tick,
                    bpm: map.bpm(tick.into()),
                    ramp,
                    ramp_end: None,
                },
            );
        }
    }
    for i in 0..points.len() {
        if points[i].ramp {
            let end = points
                .get(i + 1)
                .map_or(points[i].bpm, |next| map.bpm(f64::from(next.tick) - 1e-7));
            points[i].ramp_end = Some(end);
        }
    }
}

fn rotate(s: &mut State, a: u32, b: u32, at: u32) -> Result<(), &'static str> {
    let [lo, mid, hi] = if at < a { [at, a, b] } else { [a, b, at] };
    let cuts = [lo, mid, hi];
    let moved = |t: u32| {
        if (lo..mid).contains(&t) {
            t + (hi - mid)
        } else if (mid..hi).contains(&t) {
            t - (mid - lo)
        } else {
            t
        }
    };
    let affected = |c: &Clip| c.position < hi && c.end() > lo;
    if clips(s).iter().any(|clip| affected(clip) && super::clip_position_locked(s, clip)) {
        return Err(super::CLIP_LOCK_MESSAGE);
    }
    if clips(s)
        .iter()
        .filter(|c| affected(c))
        .any(|c| track_info(s, c.track).is_some_and(|t| t.locked || t.frozen.is_some()))
    {
        return Err("Unlock or unfreeze the affected tracks before moving a region.");
    }
    let timeline = crate::scoring::data(s);
    if timeline.arranger_clips.iter().any(affected) {
        return Err(
            "Place the affected Arranger players in the Playlist before moving this region.",
        );
    }
    let map = s.project.tempo_map(s.tempo);
    let seconds = |t: u32| map.seconds(t.into());
    if timeline
        .videos
        .iter()
        .any(|v| v.start < seconds(hi) && v.end() > seconds(lo))
        || timeline.visuals.iter().any(|v| v.tick < hi && v.end > lo)
    {
        return Err("Move video and visual scenes outside this range before rearranging it.");
    }
    let added = cuts.into_iter().flat_map(|t| {
        clips(s)
            .iter()
            .filter(move |c| c.position < t && t < c.end())
            .map(|c| c.source)
    });
    crate::clip_effects::check_placements(s, added)?;
    snapshot(s, "Move playlist region", true);
    let fade = fades();
    // Descend so a clip spanning all three boundaries retains its original
    // left-hand index. Existing outer fades stay on the original outer ends.
    for cut in cuts.into_iter().rev() {
        for i in 0..clips(s).len() {
            let c = &clips(s)[i];
            if !(c.position < cut && cut < c.end()) {
                continue;
            }
            let audio = source_kind(s, c.source) == PickKind::Audio;
            let (start, end) = (c.position, c.end());
            let speed = if audio { audio_speed(s, c.source) } else { 1. };
            let offset = c.window.map_or(0., |w| w.0);
            let last = c.window.map(|w| w.1);
            let j = split_at(s, i, cut);
            if audio {
                let left = (seconds(cut) - seconds(start)) * 1000.;
                let right = (seconds(end) - seconds(cut)) * 1000.;
                let boundary = offset + left * speed;
                let list = &mut arr_mut(s).clips;
                list[i].window = Some((offset, boundary));
                list[j].window = Some((
                    boundary,
                    last.unwrap_or(boundary + right * speed).max(boundary),
                ));
                list[i].set_fade_out(fade.then_some(((left * 0.5).min(5.) as f32, 0.)));
                list[j].set_fade_in(fade.then_some(((right * 0.5).min(5.) as f32, 0.)));
            }
        }
    }
    let arr = arr_mut(s);
    for c in &mut arr.clips {
        c.position = moved(c.position);
    }
    arr.clips.sort_by_key(|c| c.position);
    for m in &mut arr.markers {
        if m.linear_us.is_none() {
            m.position = moved(m.position);
        }
    }
    arr.markers.sort_by_key(|m| m.position);
    let t = &mut arr.timeline;
    for r in &mut t.regions {
        let length = r.end - r.start;
        r.start = moved(r.start);
        r.end = r.start + length;
    }
    t.regions.sort_by_key(|r| r.start);
    anchor_tempos(&mut t.tempo, cuts, &map);
    for p in &mut t.tempo {
        p.tick = moved(p.tick);
    }
    t.tempo.sort_by_key(|p| p.tick);
    for p in &mut t.chords {
        p.tick = moved(p.tick);
    }
    t.chords.sort_by_key(|p| p.tick);
    s.playlist.sel.clear();
    s.playlist.selected_points = None;
    s.playlist.last_clip = None;
    s.playlist_motion.borrow_mut().clear();
    s.piano.dirty = true;
    Ok(())
}
