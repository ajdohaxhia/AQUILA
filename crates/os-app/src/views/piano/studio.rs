// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The piano roll in the Studio skin: its bar, the inspector beside the keyboard, the ruler over the notes, the lane
//! under them, and where all of that stands.

use super::*;
use crate::app::App;
use crate::piano_split::{Split, BAND};
use crate::piano_tools::NCmd;
use crate::prefs::language::Language;
use crate::views::{glyphs, pane};
use os_theme::design::lemon as brand;

/// The bars' numbers, and the pattern's name under them.
const RULER: f32 = 24.0;
const NAME: f32 = 15.0;
/// The lanes of the scroll bars, right of the notes and under everything.
const SCROLL: f32 = 12.0;
/// With the keyboard, as wide as the tracks' heads: the notes begin where the timeline does.
const INSPECTOR_W: f32 = 201.0;
pub(crate) const INSPECTOR: crate::prefs::Check =
    crate::prefs::Check { key: "studio_piano_inspector", label: "Inspector in the piano roll", default: true };
const STRENGTH_KEY: &str = "studio_quantize_strength";

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);
/// The playhead, as over the tracks.
pub(super) const HEAD: Color = Color::rgb(0xe9e9ec);

/// What the inspector's controls and the bar's sliders do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Shows or hides the inspector.
    Inspector,
    /// The selected notes' velocity, or the next note's.
    Velocity,
    /// How far the notes go to the grid, and the key that sends them there.
    Strength,
    Quantize,
    /// The bar's zoom sliders (true = the rows' height).
    Zoom(bool),
}

// ---- Where things stand -------------------------------------------------------------------------------------------

/// The inspector and what is left for the notes.
pub(super) fn sides(r: Rect) -> (Rect, Option<Rect>) {
    if !crate::prefs::check(&INSPECTOR) || r.w < 640.0 || r.h < pane::BAR + 120.0 { return (r, None); }
    (Rect::new(r.x + INSPECTOR_W, r.y, r.w - INSPECTOR_W, r.h),
        Some(Rect::new(r.x, r.y + pane::BAR, INSPECTOR_W, r.h - pane::BAR)))
}

pub(super) fn layout(r: Rect, split: Split, pitch: f32, warp: f32) -> Layout {
    let kw = f32::from(crate::piano_tools::keyboard_width()).min((r.w - 120.0).max(40.0));
    let (gx, gr) = (r.x + kw, r.right() - SCROLL);
    let top = r.y + pane::BAR + pitch;
    let gy = top + RULER + NAME + warp;
    let bottom = (r.bottom() - SCROLL).max(gy);
    // Without a choice of the user's own the notes get three quarters of the room.
    let split = Split { f: split.f.or(Some(0.74)), ..split };
    let line = gy + split.grid_h(bottom - gy - BAND);
    let under = (bottom - line - BAND).max(0.0);
    Layout {
        tab: Rect::new(r.x, top, kw, RULER + NAME),
        overview: Rect::new(gx, bottom, gr - gx, SCROLL),
        ruler: Rect::new(gx, top, gr - gx, RULER + NAME),
        warp: Rect::new(gx, gy - warp, gr - gx, warp),
        keys: Rect::new(r.x, gy, kw, line - gy),
        grid: Rect::new(gx, gy, gr - gx, line - gy),
        vscroll: Rect::new(gr, gy, SCROLL, line - gy),
        splitter: Rect::new(r.x, line, r.w, BAND),
        label: Rect::new(r.x, line + BAND, kw, under),
        panel: Rect::new(gx, line + BAND, gr - gx, under),
    }
}

// ---- The bar ------------------------------------------------------------------------------------------------------

const ZOOM_X: (f32, f32) = (6.0, 1600.0);
const ZOOM_Y: (f32, f32) = (piano::MIN_ROW, piano::MAX_ROW);

fn place(value: f32, (least, most): (f32, f32)) -> f32 {
    ((value.max(least) / least).ln() / (most / least).ln()).clamp(0.0, 1.0)
}

/// The size a zoom slider's place stands for.
pub(crate) fn zoom_at(place: f32, vertical: bool) -> f32 {
    let (least, most) = if vertical { ZOOM_Y } else { ZOOM_X };
    least * (most / least).powf(place.clamp(0.0, 1.0))
}

