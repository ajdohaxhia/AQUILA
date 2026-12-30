// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The arrangement in the Studio skin: its bar, the ruler with the cycle, the tracks' heads, the playhead, and what a
//! song without tracks offers to begin with.

use super::*;
use crate::prefs::language::Language;
use crate::views::{glyphs, pane};
use os_theme::design::lemon as brand;

/// The tracks' heads, up to the timeline.
pub(super) const HEADS_W: f32 = 272.0;
/// The cycle over the bars' numbers.
pub(super) const RULER_H: f32 = 30.0;
pub(crate) const CYCLE_H: f32 = 12.0;
/// The lanes of the scroll bars, right of the timeline and under it.
pub(super) const SCROLL: f32 = 12.0;

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);

// ---- The bar ------------------------------------------------------------------------------------------------------

/// Where the zoom sliders' thumbs stand, and what a place on them means.
const ZOOM_X: (f32, f32) = (8.0, 640.0);
const ZOOM_Y: (f32, f32) = (24.0, 160.0);

fn place(value: f32, (least, most): (f32, f32)) -> f32 {
    ((value.max(least) / least).ln() / (most / least).ln()).clamp(0.0, 1.0)
}

/// The size a zoom slider's place stands for.
pub(crate) fn zoom_at(place: f32, vertical: bool) -> f32 {
    let (least, most) = if vertical { ZOOM_Y } else { ZOOM_X };
    least * (most / least).powf(place.clamp(0.0, 1.0))
}

pub(super) fn toolbar(ui: &mut Ui, s: &State, bar: Rect) {
    use crate::workspace_visibility::shown;
    use pl::PlTool;
    let language = Language::current();
    let cy = bar.cy() - 0.5;
    let mut x = pane::menu(ui, bar.x + 6.0, cy, language.text("Edit"), Action::PlOptions, language.text("Playlist options")) + 12.0;
    let tool = |tool: PlTool, icon| pane::Tool {
        icon, action: Action::PlTool(tool),
        hint: pl::studio_tool_labels(language.text(tool.hint()), s.logic_keys()).into(),
        on: s.playlist.tool == tool,
    };
    let mut keys = vec![
        tool(PlTool::Select, &glyphs::POINTER),
        tool(PlTool::Draw, &glyphs::PENCIL),
        tool(PlTool::Paint, &glyphs::BRUSH),
        tool(PlTool::Slice, &glyphs::SCISSORS),
        tool(PlTool::Delete, &glyphs::ERASER),
    ];
    if shown("visible_playlist-stretch") {
        keys.push(pane::Tool { icon: &glyphs::STRETCH, action: Action::PlStretch,
            hint: "Stretch (Shift+M): drag a clip edge to stretch its contents".into(), on: s.playlist.stretch });
    }
    x = pane::tools(ui, x, cy, keys) + 12.0;
    // The song's own grid, or the one that the arrangement keeps for itself.
    let snap = language.text(pl::grid_snap(s).label());
    let w = pane::field_width(ui, false, true, snap).max(84.0);
    x = pane::field(ui, Rect::new(x, bar.y, w, bar.h), None, Some(&glyphs::MAGNET), snap, Action::PlSnap, language.text("Snap")) + 8.0;
    // The pattern has its box in the bar at the top. What else the brush paints, a sound or a curve, is named here.
    let source = pl::source(s);
    let named = source == os_model::ClipSource::Pattern(s.pattern.max(1)) && crate::views::control_bar::names_the_pattern(s);
    if shown("visible_playlist-clips") && !named {
        let name = pl::source_name(s, source);
        let color = pl::source_color(s, source).map(rgb).unwrap_or(ui.t.text_faint);
        let w = pane::field_width(ui, true, false, &name).clamp(96.0, 180.0);
        x = pane::field(ui, Rect::new(x, bar.y, w, bar.h), Some(color), None, &name, Action::PlClips,
            language.text("Clips: patterns, audio clips and automation clips"));
    }

    // From the right: the zooms, the arrangement, what works on the whole song.
    let mut right = bar.right() - 14.0;
    for (vertical, value) in [(false, place(s.playlist_bar_w, ZOOM_X)), (true, place(s.playlist.row_h, ZOOM_Y))] {
        if right - 101.0 < x + 12.0 { break; }
        right = pane::zoom(ui, right, cy, value, vertical, Action::PlZoom(vertical));
    }
    let name = pl::arrangement_name(s);
    // The name a new arrangement comes with.
    let name = if name == "Arrangement" { language.text("Arrangement").to_string() } else { name };
    let w = pane::field_width(ui, false, true, &name).clamp(90.0, 190.0);
    if right - w > x + 12.0 && (s.project.arrangements.len() > 1 || !crate::simple::on()) {
        pane::field(ui, Rect::new(right - w, bar.y, w, bar.h), None, Some(&glyphs::TRACKS), &name, Action::PlArrangement, "Arrangement");
        right -= w + 8.0;
    }
    let comp = s.playlist.tool == PlTool::Comp;
    for (visible, label, action, hint, on) in [
        (shown(crate::arranger::VISIBLE), "Arranger", Action::PlArranger, "Open Arranger generator", false),
        (shown("visible_playlist-comp"), "Takes", Action::PlTool(if comp { PlTool::Paint } else { PlTool::Comp }),
            if comp { "Comping mode: on (G); click to exit" } else { "Comping mode: off (G); click to enable" }, comp),
    ] {
        let label = language.text(label);
        let w = pane::button_width(ui, label);
        if !visible || right - w < x + 12.0 { continue; }
        pane::button(ui, right - w, cy, label, action, hint, on);
        right -= w + 8.0;
    }
    if let Some(target) = s.playlist.header_selection.iter().copied().min().filter(|_| s.playlist.header_selection.len() > 1) {
        let on = s.playlist.solo.as_ref().is_some_and(|(row, _)| s.playlist.header_selection.contains(row));
        let w = pane::button_width(ui, language.text("Solo"));
        if right - w > x + 12.0 {
            pane::button(ui, right - w, cy, language.text("Solo"), Action::PlSoloSelection(target), "Solo selected Playlist tracks", on);
        }
    }
}