pub(super) fn toolbar(ui: &mut Ui, s: &State, r: Rect, inspector: bool) {
    use crate::harmony::HCmd;
    use crate::workspace_visibility::shown;
    let language = Language::current();
    let docked = crate::dock::holds(s, Win::PianoRoll);
    let bar = Rect::new(r.x, r.y, r.w, pane::BAR);
    let cy = bar.cy() - 0.5;
    let mut right = bar.right() - 12.0;
    if docked { right = crate::views::pane_corner(ui, s, right, cy) - 12.0; } else { right -= 92.0; }

    let mut x = bar.x + 8.0;
    if r.w >= 640.0 {
        x = pane::tools(ui, x, cy, vec![pane::Tool { icon: &glyphs::INSPECTOR, action: Action::PianoStudio(Hit::Inspector),
            hint: "Show or hide the inspector of the notes".into(), on: inspector }]) + 6.0;
    }
    x = pane::menu(ui, x, cy, language.text("Edit"), Action::PianoOptions, language.text("Piano roll options"));
    if shown("visible_piano-tools") {
        x = pane::menu(ui, x, cy, language.text("Functions"), Action::PianoToolsMenu,
            language.text("Piano roll tools: quantize, chop, glue, strum, arpeggiate, randomize..."));
    }
    x += 10.0;
    let drawing = !crate::piano_pitch::shown(s);
    let tool = |tool: Tool, icon, hint: &'static str| pane::Tool {
        icon, action: Action::PianoTool(tool),
        hint: crate::playlist::studio_tool_labels(language.text(hint), s.logic_keys()).into(),
        on: drawing && s.piano.tool == tool,
    };
    let mut keys = vec![
        tool(Tool::Select, &glyphs::POINTER, "Select (E): drag a box to select notes, Ctrl adds"),
        tool(Tool::Draw, &glyphs::PENCIL, "Draw (P)"),
        tool(Tool::Paint, &glyphs::BRUSH, "Paint (B): drag to paint notes along the row"),
        tool(Tool::Slice, &glyphs::SCISSORS, "Slice (C): drag a line to cut notes"),
        tool(Tool::Delete, &glyphs::ERASER, "Delete (D): click or swipe to delete notes"),
        tool(Tool::Mute, &glyphs::MUTE, "Mute (T): click or swipe to mute / unmute notes"),
    ];
    if right - x > 760.0 {
        keys.push(tool(Tool::Playback, &glyphs::SPEAKER, "Playback (Y): drag to hear the notes under the line"));
        keys.push(tool(Tool::Zoom, &glyphs::ZOOM, "Zoom (Z): drag a box to zoom, right-click zooms out / back"));
    }
    keys.push(pane::Tool { icon: &glyphs::STRETCH, action: Action::PianoTool(Tool::Stretch),
        hint: "Stretch: drag the notes' ends to stretch what is selected".into(), on: s.piano.stretch });
    x = pane::tools(ui, x, cy, keys) + 10.0;
    let snap = language.text(s.piano.snap.label());
    let w = pane::field_width(ui, false, true, snap).clamp(84.0, 150.0);
    x = pane::field(ui, Rect::new(x, bar.y, w, bar.h), None, Some(&glyphs::MAGNET), snap, Action::PianoSnapMenu, &crate::piano_snap::hint(s)) + 8.0;
    // What the inspector shows, when it is away.
    if !inspector {
        let label = format!("{} {}", crate::harmony::ROOTS[s.piano.harmony.root as usize], crate::chords::label(s.piano.harmony.scale));
        let w = pane::field_width(ui, false, true, &label).clamp(90.0, 170.0);
        if right - x > w + 240.0 {
            x = pane::field(ui, Rect::new(x, bar.y, w, bar.h), None, Some(&glyphs::KEYS), &label, Action::Harmony(HCmd::Menu(10)),
                language.text("Key and scale: drawing and keyboard snapping")) + 8.0;
        }
        if shown("visible_piano-chords") {
            let label = language.text("Chords");
            if right - x > pane::button_width(ui, label) + 220.0 {
                x = pane::button(ui, x, cy, label, Action::Harmony(HCmd::Open), language.text("Chord workspace (Alt+P)"), s.piano.harmony.open) + 8.0;
            }
        }
    }

    // From the right: the zooms, then the instrument that plays the notes, with its keys.
    for (vertical, value) in [(false, place(s.piano.px_per_beat, ZOOM_X)), (true, place(s.piano.row_h, ZOOM_Y))] {
        if right - x < 330.0 { break; }
        right = pane::zoom(ui, right, cy, value, vertical, Action::PianoStudio(Hit::Zoom(vertical)));
    }
    let channel = s.project.channels.get(s.selected_channel);
    let name = channel.map_or_else(|| language.text("Instrument").to_string(), |_| crate::piano_tools::channel_name(s, s.selected_channel));
    let w = pane::field_width(ui, true, false, &name).clamp(96.0, 190.0);
    if right - w < x { return; }
    let color = channel.and_then(|c| crate::views::rack::studio::row_color(s, c)).unwrap_or(ui.t.text_faint);
    pane::field(ui, Rect::new(right - w, bar.y, w, bar.h), Some(color), None, &name, Action::PianoTarget,
        target_channel_tooltip(channel));
    right -= w + 6.0;
    if right - 48.0 < x { return; }
    for (label, cmd, lit, hint) in [
        ("S", NCmd::ChannelSolo, crate::rack::solo_active(s, s.selected_channel).then_some(brand::SOLO), "Solo"),
        ("M", NCmd::ChannelMute, channel.is_some_and(|c| !c.enabled).then_some(brand::MUTE), "Mute"),
    ] {
        let key = Rect::new(right - 22.0, cy - 9.0, 22.0, 18.0);
        pane::letter(ui, key, label, lit, Action::PianoCommand(cmd), hint);
        right -= 25.0;
    }
}

// ---- The inspector ------------------------------------------------------------------------------------------------

/// The velocity the inspector shows: the selected notes' middle one, or the one the next note gets.
pub(crate) fn velocity(s: &State) -> f32 {
    let notes = piano::notes(s);
    let picked: Vec<f32> = s.piano.selection_ref(s.pattern, piano::channel(s)).iter()
        .filter_map(|&i| notes.get(i)).map(|n| f32::from(n.velocity)).collect();
    if picked.is_empty() { return s.piano.last_controls.map_or(f32::from(Note::step(0, 0).velocity), |n| f32::from(n.velocity)); }
    picked.iter().sum::<f32>() / picked.len() as f32
}

/// How far Quantize moves the notes, in percent.
pub(crate) fn strength() -> u8 {
    crate::prefs::text(STRENGTH_KEY).and_then(|v| v.parse::<u8>().ok()).unwrap_or(100).min(100)
}

pub(crate) fn set_strength(value: u8) {
    crate::prefs::set_text(STRENGTH_KEY, &value.min(100).to_string());
}

pub(super) fn inspector(ui: &mut Ui, s: &State, r: Rect) {
    use crate::harmony::HCmd;
    use crate::workspace_visibility::shown;
    let t = ui.t;
    let language = Language::current();
    let px = 1.0 / ui.c.scale;
    ui.c.fill_cell(r, t.inspector_panel);
    ui.c.fill_cell(Rect::new(r.right() - px, r.y, px, r.h), t.window_border);
    ui.hit(r, Action::Swallow, "");
    let body = Rect::new(r.x + 12.0, r.y + 10.0, r.w - 24.0, r.h - 16.0);
    let fits = |y: f32, h: f32| y + h <= body.bottom();
    let mut y = body.y;

    // A line with a name and a number, a slider under it.
    let level = |ui: &mut Ui, y: f32, name: &str, value: String, at: f32, action: Action, hint: &str| {
        pane::caption(ui, Rect::new(body.x, y, body.w, 16.0), name, &value);
        pane::slider(ui, Rect::new(body.x - 2.0, y + 18.0, body.w + 4.0, 16.0), at, action, hint);
    };
    if fits(y, 34.0) {
        let v = velocity(s);
        level(ui, y, language.text("Velocity"), format!("{}", (v * 127.0 / 128.0).round() as i32), v / 128.0, Action::PianoStudio(Hit::Velocity),
            "Velocity of the selected notes, or of the next one");
        y += 46.0;
    }
    if fits(y, 62.0) {
        let k = strength();
        level(ui, y, language.text("Quantize"), format!("{k}%"), f32::from(k) / 100.0, Action::PianoStudio(Hit::Strength), "How far the notes move to the grid");
        let cy = y + 48.0;
        let more = Rect::new(body.right() - 26.0, cy - 11.0, 26.0, 22.0);
        pane::wide(ui, Rect::new(body.x, cy - 11.0, more.x - 6.0 - body.x, 22.0), language.text("Apply"), Action::PianoStudio(Hit::Quantize),
            "Move the selected notes, or all of them, to the grid (Ctrl+Q)", false);
        pane::sign(ui, more, &glyphs::MORE, Action::PianoCommand(NCmd::Dialog(crate::piano_dlg::Tool::Quantize)), "Quantize... (Alt+Q)", false);
        y += 76.0;
    }
    if fits(y, 42.0) {
        let harmony = &s.piano.harmony;
        pane::caption(ui, Rect::new(body.x, y, body.w, 16.0), language.text("Scale"), "");
        let row = Rect::new(body.x, y + 19.0, body.w, 22.0);
        let key = 50.0;
        pane::field(ui, Rect::new(row.x, row.y, key, row.h), None, None, crate::harmony::ROOTS[harmony.root as usize], Action::Harmony(HCmd::Menu(0)), "Choose piano roll key");
        pane::field(ui, Rect::new(row.x + key + 6.0, row.y, row.w - key - 6.0, row.h), None, None, language.text(crate::chords::label(harmony.scale)),
            Action::Harmony(HCmd::Menu(1)), "Choose piano roll scale");
        y += 48.0;
        for (label, on, cmd, hint) in [
            ("Highlight it", harmony.shade, HCmd::Shade, "Shows which rows belong to the scale"),
            ("Keep notes in it", harmony.edit_snap, HCmd::EditSnap, "Notes you draw or move go to the nearest note of the scale"),
            ("Hide other keys", harmony.scale_only, HCmd::ScaleOnly, "Scale Notes Only: hide out-of-scale keys"),
        ] {
            if !fits(y, 18.0) { break; }
            pane::check(ui, body.x, y + 9.0, body.w, language.text(label), Action::Harmony(cmd), language.text(hint), on);
            y += 21.0;
        }
        y += 9.0;
    }
    if shown("visible_piano-chords") && fits(y, 22.0) {
        let typed = shown(crate::harmony::typed::VISIBILITY);
        let half = if typed { (body.w - 6.0) / 2.0 } else { body.w };
        pane::wide(ui, Rect::new(body.x, y, half, 22.0), language.text("Chords"), Action::Harmony(HCmd::Open), language.text("Chord workspace (Alt+P)"), s.piano.harmony.open);
        if typed {
            pane::wide(ui, Rect::new(body.x + half + 6.0, y, half, 22.0), language.text("Type"), Action::Harmony(HCmd::TypeChords), language.text("Type chords"),
                crate::harmony::typed::active(s));
        }
    }
}