/// Over the tracks' heads: adds a track, or another like the selected one.
pub(super) fn corner(ui: &mut Ui, s: &State, strip: Rect) {
    let t = ui.t;
    ui.c.fill_cell(strip, t.window_title);
    let x = pane::add(ui, strip.x + 8.0, strip.y + RULER_H / 2.0, "New track", Action::NewTracks);
    // Another like the selected one, once there is one.
    if !crate::new_tracks::empty(s) {
        let r = Rect::new(x + 6.0, strip.y + (RULER_H - 20.0) / 2.0, 30.0, 20.0);
        let hot = ui.hit(r, Action::PlDuplicateTrack, "Another track like this one");
        lk::raised_face(ui.c, r, 5.0, if hot { t.button_hi } else { t.button });
        glyphs::draw(ui, &glyphs::DUPLICATE, r, 13.0, t.glyph);
    }
    if crate::workspace_visibility::shown(crate::scoring::TRACKS_MENU) && crate::scoring::tracks_menu_available() {
        let r = Rect::new(strip.right() - 38.0, strip.y + (RULER_H - 20.0) / 2.0, 30.0, 20.0);
        let on = crate::scoring::height(s) > 0.0;
        let hot = ui.hit(r, Action::PlTimelineTracks, "Show or hide timeline tracks");
        if hot || on { lk::raised_face(ui.c, r, 5.0, if hot { t.button_hi } else { t.button }); }
        glyphs::draw(ui, &glyphs::TRACKS, r, 14.0, if on { t.main() } else { t.text_dim });
    }
}

// ---- The ruler ----------------------------------------------------------------------------------------------------