// ---- Over the keyboard: what new notes are ------------------------------------------------------------------------

/// The colour group of new notes, and whether they slide or glide.
pub(super) fn corner(ui: &mut Ui, s: &State, tab: Rect) {
    let t = ui.t;
    ui.c.fill_cell(tab, t.window_title);
    let cy = tab.cy();
    let gap = 3.0;
    let swatch = Rect::new(tab.x + 6.0, cy - 9.0, (tab.w - 12.0 - 2.0 * (18.0 + gap)).clamp(18.0, 60.0), 18.0);
    let group = crate::piano_note_mode::color(t, crate::piano_note_mode::current(s));
    // The first group takes the pattern's colour, as the notes do.
    let group = if crate::piano_note_mode::current(s) == 0 { super::own_colour(ui, s).unwrap_or(group) } else { group };
    let hot = ui.hit(swatch, Action::PianoCommand(NCmd::NoteColorMenu), "Note color: choose a color group; apply color/type to selected notes");
    pane::face(ui, swatch, if hot { t.button_hi } else { t.button });
    ui.c.fill_rrect(Rect::new(swatch.x + 4.0, cy - 5.0, swatch.w - 8.0, 10.0), 2.5, group);
    let mut x = swatch.right() + gap;
    for (glide, on, cmd, hint) in [
        (true, s.piano.draw_porta, NCmd::DrawPorta, "Portamento notes: toggle glide into newly drawn notes"),
        (false, s.piano.draw_slide, NCmd::DrawSlide, "Slide / glide notes: the note length sets the slide duration"),
    ] {
        let key = Rect::new(x, cy - 9.0, 18.0, 18.0);
        let hot = ui.hit(key, Action::PianoCommand(cmd), hint);
        pane::face(ui, key, if on { t.main() } else if hot { t.button_hi } else { t.button });
        let ink = if on { os_theme::design::ink_on(t.main()) } else { t.glyph };
        let (cx, d) = (key.cx(), 4.5);
        if glide {
            ui.c.polyline(&[(cx - d, cy + 3.0), (cx - 1.5, cy + 3.0), (cx + 1.5, cy - 3.0), (cx + d, cy - 3.0)], 1.3, ink);
        } else {
            ui.c.polyline(&[(cx - d, cy + 3.5), (cx + d, cy - 3.5), (cx + d, cy + 3.5), (cx - d, cy + 3.5)], 1.2, ink);
        }
        x = key.right() + gap;
    }
    let px = 1.0 / ui.c.scale;
    ui.c.fill_cell(Rect::new(tab.right() - px, tab.y, px, tab.h), t.window_border);
    ui.c.fill_cell(Rect::new(tab.x, tab.bottom() - px, tab.w, px), t.window_border);
}

// ---- The ruler ----------------------------------------------------------------------------------------------------

/// The bars' numbers and, under them, the pattern (or the region of the song) that is open, over its own length.
#[allow(clippy::too_many_arguments)]
pub(super) fn ruler(ui: &mut Ui, s: &State, l: &Layout, g: &Geom, range: Option<(f32, f32)>, at: f32, bounds: (f32, f32), markers: &[os_model::TimeMarker]) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let r = Rect::new(l.ruler.x, l.ruler.y, l.ruler.w + SCROLL, RULER);
    let band = Rect::new(r.x, r.bottom(), r.w, NAME);
    ui.c.fill_rect_gradient(r, t.ruler.shade(0.02), t.ruler.shade(-0.01), 0.0);
    ui.c.fill_cell(band, t.ruler.shade(-0.035));
    ui.hit(l.ruler, Action::PianoRuler, "Play start · Ctrl-drag, right-drag or double-click and drag to select time");
    ui.c.push_clip(l.ruler);
    if let Some((x0, x1)) = range {
        let part = Rect::span(x0, x1, r.y + 1.0, r.bottom() - 1.0);
        ui.c.fill_rrect(part, 3.0, t.main().with_alpha(120));
    }
    let bar_px = g.ppt * g.bar as f32;
    let step = [1, 2, 4, 8, 16, 32].into_iter().find(|n| bar_px * *n as f32 >= 30.0).unwrap_or(64);
    let beats = (g.bar / g.beat.max(1)).max(1);
    for (tick, n) in g.bar_lines(g.scroll_x + l.grid.w / g.ppt) {
        let x = g.x_of(tick as f32);
        if x > l.grid.right() { break; }
        if (n - 1) % step != 0 || x < l.grid.x - bar_px.max(40.0) { continue; }
        let ink = t.ruler_text;
        ui.c.fill_cell(Rect::new(x, r.y, px, r.h), ink.with_alpha(150));
        let beat_px = g.ppt * g.beat as f32;
        if step == 1 && beat_px >= 12.0 {
            for k in 1..beats {
                let x = x + beat_px * k as f32;
                ui.c.fill_cell(Rect::new(x, r.bottom() - 6.0, px, 6.0), ink.with_alpha(90));
                if beat_px >= 46.0 {
                    ui.c.text(Font::new(11), x + 4.0, r.y + 6.0, ink.mix(t.ruler, 0.45), &format!("{n}.{}", k + 1));
                }
            }
        }
        ui.c.text(Font::new(12).bold(), x + 5.0, r.y + 5.0, ink, &n.to_string());
    }
    // What is open, on its own colour.
    let name = pattern_band_label(s);
    let color = super::own_colour(ui, s).unwrap_or(t.main());
    let part = Rect::span(bounds.0, bounds.1, band.y, band.bottom() - px);
    let seen = part.intersect(&band);
    if !seen.is_empty() {
        ui.c.fill_rrect(part, 3.0, color.mix(BLACK, 0.42));
        ui.c.fill_cell(Rect::new(part.x, part.y, part.w, px), WHITE.with_alpha(38));
        let x = part.x.max(band.x) + 6.0;
        ui.c.text_clip(Font::new(10).bold(), x, band.y + 1.5, (seen.right() - x - 4.0).max(0.0), color.mix(WHITE, 0.62), &name);
    }
    for (i, marker) in markers.iter().enumerate() {
        let name = crate::views::playlist::marker_label(marker);
        let x = g.x_of(marker.position as f32).round();
        if x < l.grid.x - 200.0 || x > l.grid.right() { continue; }
        let tab = Rect::new(x, band.y + 0.5, ui.c.text_width(Font::new(10), &name) + 12.0, NAME - 1.5);
        let hit = tab.intersect(&band);
        if !hit.is_empty() { ui.hit(hit, Action::PianoMarker(i), "Right-click for marker options"); }
        ui.c.fill_rrect(tab, 3.0, t.button_hi);
        ui.c.text(Font::new(10), x + 6.0, band.y + 1.5, t.text, &name);
    }
    ui.c.fill_cell(Rect::new(r.x, band.bottom() - px, r.w, px), t.window_border);
    if (l.grid.x - 8.0..=l.grid.right() + 8.0).contains(&at) { pane::playhead_tab(ui, at, r.y + 9.0, r.bottom()); }
    ui.c.pop_clip();
}