pub(super) fn ruler(ui: &mut Ui, s: &State, g: &PGeom, r: Rect, f: &FrameInfo) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    ui.c.fill_rect_gradient(r, t.ruler.shade(0.02), t.ruler.shade(-0.01), 0.0);
    ui.hit(r, Action::PlRuler, Language::current().text("Drag top bar to loop · lower bar sets position"));
    ui.c.push_clip(r);
    let lane = Rect::new(r.x, r.y, r.w, CYCLE_H);
    ui.c.fill_cell(lane, t.ruler.shade(-0.035));
    // The marked part repeats; the one marked last stays in sight, unlit.
    let marked = s.project.playlist_loop.map(|part| (part, true)).or(s.dock.cycle().map(|part| (part, false)));
    if let Some(((a, b), on)) = marked {
        let (left, right) = (g.x_of(a as f32), g.x_of(b as f32));
        let part = Rect::new(left, lane.y + 1.0, (right - left).max(3.0), lane.h - 2.0);
        let face = if on { brand::CYCLE } else { t.button };
        ui.c.fill_rect_gradient(part, face.shade(0.05), face.shade(-0.05), 3.0);
        if on && part.w > 16.0 {
            for x in [part.x + 4.0, part.right() - 6.0] {
                ui.c.fill_rrect(Rect::new(x, part.y + 2.5, 2.0, part.h - 5.0), 1.0, BLACK.with_alpha(90));
            }
        }
    }
    let start = pl::start_marker(s);
    let first = start_bar(g, start);
    if crate::scoring::time_ruler(s) {
        crate::scoring::paint_seconds(ui, s, g, r);
    } else {
        // Numbers keep clear of each other; four of them make a group, whose first stands out.
        let bar_w = g.bar_w;
        let every = label_spacing(bar_w, 30.0) as i32;
        let labels: Vec<(i64, f32, i64)> = if g.mixed_meter() {
            metered_lines(g, r.x - 48.0, r.right(), 30.0).into_iter()
                .filter(|&(_, _, index, _)| i64::from(index) >= i64::from(first))
                .map(|(tick, _, index, step)| (i64::from(index) - i64::from(first), g.x_of(tick as f32), i64::from(step))).collect()
        } else {
            let from = ((g.scroll_x - 48.0) / bar_w).floor().max(0.0) as i32;
            let to = ((g.scroll_x + r.w) / bar_w).ceil() as i32 + 1;
            (from.max(first)..to).filter(|b| (b - first) % every == 0)
                .map(|b| (i64::from(b - first), g.xs(f64::from(b) * f64::from(bar_w)), i64::from(every))).collect()
        };
        let quarter = bar_w * every as f32 / 4.0;
        for (n, x, step) in labels {
            let group = n % (step * 4) == 0;
            let ink = if group { t.ruler_text } else { t.ruler_text.mix(t.ruler, 0.36) };
            ui.c.fill_cell(Rect::new(x, if group { lane.bottom() } else { r.bottom() - 9.0 }, px, r.h), ink.with_alpha(if group { 150 } else { 110 }));
            if !g.mixed_meter() && quarter >= 14.0 {
                for k in 1..4 { ui.c.fill_cell(Rect::new(x + quarter * k as f32, r.bottom() - 5.0, px, 5.0), ink.with_alpha(80)); }
            }
            let font = if group { Font::new(12).bold() } else { Font::new(12) };
            ui.c.text(font, x + 5.0, lane.bottom() + 2.0, ink, &(n + 1).to_string());
        }
    }
    if let Some(p) = start {
        let x = g.x_of(p as f32).clamp(r.x, r.right());
        ui.c.fill_rect(Rect::span(r.x, x, r.y, r.bottom()), BLACK.with_alpha(60));
    }
    ui.c.fill_cell(Rect::new(r.x, r.bottom() - px, r.w, px), t.window_border);
    let tick = if f.playing && f.song { f.visual_tick } else { f64::from(s.playlist.pos) };
    pane::playhead_tab(ui, g.x64(tick) as f32, r.y + CYCLE_H + 1.0, r.bottom());
    ui.c.pop_clip();
}

const HEAD: Color = Color::rgb(0xe9e9ec);

/// The playhead across the tracks.
pub(super) fn playhead(ui: &mut Ui, x: f32, grid: Rect) {
    let px = 1.0 / ui.c.scale;
    let x = x.round() + 0.5 - 0.5;
    ui.c.fill_cell(Rect::new(x - px, grid.y, px, grid.h), BLACK.with_alpha(120));
    ui.c.fill_cell(Rect::new(x + 1.0, grid.y, px, grid.h), BLACK.with_alpha(120));
    ui.c.fill_cell(Rect::new(x, grid.y, 1.0, grid.h), HEAD);
}

// ---- The tracks' heads --------------------------------------------------------------------------------------------