/// The playhead across the notes and the lane under them.
pub(super) fn playhead(ui: &mut Ui, x: f32, area: Rect) {
    let px = 1.0 / ui.c.scale;
    let x = x.round();
    for side in [x - px, x + 1.0] { ui.c.fill_cell(Rect::new(side, area.y, px, area.h), BLACK.with_alpha(120)); }
    ui.c.fill_cell(Rect::new(x, area.y, 1.0, area.h), HEAD);
}

// ---- Notes and their velocity -------------------------------------------------------------------------------------

/// A note's face and the line in it that shows its velocity. Returns the body and the ink for what stands on it.
pub(super) fn note(ui: &mut Ui, r: Rect, color: Color, velocity: u8, selected: bool, muted: bool) -> (Rect, Color, Color) {
    let px = 1.0 / ui.c.scale;
    let loud = f32::from(velocity.min(128)) / 128.0;
    // Soft notes are darker.
    let face = if muted { Color::rgb(0x5c5c61) } else { color.mix(BLACK, 0.34 * (1.0 - loud)) };
    let face = if selected { face.mix(WHITE, 0.42) } else { face };
    let radius = 3.0_f32.min(r.w / 2.0).min(r.h / 2.0);
    ui.c.fill_rrect(r, radius, if selected { WHITE } else { face.mix(BLACK, 0.55) });
    let body = r.inset(if selected { 1.0 } else { px });
    if !body.is_empty() { ui.c.fill_rect_gradient(body, face.mix(WHITE, 0.10), face.mix(BLACK, 0.06), (radius - px).max(0.0)); }
    // One ink for all the notes of a colour, soft or loud.
    let ink = if muted { WHITE.with_alpha(150) } else { os_theme::design::ink_on(color) };
    if !muted && body.w > 10.0 && body.h >= 9.0 {
        let line = Rect::new(body.x + 3.0, body.bottom() - 3.5, (body.w - 6.0) * loud, 1.5);
        ui.c.fill_rrect(line, 0.75, ink.with_alpha(95));
    }
    (body, face.mix(BLACK, 0.55), ink)
}

/// A velocity's stem with its handle.
pub(super) fn stem(ui: &mut Ui, x: f32, top: f32, base: f32, color: Color, selected: bool) {
    let (y, h) = (top.min(base), (base - top).abs());
    ui.c.fill_rrect(Rect::new(x - 0.25, y, 2.0, h), 1.0, color);
    ui.c.fill_circle(x + 0.75, top + 1.0, 4.25, BLACK.with_alpha(110));
    ui.c.fill_circle(x + 0.75, top + 0.5, 3.75, if selected { WHITE } else { color.mix(WHITE, 0.22) });
}

/// Between the notes and the lane: the seam that shares the room out.
pub(super) fn seam(ui: &mut Ui, r: Rect) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let hot = ui.hit(r, Action::PianoSplitter, "Event panel: drag to resize, double-click to hide or show");
    ui.c.fill_cell(r, t.window_title);
    ui.c.fill_cell(Rect::new(r.x, r.y, r.w, px), t.window_border);
    ui.c.fill_cell(Rect::new(r.x, r.bottom() - px, r.w, px), t.window_border);
    ui.c.fill_rrect(Rect::new(r.cx() - 14.0, r.cy() - 1.25, 28.0, 2.5), 1.25, if hot { t.text_dim } else { t.button_hi });
}

/// Beside the lane: which of the notes' values it shows.
pub(super) fn lane_name(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    ui.c.fill_cell(r, t.window_title);
    ui.c.fill_cell(Rect::new(r.right() - px, r.y, px, r.h), t.window_border);
    let key = Rect::new(r.x + 5.0, r.y + 4.0, r.w - 10.0, 20.0_f32.min(r.h - 4.0));
    if key.h < 8.0 { return; }
    let hot = ui.hit(key, Action::PianoLaneMenu, "Event panel: choose which note property to edit");
    pane::face(ui, key, if hot || s.lane_menu { t.button_hi } else { t.button });
    let mapped = crate::midi_out_instrument::controller_number(s.piano.lane)
        .and_then(|number| crate::midi_out_instrument::mapped_label(s, s.selected_channel, number));
    let label = match (mapped, s.piano.lane) {
        (Some(label), _) => label,
        (None, Lane::MidiCc(number)) => format!("CC{number}"),
        (None, lane) => Language::current().text(lane.name()).to_string(),
    };
    let font = ui.c.fit_font(Font::new(12), &label, (key.w - 24.0).max(1.0));
    let y = key.cy() - ui.c.line_height(font) / 2.0;
    ui.c.text_clip(font, key.x + 7.0, y, (key.w - 24.0).max(0.0), t.text, &label);
    glyphs::draw(ui, &glyphs::UP_DOWN, Rect::new(key.right() - 15.0, key.y, 11.0, key.h), 10.0, t.text_dim);
}

// ---- Using them ---------------------------------------------------------------------------------------------------

/// A slider of the inspector or of the bar while the mouse holds it.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    hit: Hit,
    rail: Rect,
    /// The beat in the middle of the view, which a zoom keeps there.
    middle: f32,
    /// The velocities before it moved, and what the slider showed.
    notes: Vec<(usize, u8)>,
    from: f32,
}

pub(crate) fn press(app: &mut App, hit: Hit) {
    match hit {
        Hit::Inspector => {
            crate::prefs::toggle(&INSPECTOR);
            app.invalidate();
        }
        Hit::Quantize => {
            app.state.message = crate::piano_tools::run(app, NCmd::Quantize { strength: strength(), starts_only: false });
            app.invalidate();
        }
        _ => {
            let rail = app.top_hit(app.mouse.0, app.mouse.1).map_or(Rect::new(0.0, 0.0, 1.0, 1.0), |h| h.rect);
            let s = &app.state;
            let grid = grid_rect(s);
            let ppq = f32::from(s.project.ppq.max(4));
            let notes = piano::notes(s);
            let picked = s.piano.selection_ref(s.pattern, piano::channel(s)).iter()
                .filter_map(|&i| notes.get(i).map(|n| (i, n.velocity))).collect();
            let middle = s.piano.scroll_x / ppq + grid.w / 2.0 / s.piano.px_per_beat;
            let held = Held { hit, rail, middle, notes: picked, from: velocity(s) };
            if hit == Hit::Velocity && !held.notes.is_empty() { piano::snapshot_as(&mut app.state, "Note velocity"); }
            slide(app, &held, app.mouse.0);
            app.drag = Some(crate::app::Drag::PianoStudio(held));
        }
    }
}