/// A mute, solo or record key.
fn letter(ui: &mut Ui, r: Rect, name: &str, lit: Option<Color>, rest: Color, hover: bool) {
    let t = ui.t;
    let face = match lit { Some(color) => color, None if hover => t.button_hi, None => t.button };
    let px = 1.0 / ui.c.scale;
    ui.c.fill_rrect(r.outset(px), 4.0 + px, BLACK.with_alpha(70));
    ui.c.fill_rect_gradient(r, face.shade(0.05), face.shade(-0.035), 4.0);
    let ink = lit.map_or(rest, os_theme::design::ink_on);
    ui.c.text_center(Font::new(if r.h < 15.0 { 10 } else { 11 }).bold(), r, ink, name);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn head(ui: &mut Ui, s: &State, f: &FrameInfo, g: &PGeom, row: u16, heads: Rect, level: Option<Level>) {
    let t = ui.t;
    let (y, full, base) = (g.y_of(row), g.rows.expanded_height(row), g.rows.base_height(row));
    if full < 1.0 { return; }
    let r = Rect::new(heads.x, y, heads.w, full);
    let px = 1.0 / ui.c.scale;
    let on = pl::track_on(s, row);
    let info = pl::track_info(s, row);
    let lead = pl::is_group_track(s, row);
    let member = pl::group_track(s, row).is_some();
    let owner = crate::playlist_tracks::owner(s, row);
    let color = crate::attached_mixer::owner(s, row).and_then(|n| crate::mixer::track(s, n)).and_then(|m| m.color)
        .or_else(|| s.mixer.recording.live.iter().find(|l| l.row == row).and_then(|l| l.color))
        .or_else(|| pl::group_track(s, row).and_then(|lead| pl::track_info(s, lead)).and_then(|t| t.color))
        .or_else(|| info.and_then(|t| t.color)).map(rgb);
    let chosen = s.playlist.header_selection.contains(&row)
        || (s.playlist.header_selection.is_empty() && s.playlist.track == row)
        || crate::attached_mixer::owner(s, row) == Some(s.selected_mixer);

    // The face: the selected track's is lighter and leans to the main colour.
    let face = if chosen { t.track_header.mix(t.main(), 0.17).shade(0.055) } else if member { t.track_header.shade(-0.025) } else { t.track_header };
    let face = if on { face } else { face.mix(t.grid, 0.45) };
    ui.c.fill_rect_gradient(r, face.shade(0.018), face.shade(-0.012), 0.0);
    ui.c.fill_cell(Rect::new(r.x, r.y, r.w, px), WHITE.with_alpha(18));
    ui.c.fill_cell(Rect::new(r.x, r.bottom() - px, r.w, px), t.grid_gap);
    ui.hit_in(heads, r, Action::PlHeader(row), "");
    let hovered = r.intersect(&heads).contains(ui.mouse.0, ui.mouse.1) && s.lit_head.is_some_and(|lit| lit.contains(ui.mouse.0, ui.mouse.1));
    let sounding = crate::playlist_tracks::header_instrument(s, row).map(|ch| s.project.channels[ch].index)
        .is_some_and(|id| f.sounding.iter().any(|&(channel, _)| channel == id));
    ui.live(crate::app::Live::Sounding, r.intersect(&heads));
    let stripe = color.unwrap_or(t.text_faint);
    let stripe = if on { stripe } else { stripe.mix(face, 0.6) };
    ui.c.fill_cell(Rect::new(r.x, r.y, 4.0, r.h - px), if sounding { stripe.mix(WHITE, 0.45) } else { stripe });

    let r = Rect::new(r.x, y, r.w, base);
    let low = base < 44.0;
    let indent = if member { 14.0 } else { 0.0 };
    // The number, then the picture.
    let ink = if on { t.text } else { t.text.mix(face, 0.45) };
    let number = Rect::new(r.x + 5.0 + indent, r.y, 24.0, r.h - 1.0);
    ui.c.text_center(Font::new(11), number, if chosen { ink } else { t.text_dim.mix(face, 0.2) }, &(g.rows.rank(row) + 1).to_string());
    let side = if low { (base - 8.0).clamp(12.0, 26.0) } else { (base - 22.0).clamp(26.0, 44.0) };
    let picture = Rect::new(number.right() + 3.0, (r.y + (base - 1.0 - side) / 2.0).round(), side, side);
    let hot = ui.hit_in(heads, picture, Action::Mix(crate::mixer::MHit::PlaylistInstrument(row)), "Open the track's instrument; right-click to choose one");
    track::picture(ui, picture, track_picture(s, row), color, on, hot);
    let left = picture.right() + if low { 8.0 } else { 11.0 };
    let edge = r.right() - 9.0;

    // The keys: mute, solo and, where the track can take sound in, record.
    let (kw, kh) = (22.0, if low { (base - 10.0).clamp(12.0, 17.0) } else { 17.0 });
    let records = crate::attached_mixer::record_button_visible(s, row) || owner.is_some();
    let count = if records { 3.0 } else { 2.0 };
    let keys_w = count * kw + (count - 1.0) * 4.0;
    // Two lines, the name over the controls, stand together in the middle.
    let top = r.y + ((base - 1.0 - 43.0) / 2.0).max(2.0).round();
    let ky = if low { r.cy() - 0.5 - kh / 2.0 } else { top + 25.0 };
    let mut x = if low { edge - keys_w } else { left };
    let key = |x: f32| Rect::new(x, ky, kw, kh);
    let locked = info.is_some_and(|i| i.locked);
    let hover = ui.hit_in(heads, key(x), Action::PlLed(row), "Mute track (right-click / Ctrl+click: solo; with Alt: the whole group)");
    if locked && lead { draw_padlock(ui.c, key(x).cx(), key(x).cy() + 1.0, 1.0, t.text_dim, true); }
    else { letter(ui, key(x), "M", (!on).then_some(brand::MUTE), t.text, hover); }
    x += kw + 4.0;
    let hover = ui.hit_in(heads, key(x), Action::PlSolo(row), "Solo track (with Alt: the whole group)");
    letter(ui, key(x), "S", pl::soloed(s, row).then_some(brand::SOLO), t.text, hover);
    x += kw + 4.0;
    if records {
        let armed = crate::attached_mixer::record_armed(s, row);
        let hover = ui.hit_in(heads, key(x), Action::Mix(crate::mixer::MHit::AttachedRecord(row)),
            "Arm this track for recording, then press Play. Right-click to choose an audio input.");
        letter(ui, key(x), "R", armed.then_some(brand::RECORD), brand::RECORD.mix(WHITE, 0.18), hover);
        x += kw + 4.0;
    }

    // Level and pan.
    if !low {
        let (value, pan, loud, hits) = match level {
            Some(level) => {
                let mut loud = crate::meters::SILENT;
                for one in level.members(s) {
                    if let Level::Insert(n) = one {
                        loud = s.mixer.meters.get(usize::from(n)).map_or(loud, |m| loud.max(m.db[0]).max(m.db[1]));
                    }
                }
                (level.volume(s), Some(level), loud, true)
            }
            // A track that plays nothing yet: its slider waits.
            None => (0.8, None, crate::meters::SILENT, false),
        };
        let knob = Rect::new(edge - 24.0, ky + kh / 2.0 - 12.0, 24.0, 24.0);
        let slider = Rect::span(x + 8.0, knob.x - 9.0, ky + kh / 2.0 - 8.0, ky + kh / 2.0 + 8.0);
        let hover = match level.filter(|_| hits) {
            Some(level) => {
                for one in level.members(s) {
                    if let Level::Insert(n) = one { ui.live(crate::app::Live::Meter(n), slider.intersect(&heads)); }
                }
                ui.hit_in(heads, slider, Action::PlLevel(level), crate::mixer::level_text("Volume", f64::from(value)))
            }
            None => false,
        };
        if hits { track::level(ui, slider, value, loud, hover); }
        if let Some(level) = pan {
            let hover = ui.hit_in(heads, knob, Action::PlPan(level), s.knob_hint(level.pan(s)));
            track::pan(ui, knob.cx(), knob.cy(), 11.5, s.knob(level.pan(s)), hover);
        }
    }

    // The tools stand at the right of the name while the pointer is on the track, or while they work.
    let (ty, size) = if low { (r.cy() - 8.0, 15.0) } else { (top + 2.0, 16.0) };
    let mut right = if low { edge - keys_w - 8.0 } else { edge };
    let mut tool = || { right -= size; let place = Rect::new(right, ty, size, size); right -= 5.0; place };
    let view = s.playlist.automation_views.get(&row);
    if hovered || view.is_some() {
        let place = tool();
        let hint = view.map(|ch| format!("Automation: {} (click to select another)", pl::source_name(s, ClipSource::Channel(*ch))))
            .unwrap_or_else(|| "Track automation: choose a parameter".into());
        let hot = ui.hit_in(heads, place, Action::PlAutomation(row), hint);
        clip_kind_icon(ui, PickKind::Automation, place.inset(0.5), if view.is_some() { t.main() } else if hot { t.glyph } else { t.text_dim });
    }
    if view.is_some() && !low {
        let place = tool();
        let switch = Rect::new(place.right() - 21.0, place.cy() - 6.5, 21.0, 13.0);
        let hot = ui.hit_in(heads, switch.outset(2.0), Action::PlAutomationToggle(row), "Show / hide automation overlay");
        lk::switch(ui.c, t, switch, true, hot);
        right = switch.x - 6.0;
    }
    let mut tool = || { right -= size; let place = Rect::new(right, ty, size, size); right -= 5.0; place };
    if holds_audio(s, row) {
        if hovered || crate::warp::expanded(s, row) { let place = tool(); crate::warp::head(ui, s, row, place); }
        if hovered || crate::vocal::expanded(s, row) { let place = tool(); crate::vocal::head(ui, s, row, place); }
    } else if hovered && crate::playlist_tracks::buttons(s, row) {
        let place = tool();
        let hot = ui.hit_in(heads, place, Action::Mix(crate::mixer::MHit::AttachedPiano(row)), "Piano Roll; right-click to insert an instrument on this channel");
        glyphs::draw(ui, &glyphs::ROLL, place, 15.0, if hot { t.glyph } else { t.text_dim });
    }
    if (hovered || locked) && crate::workspace_visibility::shown(pl::TRACK_LOCK_VISIBILITY) {
        let place = tool();
        let hint = if locked { "Unlock Playlist track" } else { "Lock Playlist track" };
        let hot = ui.hit_in(heads, place, Action::PlTrackLock(row), Language::current().text(hint));
        draw_padlock(ui.c, place.cx(), place.cy(), 0.85, if locked { t.main() } else if hot { t.glyph } else { t.text_dim }, locked);
    }

    // The name, after a folder's arrow.
    let (ny, nh) = if low { (r.y, base - 1.0) } else { (top, 20.0) };
    let mut nx = left;
    if lead {
        let a = Rect::new(left - 3.0, ny + (nh - 14.0) / 2.0, 14.0, 14.0);
        let hot = ui.hit_in(heads, a, Action::PlGroupArrow(row), "Collapse / expand the group");
        let dir = if info.is_some_and(|i| i.collapsed) { os_ui::kit::Dir::Right } else { os_ui::kit::Dir::Down };
        os_ui::kit::chevron(ui.c, a.cx(), a.cy(), 4.0, dir, if hot { t.glyph } else { t.text_dim });
        nx = a.right() + 4.0;
    }
    let editing = matches!(s.playlist.edit.as_ref().map(|e| e.target), Some(pl::EditTarget::TrackName(r)) if r == row);
    if !editing {
        let font = Font::new(if low { 13 } else { 15 }).bold();
        let y = ny + (nh - ui.c.line_height(font)) / 2.0;
        ui.c.text_clip(font, nx, y, (right - nx).max(0.0), ink, &pl::track_name(s, row));
    }
    crate::vocal::keys(ui, s, g, row, Rect::new(r.x + 4.0, r.y, r.w - 4.0, full));
    ui.hit_in(heads, Rect::new(r.x, y + full - 3.0, r.w, 4.0), Action::PlRowResize(row), "");
}

#[cfg(test)]
mod tests {
    use crate::app::{Action, App, Shown, Win};
    use crate::playlist as pl;
    use os_ui::Canvas;

    /// A track whose instrument sounds lights the stripe of its colour, and only its head is painted again.
    #[test]
    fn a_sounding_track_lights_its_stripe() {
        let mut app = App::new(None);
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        app.set_design(os_theme::Design::Lemon, false);
        app.state.startup_layout_pending = false;
        app.state.show_browser = false;
        app.state.z = vec![Win::Playlist];
        pl::arr_mut(&mut app.state).visible_tracks = Some(6);
        let index = app.state.session.plugins.available.iter().position(|p| p.desc.name == crate::plugins::LEMON_SAMPLER).unwrap();
        crate::playlist_tracks::insert(&mut app, index, 2);
        app.state.session.pending_open = None;
        let channel = crate::playlist_tracks::header_instrument(&app.state, 2).unwrap();
        let id = app.state.session.project.channels[channel].index;
        let (mut partial, mut full) = (Canvas::new(1600, 1000, 1.0).unwrap(), Canvas::new(1600, 1000, 1.0).unwrap());
        app.paint(&mut partial, None);
        let _ = app.take_damage();
        let head = app.hits.iter().rev().find(|h| h.action == Action::PlHeader(2)).expect("a head").rect;
        let stripe = |c: &Canvas| c.pixmap.pixel(head.x as u32 + 1, head.cy() as u32).unwrap();
        let idle = stripe(&partial);
        for sounding in [vec![(id, 60)], vec![]] {
            let lit = !sounding.is_empty();
            app.show_playback(Shown { sounding, ..Shown::default() });
            let damage = app.take_damage().flatten().expect("a part of the window");
            assert!(damage.iter().all(|r| r.w < 1200.0), "{damage:?}");
            app.paint_region(&mut partial, Some(&damage));
            app.paint(&mut full, None);
            assert_eq!(stripe(&partial) != idle, lit);
            assert!(partial.pixmap.data() == full.pixmap.data(), "the part is the whole's");
        }
    }

    #[test]
    fn the_zoom_sliders_never_overlap_the_pattern_box_in_a_narrow_window() {
        let mut app = App::new(None);
        app.set_design(os_theme::Design::Lemon, false);
        app.state.startup_layout_pending = false;
        app.state.show_browser = true;
        let mut c = Canvas::new(1024, 640, 1.0).unwrap();
        app.paint(&mut c, None);
        if let Ok(dir) = std::env::var("AQUILA_SHOTS") {
            c.pixmap.save_png(std::path::Path::new(&dir).join("studio-1024-fixed.png")).unwrap();
        }
        let clips = app.hits.iter().rev().find(|h| h.action == Action::PlClips).expect("pattern box in narrow bar").rect;
        for h in app.hits.iter().filter(|h| matches!(h.action, Action::PlZoom(_))) {
            assert!(h.rect.x >= clips.right() + 12.0, "zoom {:?} overlaps clips {:?}", h.rect, clips);
        }
    }

    #[test]
    fn a2_studio_and_console_shots() {
        let Ok(dir) = std::env::var("AQUILA_SHOTS") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let save = |c: &Canvas, name: &str| {
            c.pixmap.save_png(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        };
        for (w, h) in [(1440u32, 900u32), (1024, 640)] {
            let tag = format!("{w}x{h}");
            // 1. Studio simple mode: empty song, docked mixer, full mixer, empty piano roll, rack.
            let mut app = App::new(None);
            crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
            crate::simple::begin();
            app.set_design(os_theme::Design::Lemon, false);
            app.plugins = crate::plugins::Plugins::builtins();
            app.start_no_tracks();
            let mut c = Canvas::new(w, h, 1.0).unwrap();
            app.paint(&mut c, None);
            save(&c, &format!("a2-studio-simple-empty-{tag}"));

            // Add an instrument channel so the piano roll & mixer have content.
            let index = app.state.session.plugins.available.iter().position(|p| p.desc.name == crate::plugins::LEMON_SAMPLER).unwrap();
            crate::playlist_tracks::insert(&mut app, index, 0);
            app.state.session.pending_open = None;
            app.state.startup_layout_pending = false;

            // Docked mixer under arrangement.
            app.act(Action::ToggleWin(Win::Mixer));
            app.paint(&mut c, None);
            save(&c, &format!("a2-studio-mixer-docked-{tag}"));

            // Full mixer (covers arrangement).
            app.state.dock.wide = true;
            app.paint(&mut c, None);
            save(&c, &format!("a2-studio-mixer-full-{tag}"));
            app.state.dock.wide = false;

            // Empty piano roll.
            app.act(Action::ToggleWin(Win::PianoRoll));
            app.paint(&mut c, None);
            save(&c, &format!("a2-studio-piano-empty-{tag}"));

            // Docked rack.
            app.act(Action::ToggleWin(Win::ChannelRack));
            app.paint(&mut c, None);
            save(&c, &format!("a2-studio-rack-{tag}"));
        }
    }

    #[test]
    fn b4_scale_matrix_shots() {
        let Ok(dir) = std::env::var("AQUILA_SHOTS") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let save = |c: &Canvas, name: &str| {
            c.pixmap.save_png(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        };
        for (design, dname) in [(os_theme::Design::Lemon, "studio"), (os_theme::Design::Citrus, "console")] {
            for scale in [1.0_f32, 1.2, 1.5, 2.0] {
                let sname = (scale * 100.0).round() as u32;
                for (w, h, size_name) in [(1440.0_f32, 900.0_f32, "wide"), (1024.0_f32, 640.0_f32, "narrow")] {
                    let mut app = App::new(None);
                    app.set_design(design, false);
                    app.state.startup_layout_pending = false;
                    app.state.show_browser = true;
                    app.state.ui_scale = scale;
                    app.plugins = crate::plugins::Plugins::builtins();
                    let index = app.state.session.plugins.available.iter().position(|p| p.desc.name == crate::plugins::LEMON_SAMPLER).unwrap();
                    crate::playlist_tracks::insert(&mut app, index, 0);
                    app.state.session.pending_open = None;
                    let pw = (w * scale).round() as u32;
                    let ph = (h * scale).round() as u32;
                    let mut c = Canvas::new(pw, ph, scale).unwrap();
                    if !app.state.shown(Win::Mixer) { app.act(Action::ToggleWin(Win::Mixer)); }
                    app.paint(&mut c, None);
                    save(&c, &format!("{dname}-{size_name}-s{sname}-main"));

                    // Full shots at 100% and 200% (plus 120% wide) for every main editor window.
                    if sname == 100 || sname == 200 || (sname == 120 && size_name == "wide") {
                        app.act(Action::ToggleWin(Win::PianoRoll));
                        app.state.raise(Win::PianoRoll);
                        app.paint(&mut c, None);
                        save(&c, &format!("{dname}-{size_name}-s{sname}-piano"));

                        if !app.state.shown(Win::ChannelRack) { app.act(Action::ToggleWin(Win::ChannelRack)); }
                        app.state.raise(Win::ChannelRack);
                        app.paint(&mut c, None);
                        save(&c, &format!("{dname}-{size_name}-s{sname}-rack"));
                    }
                }
            }
        }
        // Re-shoot the short docked Studio Mixer at h=283, scale=120% (B3 visual check).
        let mut app = App::new(None);
        app.set_design(os_theme::Design::Lemon, false);
        app.state.startup_layout_pending = false;
        app.state.ui_scale = 1.2;
        if !app.state.shown(Win::Mixer) { app.act(Action::ToggleWin(Win::Mixer)); }
        app.state.native_view = Some(Win::Mixer);
        let mut cm = Canvas::new((1100.0 * 1.2) as u32, (283.0 * 1.2) as u32, 1.2).unwrap();
        app.paint(&mut cm, None);
        save(&cm, "b3-mixer-h283-s120");
    }

    #[test]
    fn b5_console_layout_round_two() {
        let mut app = App::new(None);
        app.set_design(os_theme::Design::Citrus, false);
        app.state.startup_layout_pending = false;
        app.state.show_browser = true;
        app.state.browser_tab = 0;
        app.state.browser_library.open = false;
        app.state.ui_scale = 1.0;
        let mut c = Canvas::new(1440, 900, 1.0).unwrap();
        if !app.state.shown(Win::Playlist) { app.act(Action::ToggleWin(Win::Playlist)); }
        app.state.raise(Win::Playlist);
        app.paint(&mut c, None);

        // 1. Wide Console toolbar moves small trailing icons into row 0 and balances row 1 with Flex (no empty half row).
        let dl = crate::views::toolbar::display_layout(&app.state);
        assert!(dl.rows.first().is_some_and(|r| r.contains(&crate::toolbar::Panel::Update) && r.contains(&crate::toolbar::Panel::Feedback)),
            "Console toolbar should move trailing icons onto row 0 when room exists: {:?}", dl.rows);
        if dl.rows.len() == 2 {
            assert!(dl.rows[1].contains(&crate::toolbar::Panel::Flex), "wrapped Console row 1 should anchor CPU/Memory right with Flex: {:?}", dl.rows[1]);
        }

        // 2. Closed browser library drawer leaves no dark 12 px strip over browser content (sample empty area near bottom).
        let edge = app.hits.iter().find(|h| h.action == Action::BrowserLibrary(crate::views::browser::library::Control::Edge)).expect("edge hover hit still exists").rect;
        let p_edge = c.pixmap.pixel((edge.x + 8.0) as u32, (edge.bottom() - 40.0) as u32).unwrap();
        let p_body = c.pixmap.pixel((edge.right() + 8.0) as u32, (edge.bottom() - 40.0) as u32).unwrap();
        assert_eq!(p_edge, p_body, "closed library edge should not paint a dark 12 px strip over the browser: {p_edge:?} vs {p_body:?}");

        // 3. Console Playlist track headers are wide enough not to cut off short track names (when playlist_tracks is off).
        let old_pt = crate::workspace_visibility::shown(crate::playlist_tracks::VISIBILITY);
        if old_pt { crate::workspace_visibility::toggle(crate::playlist_tracks::VISIBILITY); }
        app.paint(&mut c, None);
        let head = app.hits.iter().rev().find(|h| h.action == Action::PlHeader(0)).expect("header 0").rect;
        if old_pt { crate::workspace_visibility::toggle(crate::playlist_tracks::VISIBILITY); }
        assert!(head.w >= 116.0, "Console Playlist header width should be >= 116 px, got {}", head.w);

        // 4. Channel Rack opens clear of the Playlist headers and lower-middle arrangement.
        assert!(crate::arrange::RACK_POS.0 >= 400.0 && crate::arrange::RACK_POS.1 <= 140.0,
            "RACK_POS {:?} overlaps headers/center", crate::arrange::RACK_POS);

        // 5. Console Channel Rack "G" button uses the same blue "on" accent as the Mixer (not green).
        if !app.state.shown(Win::ChannelRack) { app.act(Action::ToggleWin(Win::ChannelRack)); }
        app.state.raise(Win::ChannelRack);
        app.state.session.project.get_mut().channels[0].misc.main_pitch = true;
        app.paint(&mut c, None);
        let gbtn = app.hits.iter().rev().find(|h| h.action == Action::RackPitchFollow(0)).expect("G button").rect;
        let gp = c.pixmap.pixel((gbtn.x + 2.0) as u32, (gbtn.y + 2.0) as u32).unwrap();
        assert!(gp.blue() > gp.green(), "Console G button should use blue main accent instead of green: {gp:?}");
    }
}