/// The held slider follows the mouse at `x`.
pub(crate) fn slide(app: &mut App, held: &Held, x: f32) {
    let at = ((x - held.rail.x - 5.0) / (held.rail.w - 10.0).max(1.0)).clamp(0.0, 1.0);
    let s = &mut app.state;
    match held.hit {
        Hit::Strength => set_strength((at * 100.0).round() as u8),
        Hit::Velocity if held.notes.is_empty() => {
            let note = s.piano.last_controls.unwrap_or(Note::step(0, 0));
            s.piano.last_controls = Some(Note { velocity: (at * 128.0).round().max(1.0) as u8, ..note });
        }
        Hit::Velocity => {
            // The selected notes keep their differences.
            let by = at * 128.0 - held.from;
            let pattern = piano::pattern_mut(s);
            for &(i, before) in &held.notes {
                if let Some(note) = pattern.notes.get_mut(i) { note.velocity = (f32::from(before) + by).round().clamp(1.0, 128.0) as u8; }
            }
            s.piano.dirty = true;
        }
        Hit::Zoom(true) => {
            let grid = grid_rect(s);
            let row = (s.piano.scroll_y + grid.h / 2.0) / s.piano.row_h.max(1.0);
            s.piano.row_h = zoom_at(at, true).round();
            s.piano.scroll_y = row * s.piano.row_h - grid.h / 2.0;
            piano::clamp_scroll(s, grid.h);
        }
        Hit::Zoom(false) => {
            let grid = grid_rect(s);
            s.piano.px_per_beat = zoom_at(at, false);
            s.piano.scroll_x = ((held.middle - grid.w / 2.0 / s.piano.px_per_beat) * f32::from(s.project.ppq.max(4))).max(0.0);
        }
        Hit::Inspector | Hit::Quantize => {}
    }
    app.damage_piano();
}

fn target_channel_tooltip(channel: Option<&os_model::Channel>) -> &'static str {
    if channel.is_some_and(|c| !matches!(c.kind, os_model::ChannelKind::Plugin | os_model::ChannelKind::Sampler | os_model::ChannelKind::Layer)) {
        "Target channel (not a note channel; wheel: channels with notes; right-click: settings)"
    } else {
        "Target channel (wheel: channels with notes; right-click: settings)"
    }
}

fn pattern_band_label(s: &State) -> String {
    let number = s.pattern.max(1);
    let name = crate::patterns::name_of(s, number);
    let instances = s.project.arrangement().map_or(0, |a| {
        a.clips.iter().filter(|c| c.source == os_model::ClipSource::Pattern(number)).count()
    });
    if instances >= 2 { format!("{name} (×{instances})") } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::{ChannelKind, Clip, ClipSource};

    #[test]
    fn studio_piano_roll_matches_playlist_pattern_colour() {
        let mut app = App::new(None);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.state.pattern = 1;
        app.state.studio = true;
        if let Some(p) = app.state.project.patterns.iter_mut().find(|p| p.number == 1) {
            p.color = None;
        }
        let expected = crate::views::playlist::studio_region_color(ClipSource::Pattern(1), None);
        assert_eq!(super::super::pattern_colour(true, &app.state), Some(expected));
    }

    #[test]
    fn studio_piano_roll_flags_non_note_channel_and_counts_pattern_instances() {
        let mut app = App::new(None);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.state.pattern = 1;
        app.state.studio = true;
        app.state.project.channels.get_mut(0).expect("channel 0").kind = ChannelKind::AudioClip;
        app.state.selected_channel = 0;
        if app.state.project.arrangements.is_empty() {
            app.state.project.arrangements.push(os_model::Arrangement { number: 1, ..Default::default() });
        }
        app.state.project.arrangement_mut().unwrap().clips.push(Clip::new(0, 96, 0, ClipSource::Pattern(1)));
        assert!(!pattern_band_label(&app.state).contains("(×"), "got {}", pattern_band_label(&app.state));
        {
            let arr = app.state.project.arrangement_mut().unwrap();
            arr.clips.push(Clip::new(96, 96, 1, ClipSource::Pattern(1)));
            arr.clips.push(Clip::new(192, 96, 2, ClipSource::Pattern(1)));
        }
        assert!(pattern_band_label(&app.state).ends_with(" (×3)"), "got {}", pattern_band_label(&app.state));
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        app.state.raise(Win::PianoRoll);
        app.paint(&mut canvas, None);
        let tip = app.hits.iter().find(|h| h.action == Action::PianoTarget).map(|h| &*h.hint).unwrap_or("");
        assert!(tip.contains("not a note channel"), "unexpected tooltip: {tip}");
    }
}
