// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Piano roll window: toolbar, keyboard, note grid, ruler, overview and the velocity panel.
// spec: ui/piano-roll.md

use os_model::Note;
use os_theme::Palette;
use os_ui::kit::lemon as lk;
use os_ui::{Color, Font, Rect};
use std::collections::HashSet;

use super::{resize_zones, window_body, FrameInfo};
use crate::app::{Action, Live, Scroll, State, Ui, Win};
use crate::icons::{self, Icon};
use crate::piano::{self, Geom, Lane, Overlay, Tool};

pub(crate) mod studio;

/// Default grid row pitch: 17 px of fill plus a 1 px separator (§3); the vertical zoom changes it (§3a).
pub const ROW: f32 = 18.0;
/// Highest key shown (B10); the lowest is 0 (C0) (§3).
pub const TOP_KEY: i32 = 131;

/// Key name in FL's naming (key 60 = C5) (§3), as the settings choose it (`crate::note_names`).
pub fn key_name(key: i32) -> String {
    crate::note_names::note_name(&crate::settings_file::store(), key)
}

pub fn is_black(key: i32) -> bool {
    matches!(key.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

/// `c` minus `d` on every channel (the grid's line colors are the row fill minus a constant, §3), the constant scaled by
/// the theme's grid line strength (`PRGridContrast`, spec: ui/flstheme.md §3).
fn sub(t: &os_theme::Palette, c: Color, d: u8) -> Color {
    let d = (f32::from(d) * t.pr_lines).round().clamp(0.0, 255.0) as u8;
    Color { r: c.r.saturating_sub(d), g: c.g.saturating_sub(d), b: c.b.saturating_sub(d), a: c.a }
}

/// The bar line colour at the theme's grid line strength (spec: ui/flstheme.md §3, PRGridContrast).
fn bar_line(t: &os_theme::Palette) -> Color {
    t.pr_line(t.pr_bar)
}

/// The regions of the window for a given window rect `r` (§1; offsets from the client corner at
/// x 209, y 83).
pub struct Layout {
    pub tab: Rect,
    pub overview: Rect,
    pub ruler: Rect,
    pub warp: Rect,
    pub keys: Rect,
    pub grid: Rect,
    pub vscroll: Rect,
    pub splitter: Rect,
    pub label: Rect,
    pub panel: Rect,
}

pub const CONTROL_NOTE_COLORS: &str = "visible_piano-control-note-colors";
pub const SOLID_SHARED_NOTES: &str = "visible_piano-shared-same-instrument-solid";
pub const PART_STYLING_VISIBILITY: &str = "visible_piano-shared-part-styling";
pub const PITCH_LABELS_VISIBILITY: &str = "visible_piano-clean-pitch-labels";

pub(crate) fn pitch_labels_shown(s: &State) -> bool {
    crate::clean_preview::design(s).is_none() || crate::workspace_visibility::shown(PITCH_LABELS_VISIBILITY)
}

/// `split`: how the height under the ruler is shared by the grid and the event panel (spec:
/// ui/event-panel-splitter.md; the default puts the splitter at bottom − 185, §1).
///
/// The overview (the horizontal scroll bar) is 22 px tall and the vertical scroll bar's column 22 px wide; with
/// "Small scrollbars in editors" 11 and 12 px (about half, as FL's playlist measured; spec: ui/settings-choices.md
/// "Miscellaneous"), the room going to the ruler and the grid.
pub(crate) fn warp_height(s: &State) -> f32 {
    if crate::piano_warp::shown(s) { 17.0 } else { 0.0 }
}

pub fn layout(r: Rect, split: crate::piano_split::Split, pitch: f32, warp: f32) -> Layout {
    use crate::piano_split::BAND;
    let (hbar, vcol) = if super::small_scrollbars() { (11.0, 12.0) } else { (22.0, 22.0) };
    let bottom = r.bottom();
    let kw = f32::from(crate::piano_tools::keyboard_width()).min((r.w - 120.0).max(40.0));
    let gx = r.x + kw + 2.0;
    let gr = r.right() - vcol - 1.0;
    let preview = crate::workspace_visibility::shown("visible_piano-map")
        && crate::piano_tools::view_on("piano_mini_preview", true);
    let extra = if preview {
        (hbar * f32::from(crate::piano_tools::preview_height() - 1)).min((r.h - pitch - 154.0).max(0.0))
    } else { 0.0 };
    let gy = r.y + 64.0 + pitch + extra + warp;
    let split = gy + split.grid_h(bottom - gy - BAND);
    Layout {
        tab: Rect::new(r.x, r.y + 23.0 + pitch, kw, 41.0),
        overview: Rect::new(r.x + kw + 1.0, r.y + 23.0 + pitch, gr - r.x - kw + 1.0, hbar + extra),
        ruler: Rect::new(r.x + kw + 1.0, r.y + 23.0 + pitch + hbar + extra, gr - r.x - kw + 1.0, 41.0 - hbar),
        warp: Rect::new(gx, gy - warp, gr - gx, warp),
        keys: Rect::new(r.x, gy, kw, split - gy),
        grid: Rect::new(gx, gy, gr - gx, split - gy),
        vscroll: Rect::new(gr + 1.0, r.y + 23.0 + pitch, r.right() - gr - 1.0, split - r.y - 23.0 - pitch),
        splitter: Rect::new(r.x, split, r.w, BAND),
        label: Rect::new(r.x, split + BAND, kw, bottom - split - BAND),
        panel: Rect::new(gx, split + BAND, gr - gx, bottom - split - BAND),
    }
}

/// The note grid the piano roll would paint now (where it opens, before it is painted).
pub fn grid_rect(s: &State) -> Rect {
    let (r, _) = super::frame_rects(s, Win::PianoRoll, s.win_rect(Win::PianoRoll));
    let (r, pane) = crate::harmony::dock(s, r);
    let (r, _) = inspector_rect(s, r);
    regions(s, r, pane.is_some()).grid
}

/// `layout` in the skin that draws.
fn regions(s: &State, r: Rect, docked: bool) -> Layout {
    let (split, pitch, warp) = (editor_split(s, docked), pitch_row(s, r), warp_height(s));
    if s.studio { studio::layout(r, split, pitch, warp) } else { layout(r, split, pitch, warp) }
}

/// What the inspector beside the notes leaves them, and the inspector.
fn inspector_rect(s: &State, r: Rect) -> (Rect, Option<Rect>) {
    if s.studio { studio::sides(r) } else { smooth_inspector_rect(s, r) }
}

fn smooth_inspector_rect(s: &State, r: Rect) -> (Rect, Option<Rect>) {
    if !s.ml_smooth || r.w < 680. || r.h < 190. {
        return (r, None);
    }
    let width = if r.w < 950. { 142. } else { 172. };
    (Rect::new(r.x + width, r.y, r.w - width, r.h), Some(Rect::new(r.x, r.y + 23., width, r.h - 23.)))
}

fn smooth_inspector(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    ui.c.fill_cell(r, t.inspector_panel);
    ui.c.fill_cell(Rect::new(r.right() - 1., r.y, 1., r.h), t.window_border);
    let title = Rect::new(r.x, r.y, r.w - 1., 28.);
    ui.c.fill_cell(title, t.window_title);
    icons::draw(ui.c, Icon::PianoRoll, Rect::new(title.x + 9., title.y + 7., 15., 14.), t.text);
    ui.c.text(Font::new(13).bold(), title.x + 30., title.y + 5., t.text, "Inspector");
    let channel = s.project.channels.get(s.selected_channel);
    let target = channel.and_then(|c| c.name.as_deref()).unwrap_or("Instrument");
    let selection = s.piano.selection_ref(s.pattern, channel.map(|c| c.index)).len();
    let info = if selection > 0 {
        format!("{selection} selected")
    } else {
        crate::patterns::name_of(s, s.pattern.max(1))
    };
    ui.c.text_clip(Font::new(11), r.x + 10., title.bottom() + 7., r.w - 20., t.text_dim, &info);
    let snap = crate::piano_snap::hint(s);
    for (i, (label, value, action)) in [
        ("Track", target, Action::PianoTarget),
        ("Grid", snap.strip_prefix("Snap: ").unwrap_or(&snap), Action::PianoSnapMenu),
        (
            "Quantize",
            "Quantize…",
            Action::PianoCommand(crate::piano_tools::NCmd::Dialog(crate::piano_dlg::Tool::Quantize)),
        ),
        ("Automation", s.piano.lane.menu_name(), Action::PianoLaneMenu),
    ]
    .into_iter()
    .enumerate()
    {
        let y = title.bottom() + 28. + i as f32 * 38.;
        if y + 34. > r.bottom() {
            break;
        }
        ui.c.text(Font::new(10), r.x + 10., y, t.text_dim, label);
        let b = Rect::new(r.x + 8., y + 13., r.w - 17., 20.);
        let hot = ui.hit(b, action, label);
        ui.c.fill_rrect(b, 3., if hot { t.button_hi } else { t.button });
        ui.c.text_clip(Font::new(11), b.x + 6., b.y + 2., b.w - 19., t.text, value);
        icons::draw(ui.c, Icon::ArrowDown, Rect::new(b.right() - 13., b.cy() - 4., 8., 8.), t.text_dim);
    }
}

fn editor_split(s: &State, docked: bool) -> crate::piano_split::Split {
    let mut split = s.piano.split;
    if docked && split.f.is_none() {
        split.f = Some(0.78);
    }
    split
}

fn pitch_row(s: &State, r: Rect) -> f32 {
    if crate::piano_pitch::shown(s) && r.h >= 150. { 26. } else { 0. }
}

// Keep the detach and window controls clear at the right edge.
const TITLE_BUTTON_SPACE: f32 = 92.0;

/// Velocity colors for ungrouped notes. The explicit note color and mute modes take precedence.
fn smooth_velocity(velocity: u8) -> Color {
    let stops = [0x447fc3, 0x4ab6bc, 0x78c952, 0xd5cc4e, 0xee9946, 0xe75d4f];
    let position = (f32::from(velocity) / 128.).min(1.) * (stops.len() - 1) as f32;
    let i = position.floor() as usize;
    Color::rgb(stops[i]).mix(Color::rgb(stops[(i + 1).min(stops.len() - 1)]), position.fract())
}

fn note_colors(
    t: &Palette, n: &Note, selected: bool, polished: bool, harmony: bool, ml_smooth: bool, shared: Option<Color>,
    own: Option<Color>, edges: [Option<Color>; 2],
) -> (Color, Color, Color, Color) {
    if selected && !polished {
        return (t.note_sel_top, t.note_sel_bottom, t.note_sel_rim, t.note_sel_text);
    }
    if n.muted() {
        return (t.s(0x6d7276), t.s(0x63686c), t.s(0x474a4d), t.tx(0xc4c8cc));
    }
    let (top, bottom, rim, text) = if let Some(c) = shared {
        (c.shade(0.08), c.shade(-0.08), c.shade(-0.30), lk::ink_on(c))
    } else if n.group & 15 == 0 && t.appearance.note_groups & 1 == 0 {
        if harmony && !t.style.studio() {
            let note = crate::harmony::WORKSPACE_NOTE;
            (note, note.shade(-0.07), note.shade(-0.32), lk::ink_on(note))
        } else if t.style.ml_clear {
            let face=t.note_top.mix(t.text,0.44*(1.-f32::from(n.velocity.min(127))/127.));
            (face,face,t.note_rim,lk::ink_on(face))
        } else if ml_smooth {
            let note = smooth_velocity(n.velocity);
            (note, note.shade(-0.06), note.shade(-0.35), lk::ink_on(note))
        } else {
            // The pattern's own colour in the Studio skin.
            own.map_or((t.note_top, t.note_bottom, t.note_rim, t.note_text),
                |c| (c.mix(Color::rgb(0xffffff), 0.20), c, c.mix(Color::rgb(0), 0.45), lk::ink_on(c)))
        }
    } else {
        let c = crate::piano_note_mode::color(t, n.group & 15);
        (c.shade(0.08), c.shade(-0.08), c.shade(-0.30),
            crate::piano_note_mode::custom_color(t, n.group).map_or(Color::rgb(0x152019), lk::ink_on))
    };
    if edges == [None; 2] { return (top, bottom, rim, text); }
    let top = edges[0].unwrap_or(top);
    let bottom = edges[1].unwrap_or(bottom);
    let face = top.mix(bottom, 0.5);
    (top, bottom, face.shade(-0.30), lk::ink_on(face))
}

pub(crate) fn preview_box(ui: &mut Ui, rect: Rect, rim: Color, color: Color) -> Rect {
    let k = ui.c.scale;
    let snap = |p: f32| (p * k).round() / k;
    let (x, y) = (snap(rect.x), snap(rect.y));
    let outer = Rect::new(x, y, snap(rect.right()) - x, snap(rect.bottom()) - y);
    let edge = 1.0 / k;
    if outer.w <= edge * 2.0 || outer.h <= edge * 2.0 {
        ui.c.fill_cell(outer, color);
        return outer;
    }
    let body = outer.inset(edge);
    ui.c.fill_cell(outer, rim);
    ui.c.fill_cell(body, color);
    body
}

fn harmony_boxes(ui:&mut Ui,s:&State,x:f32,y:f32,w:f32,h:f32,gap:f32) {
    let harmony=&s.piano.harmony;
    let key_w=40.;
    for (b,text,menu,hint) in [
        (Rect::new(x,y,key_w,h),crate::harmony::ROOTS[harmony.root as usize],0,"Choose piano roll key"),
        (Rect::new(x+key_w+gap,y,w-key_w-gap,h),crate::chords::label(harmony.scale),1,"Choose piano roll scale"),
    ] {
        ui.hit(b,Action::Harmony(crate::harmony::HCmd::Menu(menu)),hint);
        if crate::clean_preview::design(s).is_some() {
            preview_box(ui, b, ui.t.splitter_dark, ui.t.sunken);
        } else {
            super::sunken(ui,b,ui.t.sunken);
        }
        let font = Font::new(11);
        let label_y = if crate::clean_preview::design(s).is_some() { b.cy() - ui.c.line_height(font) / 2.0 } else { b.cy() - 6.0 };
        ui.c.text_clip(font, b.x + 4.0, label_y, b.w - 13.0, ui.t.text, text);
        os_ui::kit::triangle(ui.c,b.right()-5.,b.cy(),2.5,os_ui::kit::Dir::Down,ui.t.text_dim);
    }
}

/// The chord name of the selected notes, while ▸ View > Show chord name for selection is on and they make a chord of
/// the chords file (spec: ui/piano-chord-stamp.md §4).
pub fn chord_name(s: &State) -> Option<String> {
    if !s.piano.chord_name {
        return None;
    }
    let ch = piano::channel(s);
    let sel = s.piano.selection(s.pattern(), ch);
    if sel.len() < 2 {
        return None;
    }
    let notes = crate::edit::notes::notes(&s.session);
    let picked: Vec<Note> = sel.iter().filter_map(|&i| notes.get(i).copied()).collect();
    crate::chord_stamp::name_of(&picked)
}

pub fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    let t = ui.t;
    let channel = s.project.channels.get(s.selected_channel);
    window_body(ui, r);
    let outer = r;
    let docked = s.studio && crate::dock::holds(s, Win::PianoRoll);
    let (r, _) = super::framed(ui, s, Win::PianoRoll, r, "", 408.0, !docked);
    let polished = crate::clean_preview::design(s).is_some();
    let harmony_in_title = s.studio || toolbar(ui, s, r);
    if r.h < 2.0 * crate::app::TITLE_H {
        return; // collapsed to the title bar
    }
    let whole = r;
    let (r, harmony_pane) = crate::harmony::dock(s, r);
    let (r, inspector) = inspector_rect(s, r);
    if s.studio { studio::toolbar(ui, s, whole, inspector.is_some()); }
    if let Some(inspector) = inspector {
        if s.studio { studio::inspector(ui, s, inspector); } else { smooth_inspector(ui, s, inspector); }
    }
    let pitch_row = pitch_row(s, r);
    if pitch_row > 0. {
        let bar = if s.studio { super::pane::BAR } else { 23. };
        crate::piano_pitch::paint_toolbar(ui, s, Rect::new(r.x, r.y + bar, r.w, pitch_row));
    }
    let mut l = regions(s, r, harmony_pane.is_some());
    if polished {
        // Align the control edges with the note grid instead of painting over its gutters.
        let left = l.grid.x;
        let right = l.grid.right();
        l.tab.w = left - l.tab.x;
        l.overview = Rect::new(left, l.overview.y, l.grid.w, l.overview.h);
        l.ruler = Rect::new(left, l.ruler.y, l.grid.w, l.ruler.h);
        l.vscroll = Rect::new(right, l.vscroll.y, r.right() - right, l.vscroll.h);
        l.keys.w = left - l.keys.x;
        l.label.w = left - l.label.x;
        if s.piano.lane != Lane::ChanPitch && !s.mpe.open {
            l.panel.w = r.right() - l.panel.x;
        }
    }
    if !harmony_in_title && l.overview.w>=180. {
        let w=134.;
        harmony_boxes(ui,s,l.overview.x,l.overview.y,w,l.overview.h,3.0);
        l.overview.x+=w;
        l.overview.w-=w;
    }
    let g = Geom::new(s, l.grid);
    let ch = channel.map(|c| c.index);
    let pat = s.project.patterns.iter().find(|p| p.number == s.pattern);
    let notes: &[Note] = pat.map_or(&[], |p| &p.notes);
    let warp_preview = crate::piano_warp::preview(s);
    let preview_notes = warp_preview.map(|shape| notes.iter().copied().map(|note| shape.note(note)).collect::<Vec<_>>());
    let notes = preview_notes.as_deref().unwrap_or(notes);
    let sel: HashSet<_> = s.piano.selection_ref(s.pattern, ch).iter().copied().collect();
    let pitch_labels = pitch_labels_shown(s);
    // Only a ruler time selection shades the grid, and only its columns (§10).
    let range = s.piano.range.map(|(a, b)| (g.x_of(a as f32), g.x_of(b as f32)));

    let lemon = super::lemon(ui);
    if s.studio { studio::corner(ui, s, l.tab); } else { crate::piano_note_mode::paint(ui,s,l.tab); }

    let active_clip=piano::active_clip(s);
    let song_grid=active_clip.as_ref().map(|_|Geom::timeline(s,l.grid));
    let timeline=song_grid.as_ref().unwrap_or(&g);
    // Where the pattern is heard, or where it starts from.
    let head = if f.playing {
        piano::playhead_x(s, &g, f.visual_tick, f.song)
    } else if active_clip.is_some() && s.song_mode {
        piano::playhead_x(s, &g, f64::from(s.playlist.pos), true)
    } else {
        None
    };
    if s.studio {
        let lane = l.overview;
        super::piano_scrollbar(ui, lane, false, timeline.scroll_x * timeline.ppt, l.grid.w, time_span(s, &l, timeline) * timeline.ppt, false);
        for side in [Rect::span(r.x, lane.x, lane.y, r.bottom()), Rect::span(lane.right(), r.right(), l.splitter.bottom(), r.bottom())] {
            ui.c.fill_cell(side, t.scrollbar);
        }
    } else { overview(ui, s, &l, timeline, notes, ch); }
    // A time-signature marker shows its signature (spec: ui/pattern-time-signature.md §2).
    let markers = s.project.pattern(s.pattern).map_or(&[][..], |p| &p.markers);
    if s.studio {
        let bounds = match active_clip.as_ref() {
            Some(c) => (timeline.x_of(c.position as f32), timeline.x_of(c.end() as f32)),
            None => (g.x_of(0.0), g.x_of(piano::pattern_length(s, s.pattern) as f32)),
        };
        let at = head.unwrap_or_else(|| rest_x(s, &g));
        studio::ruler(ui, s, &l, timeline, range, at, bounds, if active_clip.is_some() { &[] } else { markers });
    } else if let Some(c)=active_clip.as_ref(){
        let marker=(f64::from(c.position)+(f64::from(s.piano.marker)-crate::playlist::window(s,c).0)/c.pattern_rate()).max(0.) as u32;
        ruler(ui,&l,timeline,range,marker,&[],polished);
    }else{ruler(ui,&l,&g,range,s.piano.marker,markers,polished);}
    let warp_pins = pat.map_or(&[][..], |p| p.midi_warp.as_slice());
    if l.warp.h > 0.0 { warp_lane(ui, &l, &g, warp_pins, warp_preview); }
    // Lit keys: the one held with the mouse and this channel's notes playing now (§4).
    let mut lit: Vec<i32> = s.piano.held.into_iter().collect();
    lit.extend(s.piano.typed.iter().filter(|&&(c, _)| Some(c) == ch).map(|&(_, k)| k));
    lit.extend(f.sounding.iter().filter(|&&(c, _)| Some(c) == ch).map(|&(_, k)| i32::from(k)));
    ui.live(Live::Sounding, l.keys);
    keyboard(ui, &l, &g, &lit, polished);
    if polished {
        let edge = 1.0 / ui.c.scale;
        ui.c.fill_cell(Rect::new(l.tab.x, l.grid.y - edge, l.grid.x - l.tab.x, edge), t.splitter_dark);
    }
    if crate::synthwave::active(s) && !s.synthwave.keys.is_empty() {
        ui.c.push_clip(l.keys);
        let shaped = !crate::piano_tools::classic_keyboard() && g.keys.len() == (TOP_KEY+1) as usize;
        for (&key,&value) in &s.synthwave.keys {
            if !g.keys.contains(&key) { continue; }
            let width = if shaped && is_black(key) { l.keys.w*45./71. } else { l.keys.w-1. };
            let r = Rect::new(l.keys.x,g.y_of(key),width,(g.row-1.).max(1.));
            if !r.intersect(&l.keys).is_empty() {
                crate::synthwave::light_face(ui.c,r,s.neon_colors.inks[0],value);
            }
        }
        ui.c.pop_clip();
    }
    if s.piano.harmony.shade || s.piano.harmony.scale_only {
        ui.c.push_clip(l.keys);
        for &key in &g.keys {
            if key.rem_euclid(12)==i32::from(s.piano.harmony.root) {
                ui.c.fill_rect(Rect::new(l.keys.right()-3.,g.y_of(key),2.,(g.row-1.).max(1.)),ui.t.accent);
            }
        }
        ui.c.pop_clip();
    }
    grid(ui, s, &l, timeline, range);
    if s.studio && active_clip.is_none() {
        // Past its end the pattern begins again.
        let end = g.x_of(piano::pattern_length(s, s.pattern) as f32).max(l.grid.x);
        if end < l.grid.right() {
            ui.c.fill_cell(Rect::span(end, l.grid.right(), l.grid.y, l.grid.bottom()), Color::rgb(0).with_alpha(58));
        }
    }

    // Notes: ghosts of the other channels first (when shown, Alt+V), then this channel's (§5).
    ui.hit(l.grid, Action::PianoGrid, "Piano roll: click to add notes; Alt+wheel edits note velocity (empty space: row height); right-click empty space to deselect with Pencil or Brush");
    ui.c.push_clip(l.grid);
    crate::synthwave::pitch_rays(ui.c,s,&g);
    if l.warp.h > 0.0 {
        for (index, &tick) in warp_pins.iter().enumerate() {
            let at = warp_preview.filter(|shape| shape.index == index).map_or(tick, |shape| shape.to);
            let x = g.x_of(at as f32).round();
            ui.c.fill_rect(Rect::new(x, l.grid.y, 1., l.grid.h), t.accent.with_alpha(132));
        }
    }
    let detail = t.appearance.details;
    let ghost = if detail.enabled("detail_ghost") {t.detail_ghost} else {t.text_faint}
        .with_alpha(detail.ghost_alpha.unwrap_or(110));
    let ghosts = active_clip.is_none() && s.piano.ghosts && crate::workspace_visibility::shown("visible_piano-ghost");
    if ch.is_some() && active_clip.is_none() && !notes.iter().any(|n| Some(n.channel) == ch) {
        crate::simple::first_step(ui, l.grid, "Click to write a note, then press Space");
    }
    for n in notes.iter().filter(|n| ghosts && Some(n.channel) != ch) {
        if let Some(nr) = g.note_rect(n).filter(|nr| nr.intersect(&l.grid).w > 0.0) {
            let radius = if lemon { 3.0 } else { 2.0 };
            if detail.ghost_fill { ui.c.fill_rrect(nr.inset(1.5), radius, ghost.with_alpha(ghost.a / 2)); }
            ui.c.stroke_rrect(nr.inset(1.5), radius, detail.ghost_width.unwrap_or(1.), ghost);
        }
    }
    let style_parts = active_clip.is_some() && crate::workspace_visibility::shown(PART_STYLING_VISIBILITY);
    let part_colors: std::collections::BTreeMap<_, _> = s.project.channels.iter().filter(|_| style_parts)
        .map(|channel| (channel.index, piano::part_color_for_palette(t, channel.index, channel.rack.piano_part_color)))
        .collect();
    if let Some(session)=s.piano.clip_session.as_ref().filter(|_|active_clip.is_some()){
        let styled = style_parts;
        let parts: Vec<_> = (0..session.parts.len()).filter_map(|i| {
            let clip = session.clip(s, i)?;
            let os_model::ClipSource::Pattern(number) = clip.source else { return None };
            Some((i, clip, s.project.pattern(number)?))
        }).collect();
        for (i, clip, pattern) in parts {
            let mut projected = Geom::timeline(s, l.grid);
            projected.for_clip(s, &clip);
            let bounds = Rect::span(timeline.x_of(clip.position as f32), timeline.x_of(clip.end() as f32),
                l.grid.y, l.grid.bottom()).intersect(&l.grid);
            if bounds.is_empty() { continue; }
            ui.c.push_clip(bounds);
            for note in &pattern.notes {
                let same_instrument = Some(note.channel) == ch;
                if i == session.active && (same_instrument || !styled) { continue; }
                let Some(rect) = projected.note_rect(note) else { continue };
                let hit = rect.intersect(&bounds);
                if hit.is_empty() { continue; }
                let row = if s.piano.harmony.shade {
                    if s.piano.harmony.allows(i32::from(note.key)) { t.pr_row } else { t.pr_row_black.shade(-0.18) }
                } else if is_black(i32::from(note.key)) && s.piano.highlights {
                    t.pr_row_black
                } else { t.pr_row };
                let ink = part_colors.get(&note.channel).copied().unwrap_or_else(|| {
                    let color = crate::piano_note_mode::color(t, note.group);
                    if styled { os_theme::fl::readable(color, row, 0.45) } else { color }
                });
                let edges = crate::piano_note_mode::gradient_overrides(ui.regular_palette, note.group);
                let top = edges[0].unwrap_or(ink);
                let bottom = edges[1].unwrap_or(ink);
                let face = top.mix(bottom, 0.5);
                let solid = same_instrument && crate::workspace_visibility::shown(SOLID_SHARED_NOTES);
                let same_instrument_ghost = same_instrument && !solid;
                let body = rect.inset(1.0);
                let opacity = if solid { 255 } else if styled { 155 } else { 74 };
                if !same_instrument_ghost {
                    if edges == [None; 2] {
                        ui.c.fill_rrect(body, 2.0, ink.with_alpha(opacity));
                    } else {
                        ui.c.fill_rect_gradient(body, top.with_alpha(opacity), bottom.with_alpha(opacity), 2.0);
                    }
                }
                let edge = if styled {
                    crate::theme_library::track_label_ink(os_theme::fl::readable(face, row, 0.6), row)
                } else { face.shade(-0.2) };
                ui.c.stroke_rrect(body, 2.0, 1.0, edge.with_alpha(if solid || styled { 255 } else { 155 }));
                if pitch_labels && styled && hit.w >= 22.0 && projected.row >= 13.0 {
                    let label = key_name(i32::from(note.key));
                    let label_face = if same_instrument_ghost { row } else { row.mix(face, f32::from(opacity) / 255.0) };
                    let text = crate::theme_library::track_label_ink(t.text, label_face);
                    ui.c.text_clip(Font::new(11), hit.x + 3.0, rect.y + 2.0, hit.w - 6.0, text, &label);
                }
                ui.hit(hit, Action::PianoCommand(crate::piano_tools::NCmd::SessionPart(i, note.channel)),
                    "Click to edit this Playlist clip");
            }
            ui.c.pop_clip();
        }
    }
    for &(pattern,channel) in &s.piano.layers {
        if active_clip.is_some(){break;}
        if pattern==s.pattern && (Some(channel)==ch || ghosts) {continue;}
        if let Some(p)=s.project.pattern(pattern){for n in p.notes.iter().filter(|n|n.channel==channel){
            if let Some(r)=g.note_rect(n).filter(|r|r.intersect(&l.grid).w>0.){ui.c.stroke_rrect(r.inset(1.),2.,1.,t.accent.with_alpha(145));}
        }}
    }
    stack_edges(ui, &g, &l.grid, notes, ch);
    let label_font = Font::new(11);
    let own = own_colour(ui, s);
    // The group a click highlighted: a cyan outline, as FL (spec: ui/piano-note-groups.md §3).
    let group_hl = crate::note_groups::highlighted(s);
    let pitch_draw = crate::piano_pitch::shown(s);
    let points = crate::piano_pitch::points_active(s);
    let focus = if points && sel.len() == 1 { sel.iter().next().copied() } else {None};
    let indexed = notes.iter().enumerate().filter(|(i,_)| Some(*i) != focus)
        .chain(focus.and_then(|i|notes.get(i).map(|note|(i,note))));
    for (i, n) in indexed.filter(|(_, n)| Some(n.channel) == ch) {
        let pitch_focus = if points { focus == Some(i) } else { sel.contains(&i) };
        if pitch_draw && crate::piano_pitch::paint_note(ui, s, &g, i, n, pitch_focus) { continue; }
        let Some(nr) = g.note_rect(n) else { continue };
        let vis = nr.intersect(&l.grid);
        if vis.w <= 0.0 || vis.h <= 0.0 {
            continue;
        }
        let selected = sel.contains(&i);
        let hint = format!("{}  -  velocity {}%", key_name(i32::from(n.key)), (u32::from(n.velocity) * 100 + 64) / 128);
        ui.hit(vis, Action::PianoNote(i), hint);
        let edges = crate::piano_note_mode::gradient_overrides(ui.regular_palette, n.group);
        let explicit_gradient = !selected && !n.muted() && edges != [None; 2];
        let (top, bottom, rim, text) =
            note_colors(t, n, selected, polished, harmony_pane.is_some(), s.ml_smooth, part_colors.get(&n.channel).copied(), own, edges);
        let (body, rim, text) = if s.studio && !explicit_gradient {
            let (top, bottom, ..) = note_colors(t, n, false, false, harmony_pane.is_some(), false, part_colors.get(&n.channel).copied(), own, edges);
            studio::note(ui, nr, top.mix(bottom, 0.5), n.velocity, selected, n.muted())
        } else if s.fl_aero && !explicit_gradient {
            let face = if selected { t.accent } else { top.mix(bottom,0.42) };
            os_ui::aero::glass(ui.c,nr,face,3.);
            (nr.inset(1./ui.c.scale),rim,lk::ink_on(face))
        } else if s.ml_clear && !explicit_gradient {
            let face=if selected {t.note_sel_top} else {top};
            let border=if selected {t.note_sel_rim} else {rim};
            let b=nr.inset(1./ui.c.scale);
            ui.c.fill_cell(nr,if b.is_empty() {face} else {border});
            if !b.is_empty() {
                ui.c.fill_cell(b, face);
                if b.h >= 7. && b.w >= 5. {
                    ui.c.fill_cell(Rect::new(b.x, b.y, b.w, 1. / ui.c.scale), face.mix(t.text, 0.24));
                }
            }
            (b,border,lk::ink_on(face))
        } else if s.ml_smooth && !explicit_gradient {
            let face = top.mix(bottom, 0.3);
            let edge = 1. / ui.c.scale;
            let border = if selected { t.text } else { rim };
            let radius = 2.0_f32.min(nr.w * 0.5).min(nr.h * 0.5);
            ui.c.fill_rrect_matched(nr, radius, border);
            let body = nr.inset(edge);
            if body.w > 0. && body.h > 0. {
                ui.c.fill_rrect_matched(body, (radius - edge).max(0.), face);
            }
            (body, border, lk::ink_on(face))
        } else if polished && !explicit_gradient {
            let face = top.mix(bottom, 0.45);
            let face = if selected { crate::clean_preview::selection_face(t.accent, face) } else { face };
            let rim = face.shade(-0.20);
            (preview_box(ui, nr, rim, face), rim, lk::ink_on(face))
        } else {
            (Rect::new(nr.x + 1.0, nr.y + 1.0, (nr.w - 2.0).max(1.0), nr.h - 2.0), rim, text)
        };
        if explicit_gradient || (!polished && !s.ml_smooth && !s.ml_clear && !s.fl_aero && !s.studio) {
            if lemon {
                // Rounded-square notes: rim, then the body as a soft top-light gradient.
                let rad = 3.5f32.min(nr.w / 2.0).min(nr.h / 2.0);
                ui.c.fill_rrect(nr, rad, rim);
                ui.c.fill_rect_gradient(body, top, bottom, (rad - 1.0).max(0.0));
            } else {
                ui.c.fill_rrect(nr, 2.0, rim);
                ui.c.fill_rect_gradient(body, top, bottom, 1.0);
                if nr.w > 6.0 {
                    let hi = top.mix(bottom, 0.45);
                    ui.c.fill_rect(Rect::new(body.x, body.y + 1.0, 1.0, body.h - 2.0), hi);
                    ui.c.fill_rect(Rect::new(body.right() - 1.0, body.y + 1.0, 1.0, body.h - 2.0), hi);
                }
            }
        }
        if let Some((ink,value)) = crate::synthwave::note(s,i) {
            crate::synthwave::light_face(ui.c,body,ink,value);
        }
        // A repeating note shows a tick at every repeat interval inside its body (spec §7a).
        if let Some(iv) = n.repeat_ticks(s.project.ppq) {
            let end = n.position + piano::shown_len(s, n);
            let mut at = n.position + iv;
            let px = g.x_of((n.position + iv) as f32) - g.x_of(n.position as f32);
            while at < end && px >= 2.0 {
                let x = g.x_of(at as f32).floor();
                if x >= l.grid.x && x < l.grid.right() {
                    ui.c.fill_rect(Rect::new(x, body.y, 1.0, body.h), rim);
                }
                at += iv;
            }
        }
        // A slide note shows a small filled triangle at its right end, a note with its own portamento switch a small
        // curved stroke (spec: ui/settings-choices.md "Input: Click-and-hold and both mouse buttons (2026-10-16)";
        // flp/events/patterns.md "Note flags"; audio/note-rules.md). The key name keeps clear of them.
        let mut room = nr.w;
        if (n.slide() || n.porta()) && body.w >= 8.0 && body.h >= 4.0 {
            let h = (body.h - 4.0).clamp(3.0, 9.0);
            let w = (h * 0.7).min(body.w / 2.0 - 1.0);
            let (mut x1, cy) = (body.right() - 2.0, body.y + body.h / 2.0);
            if n.slide() {
                ui.c.fill_polygon(&[(x1 - w, cy - h / 2.0), (x1, cy), (x1 - w, cy + h / 2.0)], text);
                room = x1 - w - 2.0 - nr.x;
                x1 -= w + 2.0;
            }
            if n.porta() && x1 - w > body.x {
                // A quarter of an ellipse rising from the lower left to the upper right.
                let pts: Vec<(f32, f32)> = (0..=8)
                    .map(|k| {
                        let a = k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                        (x1 - w * a.cos(), cy + h / 2.0 - h * a.sin())
                    })
                    .collect();
                ui.c.polyline(&pts, 1.5, text);
                room = x1 - w - 2.0 - nr.x;
            }
        }
        if pitch_labels && room > 12.0 && g.row >= 13.0 {
            let label = key_name(i32::from(n.key));
            let w = ui.c.text_width(label_font, &label);
            let shown = if w <= room - 5.0 { label } else { format!("{}..", &label[..1]) };
            let y = if polished { body.cy() - ui.c.line_height(label_font) / 2.0 }
                else if s.studio { body.cy() - ui.c.line_height(label_font) / 2.0 - 1.5 } else { nr.y + 2.0 };
            ui.c.text_clip(label_font, nr.x + if lemon || polished { 4.0 } else { 3.0 }, y, room - 4.0, text, &shown);
        }
        if group_hl.contains(&i) {
            let rad = if lemon { 3.5f32.min(nr.w / 2.0).min(nr.h / 2.0) } else { 2.0 };
            ui.c.stroke_rrect(nr.inset(0.5), rad, 1.5, ui.t.h(0x4fd6ff));
        }
    }
    // Notes still held while recording, growing to the playhead (spec: ui/recording.md §2 "Shown while held").
    let pending = if f.playing && !f.paused { crate::record::held_notes(s, f.tick) } else { Vec::new() };
    for note in pending {
        if Some(note.channel) != ch && !ghosts { continue; }
        let Some(nr) = g.note_rect(&note).filter(|r| !r.intersect(&l.grid).is_empty()) else { continue };
        if Some(note.channel) != ch {
            ui.c.stroke_rrect(nr.inset(1.5), 2., 1., t.text_dim.with_alpha(140));
            continue;
        }
        let edges = crate::piano_note_mode::gradient_overrides(ui.regular_palette, note.group);
        let (top, bottom, rim, text) = note_colors(t, &note, false, polished, harmony_pane.is_some(), s.ml_smooth, part_colors.get(&note.channel).copied(), own, edges);
        let face = top.mix(bottom, 0.4);
        let body = preview_box(ui, nr, rim, face);
        ui.c.stroke_rrect(nr.inset(0.5), 2., 1., t.accent.with_alpha(160));
        if pitch_labels && nr.w > 24. && g.row >= 13. {
            let label_y = body.cy() - ui.c.line_height(label_font) / 2.;
            ui.c.text_clip(label_font, body.x + 3., label_y,
                (body.w - 6.).max(0.), text, &key_name(i32::from(note.key)));
        }
    }
    if pitch_draw { crate::piano_pitch::paint_readout(ui,s,&g); }
    if harmony_pane.is_some() {
        crate::harmony::paint_ghosts(ui, s, &g);
    }
    crate::harmony::typed::paint(ui, s, &g);
    // Tool overlays (§9): marquee and zoom box (orange, rounded), slice and scrub lines.
    match s.piano.overlay {
        Some(Overlay::Marquee(m) | Overlay::ZoomBox(m)) => {
            let (fill, edge) = if matches!(s.piano.overlay, Some(Overlay::Marquee(_))) {
                detail.selection_colors(t, t.pill, t.pill, 48)
            } else { (t.pill.with_alpha(48), t.pill) };
            ui.c.fill_rrect(m, 4.0, fill);
            ui.c.stroke_rrect(m.inset(0.5), 4.0, 1.5, edge);
        }
        Some(Overlay::Slice(tick)) => {
            let x = g.x_of(tick as f32).round();
            ui.c.fill_rect(Rect::new(x - 1.0, l.grid.y, 2.0, l.grid.h), t.pill);
        }
        Some(Overlay::Scrub(tick)) => {
            let x = g.x_of(tick).round();
            ui.c.fill_rect(Rect::new(x, l.grid.y, 1.0, l.grid.h), ui.t.tx(0xffffff).with_alpha(200));
        }
        None => {}
    }
    // Playhead: the pattern's own in pattern mode; in song mode where the song is in this pattern, while a clip of
    // it plays there.
    if s.studio {
        if let Some(x) = head.or_else(|| (!f.playing).then(|| rest_x(s, &g))) { studio::playhead(ui, x, l.grid); }
    } else if let Some(x) = head {
        let (color, width) = detail.head(t, true, 1.5);
        ui.c.fill_rect(Rect::new(x, l.grid.y, width, l.grid.h), color);
    } else if !f.playing {
        let x = rest_x(s, &g).round();
        // Keep the ruler's start triangle at the edge without drawing a second border in the grid.
        if !polished || x - 1.0 > l.grid.x {
            ui.c.fill_rect(Rect::new(x - 1.0, l.grid.y, 3.0, l.grid.h), ui.t.s(0x38373b));
            ui.c.fill_rect(Rect::new(x, l.grid.y, 1.0, l.grid.h), ui.t.s(0x53585c));
        }
    }
    if harmony_pane.is_some() {
        let ink = if s.studio {
            channel.and_then(|c| crate::views::rack::studio::row_color(s, c)).unwrap_or(t.text_dim)
        } else if t.appearance.note_groups & 1 == 0 { crate::harmony::WORKSPACE_NOTE }
            else { crate::piano_note_mode::color(t, 0) };
        crate::harmony::paint_legend(ui, l.grid, ink);
    }
    ui.c.pop_clip();

    if s.studio {
        super::piano_scrollbar(ui, l.vscroll, true, s.piano.scroll_y, l.grid.h, g.keys.len() as f32 * g.row, false);
        velocity_panel(ui, s, &l, &g, notes, ch, &sel, ghosts, harmony_pane.is_some());
        if let Some(pane) = harmony_pane { crate::harmony::paint(ui, s, pane); }
        if !docked { resize_zones(ui, s, Win::PianoRoll, outer); }
        return;
    }
    // Vertical scroll bar: arrow buttons at its ends; small scroll bars have none and run along the grid.
    let rail = Rect::new(l.vscroll.x, l.ruler.y, l.vscroll.w, l.grid.bottom() - l.ruler.y);
    let inset = if polished { 0.0 } else { 1.0 };
    if polished { ui.c.fill_cell(rail, t.scrollbar); } else { ui.c.fill_rect(rail, t.scrollbar); }
    let track = if super::small_scrollbars() {
        Rect::new(l.vscroll.x + inset, l.grid.y, l.vscroll.w - 2.0 * inset, l.grid.h)
    } else {
        let up = Rect::new(l.vscroll.x, l.grid.y - 19.0, l.vscroll.w, 19.0);
        let down = Rect::new(l.vscroll.x, l.grid.bottom() - 19.0, l.vscroll.w, 19.0);
        arrow_button(ui, up, 2, Scroll::PianoY, polished);
        arrow_button(ui, down, 3, Scroll::PianoY, polished);
        Rect::new(l.vscroll.x + inset, up.bottom(), l.vscroll.w - 2.0 * inset, (down.y - up.bottom()).max(0.0))
    };
    super::piano_scrollbar(ui, track, true, s.piano.scroll_y, l.grid.h, g.keys.len() as f32 * g.row, polished);
    if crate::workspace_visibility::shown("visible_piano-row-zoom") {
        let height = if polished { l.overview.h } else { 21. };
        let zoom = Rect::new(l.vscroll.x, l.vscroll.y, l.vscroll.w, height);
        let hot = ui.hit(zoom, Action::PianoVerticalZoom, "Vertical zoom: drag up/down or use the wheel. Right-click resets");
        if polished {
            ui.c.fill_cell(zoom, if hot { t.button_hi } else { t.button });
            overview_seam(ui, zoom, false);
        } else {
            ui.c.fill_rrect(zoom.inset(1.0), 3.0, if hot { t.button_hi } else { t.button });
        }
        let ink = if hot { t.accent } else { t.text_dim };
        let (x, y) = (zoom.cx(), zoom.cy());
        let mark = (zoom.h / 18.0).min(1.0);
        ui.c.line(x - 3., y, x + 3., y, 1., ink);
        ui.c.polyline(&[(x - 2.5, y - 4. * mark), (x, y - 6.5 * mark), (x + 2.5, y - 4. * mark)], 1., ink);
        ui.c.polyline(&[(x - 2.5, y + 4. * mark), (x, y + 6.5 * mark), (x + 2.5, y + 4. * mark)], 1., ink);
    }

    if polished {
        let scale = ui.c.scale;
        let edge = 1.0 / scale;
        let snap = |p: f32| (p * scale).round() / scale;
        let top = snap(l.overview.y);
        let left = snap(l.grid.x);
        ui.c.fill_cell(Rect::new(left - edge, top, edge, snap(l.grid.y) - top), t.splitter_dark);
        // Without a floating frame, the last column of the rail supplies the outside rule.
        if r.right() == outer.right() {
            let right = snap(l.vscroll.right());
            ui.c.fill_cell(Rect::new(right - edge, top, edge, snap(l.grid.bottom()) - top), t.splitter_dark);
        }
    }

    velocity_panel(ui, s, &l, &g, notes, ch, &sel, ghosts, harmony_pane.is_some());
    if let Some(pane) = harmony_pane {
        crate::harmony::paint(ui, s, pane);
    }
    resize_zones(ui, s, Win::PianoRoll, outer);
}

/// Notes of one key at once (a copy laid on another, or two overlapping in part): each lies on the ones before it,
/// whose edges show as a stack above it over the time they share, a 2 px layer for each note under it, three at most.
/// The notes keep their places; only the layers tell that more lie there.
fn stack_edges(ui: &mut Ui, g: &Geom, grid: &Rect, notes: &[Note], ch: Option<u16>) {
    const LAYER: f32 = 2.0;
    const MOST: usize = 3;
    let t = ui.t;
    // This channel's notes in view, by key, in painting order.
    let mut keys: std::collections::BTreeMap<u16, Vec<Rect>> = std::collections::BTreeMap::new();
    for n in notes.iter().filter(|n| Some(n.channel) == ch) {
        if let Some(r) = g.note_rect(n).filter(|r| r.right() > grid.x && r.x < grid.right()) {
            keys.entry(n.key).or_default().push(r);
        }
    }
    for rects in keys.values().filter(|v| v.len() > 1) {
        for (a, r) in rects.iter().enumerate() {
            let mut layer = 0;
            for under in rects[..a].iter().rev() {
                let (x0, x1) = (r.x.max(under.x) + 1.0, r.right().min(under.right()) - 1.0);
                if x1 - x0 < 1.0 {
                    continue;
                }
                layer += 1;
                let y = r.y - LAYER * layer as f32;
                ui.c.fill_rect(Rect::new(x0, y, x1 - x0, 1.0), t.note_rim);
                ui.c.fill_rect(Rect::new(x0, y + 1.0, x1 - x0, LAYER - 1.0), t.note_bottom);
                if layer == MOST {
                    break;
                }
            }
        }
    }
}

/// The Studio skin draws a pattern's notes in the colour that the pattern has in the Playlist. None without one.
fn own_colour(ui: &Ui, s: &State) -> Option<Color> {
    pattern_colour(super::lemon(ui), s)
}

fn pattern_colour(lemon: bool, s: &State) -> Option<Color> {
    if !lemon || s.vintage_2005 || crate::high_visibility::on() {
        return None;
    }
    let number = s.pattern.max(1);
    let assigned = s.project.pattern(number).and_then(|p| p.color).map(super::rgb);
    if s.studio {
        return Some(super::playlist::studio_region_color(os_model::ClipSource::Pattern(number), assigned));
    }
    assigned
}

/// Scroll arrow button (§1a): raised face with a 1 px dark rim and a chevron pointing `dir`
/// (0 left, 1 right, 2 up, 3 down); a click steps `target` that way.
fn arrow_button(ui: &mut Ui, b: Rect, dir: u8, target: Scroll, polished: bool) {
    use os_ui::kit::{self, Dir};
    let (d, step) = match dir {
        0 => (Dir::Left, -1),
        1 => (Dir::Right, 1),
        2 => (Dir::Up, -1),
        _ => (Dir::Down, 1),
    };
    let act = Action::ScrollStep(target, step);
    let hov = ui.hit(b, act.clone(), "Scroll");
    let st = kit::State::new(hov, ui.down(b, &act), false);
    if polished {
        let t = ui.t;
        let fill = if st.pressed || hov { t.button_hi } else { t.mixer_strip };
        ui.c.fill_cell(b, fill);
        if matches!(target, Scroll::PianoX) {
            overview_seam(ui, b, true);
        } else {
            overview_seam(ui, b, false);
        }
        kit::chevron(ui.c, b.cx(), b.cy(), 4.0, d, if hov { t.text } else { t.text_dim });
    } else {
        kit::scroll_arrow_button(ui.c, ui.t, b, d, st);
    }
}

/// Shared bottom and optional right seam for adjacent overview controls.
fn overview_seam(ui: &mut Ui, rect: Rect, right_rule: bool) {
    let k = ui.c.scale;
    let bottom = (rect.bottom() * k).round();
    let ink = ui.t.splitter_dark;
    ui.c.fill_cell(Rect::new(rect.x, (bottom - 1.0) / k, rect.w, 1.0 / k), ink);
    if right_rule {
        let right = (rect.right() * k).round();
        ui.c.fill_cell(Rect::new((right - 1.0) / k, rect.y, 1.0 / k, rect.h), ink);
    }
}

/// The corner button opens the same working options menu as the title triangle.
fn corner_button(ui: &mut Ui, b: Rect) {
    use os_ui::kit;
    let language = crate::prefs::language::Language::current();
    ui.hit(b, Action::PianoOptions, language.text("Piano roll options"));
    kit::flat_button(ui.c, ui.t, b, kit::State::NORMAL);
    let (cx, cy) = ((b.x + b.w / 2.0).round(), (b.y + b.h / 2.0).round());
    ui.c.fill_rect(Rect::new(cx - 2.0, cy - 2.0, 3.0, 3.0), ui.t.s(0x000000));
}

/// Draw the target channel and, if the module has room, its mute and solo buttons.
fn target_controls(ui: &mut Ui, s: &State, r: Rect, gap: f32, name: &str) {
    use crate::piano_tools::NCmd;
    let t = ui.t;
    let channel = s.project.channels.get(s.selected_channel);
    let mut x = r.x;
    let right = r.right();
    if right - x >= 2.0 * (20.0 + gap) + 22.0 {
        for (label, cmd, on, verb) in [
            ("M", NCmd::ChannelMute, channel.is_some_and(|c| !c.enabled), "Mute"),
            ("S", NCmd::ChannelSolo, crate::rack::solo_active(s, s.selected_channel), "Solo"),
        ] {
            let button = Rect::new(x, r.y, 20.0, 18.0);
            let hover = ui.hit(button, Action::PianoCommand(cmd), format!("{verb} channel: {name}"));
            let face = if on { t.accent } else if hover { t.button_hi } else { t.sunken };
            if s.graphite { os_ui::kit::bordered(ui.c, button, 0., t.splitter_dark, face); }
            else { ui.c.fill_rrect(button, 3.0, face); }
            ui.c.text_center(Font::new(10), button, if on { t.sunken } else { t.text }, label);
            x += 20.0 + gap;
        }
    }
    let font = super::standard::title(t, Font::new(12));
    let width = (ui.c.text_width(font, name) + 22.0).min(right - x);
    if width >= 22.0 {
        let compact = width < 50.0;
        let button = Rect::new(x, r.y, if compact { 22.0 } else { width }, 18.0);
        let hover = ui.hit(button, Action::PianoTarget, "Target channel (wheel: channels with notes; right-click: settings)");
        if !compact {
            let custom = t.appearance.custom.title_size.is_some();
            let y = if custom { button.cy() - ui.c.line_height(font) * 0.5 } else { button.y + 1. };
            if custom { ui.c.push_clip(r); }
            ui.c.text_clip(font, button.x + 4.0, y, button.w - 18.0,
                if hover { t.accent } else { t.text }, name);
            if custom { ui.c.pop_clip(); }
        }
        let arrow = if compact { button.cx() } else { button.right() - 7.0 };
        os_ui::kit::triangle(ui.c, arrow, button.cy(), 3.0, os_ui::kit::Dir::Down, if hover { t.accent } else { t.text_dim });
    }
}

/// Returns whether the key and scale selectors fit in the title row.
fn toolbar(ui: &mut Ui, s: &State, r: Rect) -> bool {
    use crate::editor_toolbar::{self as toolbar, Kind, Module};
    use crate::harmony::HCmd;
    use crate::piano_pitch::{Command, Hit};
    use crate::piano_tools::NCmd;
    use crate::playlist::Snap;
    use crate::snap::EditorSnap;
    use crate::workspace_visibility::shown;

    let t = ui.t;
    let kind = Kind::Piano;
    let language = crate::prefs::language::Language::current();
    let polished = crate::clean_preview::design(s).is_some();
    let y = r.y + if polished { (crate::app::TITLE_H - 18.0) / 2.0 } else { 2.0 };
    let lead=if s.ml_smooth && r.w>540. {85.}else{0.};
    if lead>0. {
        icons::draw(ui.c,Icon::PianoRoll,Rect::new(r.x+7.,r.y+5.,13.,13.),t.text_dim);
        let label = language.text("Piano Roll");
        let font = ui.c.fit_font(Font::new(12).bold(), label, lead - 29.0);
        ui.c.text_clip(font, r.x + 25.0, r.y + 3.0, lead - 29.0, t.text, label);
        ui.c.fill_cell(Rect::new(r.x+lead-2.,r.y+4.,1.,15.),t.window_border);
    }
    let bounds = Rect::new(r.x + 3.0 + lead, y, (r.w - TITLE_BUTTON_SPACE - 4.0 - lead).max(0.0), 18.0);
    let pitch = Action::PitchDraw(Hit::Command(Command::Toggle));
    let points = Action::PitchDraw(Hit::Command(Command::OpenPoints));
    let items = [
        (Module::Menu, Icon::ArrowRight, "Piano roll options", Action::PianoOptions, true),
        (Module::Menu, Icon::MidiControl, "Piano roll tools: quantize, chop, glue, strum, arpeggiate, randomize...", Action::PianoToolsMenu, shown("visible_piano-tools")),
        (Module::Menu, Icon::Undo, "Undo (Ctrl+Z)", Action::PianoUndo, shown("visible_piano-undo")),
        (Module::Scale, Icon::Note, "Key and scale: drawing and keyboard snapping", Action::Harmony(HCmd::Menu(10)), true),
        (Module::Chords, Icon::Blend, "Chord workspace (Alt+P)", Action::Harmony(HCmd::Open), shown("visible_piano-chords")),
        (Module::Chords, Icon::TypingKeyboard, "Type chords", Action::Harmony(HCmd::TypeChords), shown(crate::harmony::typed::VISIBILITY)),
        (Module::EditTools, Icon::Pencil, "Draw (P)", Action::PianoTool(Tool::Draw), true),
        (Module::EditTools, Icon::Brush, "Paint (B): drag to paint notes along the row", Action::PianoTool(Tool::Paint), true),
        (Module::EditTools, Icon::Slice, if crate::workspace_visibility::shown(piano::SLICE_REMOVE_SHORTER) && !s.studio {
            "Slice (C): drag to cut, right-click a note to remove its shorter side"
        } else {
            "Slice (C): drag a line to cut notes"
        }, Action::PianoTool(Tool::Slice), true),
        (Module::EditTools, Icon::Delete, "Delete (D): click or swipe to delete notes", Action::PianoTool(Tool::Delete), true),
        (Module::EditTools, Icon::Envelope, "Pitch Draw · edit pitch on individual notes", pitch.clone(), shown(crate::piano_pitch::VISIBILITY)),
        (Module::EditTools, Icon::StepEdit, "Pitch Points · shape one note with pitch control points", points.clone(), shown(crate::piano_pitch::POINTS_VISIBILITY)),
        (Module::EditTools, Icon::Select, "Select (E): drag a box to select notes, Ctrl adds", Action::PianoTool(Tool::Select), true),
        (Module::EditTools, Icon::StretchBand, "Stretch toggle: drag note ends to scale selected timing and lengths; drag note bodies to move; right-click empty grid to turn off", Action::PianoTool(Tool::Stretch), true),
        (Module::Audition, Icon::Mute, "Mute (T): click or swipe to mute / unmute notes", Action::PianoTool(Tool::Mute), true),
        (Module::Audition, Icon::Speaker, "Playback (Y): drag to hear the notes under the line", Action::PianoTool(Tool::Playback), true),
        (Module::Zoom, Icon::Zoom, "Zoom (Z): drag a box to zoom, right-click zooms out / back", Action::PianoTool(Tool::Zoom), true),
        (Module::PlacePattern, Icon::Playlist, "Place Pattern to Playlist (Ctrl+Shift+Enter)", Action::PianoCommand(NCmd::PlacePattern), shown("visible_piano-place-pattern")),
    ];
    let base_width = |module, button, snap, gap, group_gap| match module {
        Module::Snap => snap,
        Module::Target => 22.0,
        _ => {
            let count = items.iter().filter(|item| item.0 == module && item.4).count();
            let split = if module == Module::EditTools { group_gap - gap } else { 0.0 };
            button * count as f32 + gap * count.saturating_sub(1) as f32 + split
        }
    };
    let snap_font = Font::new(11);
    let snap_label = language.text(s.piano.snap.label());
    // Reserve room for every setting so scrolling the snap selector keeps its hit target in place.
    let snap_text_width = Snap::MENU.into_iter().map(Snap::label)
        .chain([EditorSnap::Main.label(), EditorSnap::Events.label(), EditorSnap::Markers.label(), "Custom", s.piano.snap.label()])
        .map(|label| ui.c.text_width(snap_font, language.text(label)))
        .fold(0.0, f32::max).ceil() + 2.0;
    let has_magnet = ui.c.icon_pack() != 0;
    let arrow_space = 9.0;
    let plain_inset = 2.0;
    let full_inset = if has_magnet { 15.0 } else { plain_inset };
    let full_snap = (snap_text_width + full_inset + arrow_space).max(61.0);
    let compact_snap = (snap_text_width + plain_inset + arrow_space).max(45.0);
    let capacity = toolbar::capacity(s, kind, bounds);
    let compact = toolbar::row_width(s, kind, 12.0, |m| base_width(m, 19.0, full_snap, 5.0, 12.0)) > capacity;
    let (button, snap, gap, group_gap) = if compact { (15.0, compact_snap, 3.0, 8.0) } else { (19.0, full_snap, 5.0, 12.0) };
    let base = |m| base_width(m, button, snap, gap, group_gap);
    let room = (capacity - toolbar::row_width(s, kind, group_gap, base)).max(0.0);
    let harmony = if room >= 196.0 + gap + 48.0 { 196.0 }
        else if room >= 132.0 + gap + 48.0 { 132.0 }
        else { 0.0 };
    let scale_extra = if harmony > 0.0 { harmony + gap } else { 0.0 };
    let channel = s.project.channels.get(s.selected_channel).and_then(|c| c.name.as_deref()).unwrap_or("(none)");
    let title = language.text("Piano roll");
    let name = format!("{title}: {channel}");
    let target_extra = (room - scale_extra).min(ui.c.text_width(super::standard::title(t, Font::new(12)), &name) + 2.0 * (20.0 + gap));
    let width = |module| base(module) + match module {
        Module::Scale => scale_extra,
        Module::Target => target_extra,
        _ => 0.0,
    };
    let pitch_on = crate::piano_pitch::shown(s);
    let mut harmony_in_title = false;
    toolbar::paint(ui, s, kind, bounds, group_gap, width, |ui, module, b| {
        if module == Module::Snap {
            let hover = ui.hit(b, Action::PianoSnapMenu, crate::piano_snap::hint(s));
            if polished {
                preview_box(ui, b, t.splitter_dark, if hover { t.button_hi } else { t.sunken });
            } else {
                super::sunken(ui, b, t.sunken);
            }
            if has_magnet && !compact { icons::draw(ui.c, Icon::Magnet, Rect::new(b.x+2.0,b.y+3.0,12.0,12.0), t.glyph); }
            let inset = if compact { plain_inset } else { full_inset };
            let label = Rect::new(b.x + inset, b.y, b.w - inset - arrow_space, b.h);
            ui.c.text_center(snap_font, label, t.text, snap_label);
            os_ui::kit::triangle(ui.c,b.right()-5.0,b.cy(),2.5,os_ui::kit::Dir::Down,t.text_dim);
            return;
        }
        if module == Module::Target {
            target_controls(ui, s, b, gap, &name);
            return;
        }
        let mut x = b.x;
        for (_, icon, hint, action, _) in items.iter().filter(|item| item.0 == module && item.4) {
            if *action == Action::PianoTool(Tool::Select) {
                x += group_gap - gap;
            }
            let hit = Rect::new(x, b.y, button, b.h);
            x = hit.right() + gap;
            let on = (*action == Action::Harmony(HCmd::TypeChords) && crate::harmony::typed::active(s))
                || (*action == pitch && pitch_on && !crate::piano_pitch::points_active(s))
                || (*action == points && crate::piano_pitch::points_active(s))
                || (!pitch_on && *action == Action::PianoTool(s.piano.tool))
                || (*action == Action::PianoTool(Tool::Stretch) && s.piano.stretch)
                || (*action == Action::Harmony(HCmd::Menu(10)) && (s.piano.harmony.edit_snap || s.piano.harmony.midi_snap || s.piano.harmony.typing_snap));
            let hover = ui.hit(hit, action.clone(), crate::playlist::studio_tool_labels(language.text(*hint), s.logic_keys()));
            let state = os_ui::kit::State::hover(hover).with_on(on);
            let danger = on && *action == Action::PianoTool(Tool::Delete);
            let ink = if danger {
                let fill = if hover { super::pane::DELETE_ACCENT.shade(0.08) } else { super::pane::DELETE_ACCENT };
                ui.c.fill_rrect(hit, 3.0, fill);
                os_theme::design::ink_on(fill)
            } else if polished {
                let fill = if on { t.accent } else if hover { t.button_hi } else { t.sunken };
                preview_box(ui, hit, t.splitter_dark, fill);
                if on { lk::ink_on_lit(t) } else { t.glyph }
            } else if os_ui::kit::custom_button_in(ui.c, t, hit, state, t.appearance.piano_buttons) {
                os_ui::kit::ink(t, state)
            } else if super::lemon(ui) {
                let face = hit.outset(1.0);
                if on {
                    lk::lit_in(ui.c, t, face, lk::r_btn(t), hover);
                } else if hover {
                    ui.c.fill_rrect(face, lk::r_btn(t), t.button_hi);
                }
                if on { lk::ink_on_lit(t) } else { t.glyph }
            } else if on {
                t.pill
            } else if hover {
                t.tx(0xffffff)
            } else {
                t.glyph
            };
            let glyph = if s.graphite { hit.inset(2.) } else { hit };
            icons::draw(ui.c, *icon, glyph, ink);
        }
        if module == Module::Scale && harmony > 0.0 {
            harmony_boxes(ui, s, x, b.y, harmony, b.h, gap);
            harmony_in_title = true;
        }
    });
    harmony_in_title
}

/// Where the play-start marker stands while nothing plays: the song's place in this pattern first.
fn rest_x(s: &State, g: &Geom) -> f32 {
    let tick = s.song_mode.then(|| piano::pattern_tick_in_song(s, f64::from(s.playlist.pos)))
        .flatten().unwrap_or(f64::from(s.piano.marker));
    g.x_of(tick as f32)
}

/// How many ticks the time scroll bar runs over.
fn time_span(s: &State, l: &Layout, g: &Geom) -> f32 {
    let view = l.grid.w / g.ppt;
    let len = if let Some(session)=s.piano.clip_session.as_ref().filter(|_|piano::active_clip(s).is_some()){
        (0..session.parts.len()).filter_map(|i|session.clip(s,i)).map(|c|c.end()).max().unwrap_or(0) as f32
    }else{piano::pattern_length(s,s.pattern) as f32};
    s.piano.bar_span.unwrap_or_else(||if crate::elastic_scroll::adaptive(Scroll::PianoX) {len.max(view)} else {(len.max(view) + view / 2.0).max(g.scroll_x + view)})
}

fn overview(ui: &mut Ui, s: &State, l: &Layout, g: &Geom, notes: &[Note], ch: Option<u16>) {
    let t = ui.t;
    let o = l.overview;
    // Leave half a screen of edit space after the content. A view placed further out by a
    // zoom or seek may still be shown, without adding more scroll range every time it moves.
    let span = time_span(s, l, g);
    // Scroll arrows at both ends (§1a); the bar runs between them (small scroll bars: no arrows).
    let polished = crate::clean_preview::design(s).is_some();
    let arrow = if super::small_scrollbars() { 0.0 } else { 19.0 };
    if arrow > 0.0 {
        arrow_button(ui, Rect::new(o.x, o.y, arrow, o.h), 0, Scroll::PianoX, polished);
        let x = l.grid.right() - arrow;
        let right = if polished { l.vscroll.x } else { l.grid.right() };
        arrow_button(ui, Rect::new(x, o.y, right - x, o.h), 1, Scroll::PianoX, polished);
    }
    if !polished || !crate::workspace_visibility::shown("visible_piano-row-zoom") {
        corner_button(ui, Rect::new(l.vscroll.x, o.y, l.vscroll.w, o.h));
    }
    let right = if polished && arrow == 0.0 { l.vscroll.x } else { l.grid.right() - arrow };
    let track = Rect::new(o.x + arrow, o.y, (right - o.x - arrow).max(0.0), o.h);
    super::piano_scrollbar(ui, track, false, g.scroll_x * g.ppt, l.grid.w, span * g.ppt, polished);
    if polished {
        overview_seam(ui, track, true);
    }
    // Mini-map: one dash per note of the channel.
    if !crate::workspace_visibility::shown("visible_piano-map") || !crate::piano_tools::view_on("piano_mini_preview", true) {
        return;
    }
    let dash = own_colour(ui, s).unwrap_or(t.note_top.mix(t.note_bottom, 0.5)).mix(t.text, 0.25);
    let channel_notes = notes.iter().filter(|n| Some(n.channel) == ch);
    let (low, high) = channel_notes.clone().fold((u16::MAX, 0), |(lo, hi), n| (lo.min(n.key), hi.max(n.key)));
    let center = (f32::from(low) + f32::from(high)) / 2.0;
    let pitch_span = f32::from(high.saturating_sub(low)).max(1.0);
    let clip = piano::active_clip(s);
    ui.c.push_clip(Rect::new(track.x,track.y+1.,track.w,(track.h-2.).max(0.)));
    for n in channel_notes {
        let position = clip.clone().map_or(f64::from(n.position), |c| {
            f64::from(c.position) + (f64::from(n.position) - crate::playlist::window(s, &c).0) / c.pattern_rate()
        });
        let x = track.x + position as f32 / span * track.w;
        let length = clip.clone().map_or(piano::shown_len(s, n) as f64, |c| piano::shown_len(s, n) as f64 / c.pattern_rate());
        let w = (length as f32 / span * track.w).max(2.0);
        let h = if o.h >= 18.0 { 3.0 } else { 2.0 };
        let y = o.cy() - h / 2.0 - (f32::from(n.key) - center) / pitch_span * (o.h - h - 4.0);
        ui.c.fill_rect(Rect::new(x, y.round(), w, h), dash);
    }
    ui.c.pop_clip();
}

fn ruler(ui: &mut Ui, l: &Layout, g: &Geom, range: Option<(f32, f32)>, marker: u32, markers: &[os_model::TimeMarker], polished: bool) {
    let t = ui.t;
    ui.hit(Rect::new(l.grid.x, l.ruler.y, l.grid.w, l.ruler.h), Action::PianoRuler, "Play start · Ctrl-drag, right-drag or double-click and drag to select time · Shift-drag to move the range");
    // The content keeps to the bottom 19 px; small scroll bars make the ruler taller, the extra band plain.
    let rr = Rect::new(l.ruler.x, l.ruler.bottom() - 19.0, l.ruler.w, 19.0);
    if polished {
        let edge = 1.0 / ui.c.scale;
        ui.c.fill_cell(l.ruler, t.ruler);
        ui.c.fill_cell(Rect::new(rr.x, rr.bottom() - edge, rr.w, edge), t.splitter_dark);
    } else {
        ui.c.fill_rect(Rect::new(l.ruler.x, l.ruler.y, l.ruler.w, l.ruler.h - 19.0), t.ruler);
        ui.c.fill_rect(Rect::new(rr.x, rr.y, rr.w, 17.0), t.ruler);
        ui.c.fill_rect(Rect::new(rr.x, rr.y + 17.0, rr.w, 1.0), ui.t.s(0x16191c));
        ui.c.fill_rect(Rect::new(rr.x, rr.y + 18.0, rr.w, 1.0), ui.t.s(0x090c0f));
    }
    ui.c.push_clip(Rect::new(l.grid.x, rr.y, l.grid.w, rr.h));
    // Time selection: red band (§10, colours sampled from FL).
    if let Some((x0, x1)) = range {
        let b = Rect::span(x0, x1, rr.y + 1.0, rr.y + 19.0);
        ui.c.fill_rect_gradient(b, Color::rgb(0x9c5353), Color::rgb(0x944a4b), 0.0);
        ui.c.fill_rect(Rect::new(b.x, b.y, b.w, 1.0), Color::rgb(0xbf7576));
        ui.c.fill_rect(Rect::new(b.x, b.bottom() - 2.0, b.w, 1.0), Color::rgb(0x9f5556));
        ui.c.fill_rect(Rect::new(b.x, b.bottom() - 1.0, b.w, 1.0), Color::rgb(0xb06667));
    }
    // Bar numbers on the pattern's own bars (its time-signature markers, spec: ui/pattern-time-signature.md §2).
    let bar_px = g.ppt * g.bar as f32;
    let step = if bar_px < 30.0 { 4 } else if bar_px < 60.0 { 2 } else { 1 };
    for (tick, n) in g.bar_lines(g.scroll_x + l.grid.w / g.ppt) {
        let x = g.x_of(tick as f32);
        if (n - 1) % step != 0 || x < l.grid.x - 40.0 {
            continue;
        }
        ui.c.text(Font::new(13), x + 2.0, rr.y + 1.0, t.text_dim, &format!("{n}"));
    }
    // Time markers (§10a): a flag line and the name, drawn like the playlist's marker tabs.
    for (i, marker) in markers.iter().enumerate() {
        let name = super::playlist::marker_label(marker);
        let x = g.x_of(marker.position as f32).round();
        if x < l.grid.x - 200.0 || x > l.grid.right() {
            continue;
        }
        let w = ui.c.text_width(Font::new(12), &name) + 8.0;
        let tab = Rect::new(x, rr.y + 1.0, w, 15.0);
        let hit = tab.intersect(&Rect::new(l.grid.x, rr.y, l.grid.w, rr.h));
        if !hit.is_empty() { ui.hit(hit, Action::PianoMarker(i), "Right-click for marker options"); }
        ui.c.fill_rect(tab, t.window_title);
        ui.c.fill_rect(Rect::new(x, rr.y + 1.0, 1.0, rr.h - 1.0), t.text);
        ui.c.text(Font::new(12), x + 4.0, rr.y + 2.0, t.text, &name);
    }
    // Play-start marker: an orange downward triangle (§10, colours sampled from FL).
    play_start_marker(ui,g.x_of(marker as f32),rr.y);
    ui.c.pop_clip();
}

fn warp_lane(ui: &mut Ui, l: &Layout, g: &Geom, pins: &[u32], preview: Option<crate::piano_warp::Shape>) {
    let t = ui.t;
    let label = Rect::new(l.keys.x, l.warp.y, l.keys.w + 2.0, l.warp.h);
    ui.c.fill_rect(label, t.window_title);
    let hover = ui.hit(label, Action::PianoCommand(crate::piano_tools::NCmd::MidiWarp), "Hide MIDI warp markers");
    ui.c.text_clip(Font::new(11), label.x + 5.0, label.y + 2.0, label.w - 8.0,
        if hover { t.text } else { t.text_dim }, "MIDI Warp");

    let r = l.warp;
    ui.c.fill_rect(r, t.ruler);
    ui.c.fill_rect(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), t.splitter_dark);
    ui.hit(r, Action::PianoWarpLane, "Add a MIDI warp marker. Place a marker on either side of the one you want to drag.");
    let ink = os_theme::fl::readable(t.accent, t.ruler, 0.55);
    let x_of = |index: usize| {
        let tick = preview.filter(|shape| shape.index == index).map_or(pins[index], |shape| shape.to);
        g.x_of(tick as f32)
    };
    ui.c.push_clip(r);
    for index in 0..pins.len() {
        let x = x_of(index);
        if x < r.x - 5.0 || x > r.right() + 5.0 { continue; }
        // Split tightly spaced handles at the midpoint so the closest marker receives the press.
        let left = if index > 0 { (x - 5.0).max((x_of(index - 1) + x) * 0.5) } else { x - 5.0 };
        let right = if index + 1 < pins.len() { (x + 5.0).min((x_of(index + 1) + x) * 0.5) } else { x + 5.0 };
        let hit = Rect::new(left, r.y, right - left, r.h).intersect(&r);
        let fixed = index == 0 || index + 1 == pins.len();
        let hint = if fixed {
            "MIDI warp anchor. Right-click to remove."
        } else {
            "Drag MIDI warp marker. Alt bypasses snap. Right-click to remove."
        };
        let hot = !hit.is_empty() && ui.hit(hit, Action::PianoWarpPin(index), hint);
        let moving = preview.is_some_and(|shape| shape.index == index);
        let ink = if hot || moving { t.text } else { ink };
        let x = x.round();
        let y = r.cy() - 2.0;
        ui.c.fill_rect(Rect::new(x, y, 1.0, r.bottom() - y), ink);
        if fixed {
            ui.c.fill_rect(Rect::new(x - 3.0, y - 3.0, 7.0, 7.0), ink);
        } else {
            ui.c.fill_polygon(&[(x, y - 4.0), (x + 4.0, y), (x, y + 4.0), (x - 4.0, y)], ink);
        }
    }
    ui.c.pop_clip();
}

pub(super) fn play_start_marker(ui:&mut Ui,x:f32,y:f32){
    let mx = x.round() + 0.5;
    let tri = [(mx - 7.5, y + 2.0), (mx + 7.5, y + 2.0), (mx, y + 11.0)];
    ui.c.fill_polygon(&tri, ui.t.s(0x2f1818));
    let inner = [(mx - 5.5, y + 3.0), (mx + 5.5, y + 3.0), (mx, y + 9.5)];
    ui.c.fill_polygon(&inner, ui.t.h(0xdd9561));
    ui.c.fill_rect(Rect::new(mx - 5.0, y + 3.0, 10.0, 1.0), ui.t.h(0xffc08b));
}

fn keyboard_hint() -> &'static str {
    if crate::workspace_visibility::shown(crate::playlist_tools::RANGE_SELECTION_VISIBILITY) {
        "Keyboard. Ctrl/Cmd+Shift-drag selects notes across the chosen pitches."
    } else {
        "Keyboard"
    }
}

fn keyboard(ui: &mut Ui, l: &Layout, g: &Geom, lit: &[i32], polished: bool) {
    // AQUILA: the octave labels stay on C (its scale is ML Studio's harmony, not Lemon Studio's scale highlighting).
    let root: u8 = 0;
    if !crate::piano_tools::classic_keyboard_in(super::lemon(ui)) { keyboard_shaped(ui, l, g, lit, polished); return; }
    let k=l.keys;
    ui.hit(k,Action::PianoKeys,keyboard_hint());ui.c.push_clip(k);
    // Equal-width chromatic rows, including sharp labels, as in the classic piano roll.
    for &key in &g.keys {
        let r = Rect::new(k.x, g.y_of(key), k.w - if polished { 0.0 } else { 1.0 }, g.row);
        if r.bottom()<k.y || r.y>k.bottom(){continue;}
        let black=is_black(key);let pressed=lit.contains(&key);
        let (left,right)=if pressed {(ui.t.key_lit_left,ui.t.key_lit)}
            else if ui.t.style.graphite { let face = if black { ui.t.key_black } else { ui.t.key_white }; (face, face) }
            else if ui.t.style.vintage_2005 && black {(Color::rgb(0x454f55),Color::rgb(0x252e34))}
            else if ui.t.style.vintage_2005 {(Color::rgb(0xd0d6d5),Color::rgb(0x9ba8ac))}
            else if black {(Color::rgb(0x44494e),Color::rgb(0x60666c))}
            else {(Color::rgb(0xcbd0d5),Color::rgb(0xaeb5bc))};
        if polished {
            let face = if pressed { ui.t.key_lit } else { left };
            ui.c.fill_cell(r, face);
            let edge = 1.0 / ui.c.scale;
            ui.c.fill_cell(Rect::new(r.x, r.bottom() - edge, r.w, edge), face.shade(-0.19));
        } else {
            ui.c.fill_rect_gradient(r,left,right,0.);
        }
        if ui.t.style.vintage_2005 && g.row >= 8.0 {
            ui.c.fill_rect(Rect::new(r.x, r.y, r.w, 1.0), left.shade(0.12));
            ui.c.fill_rect(Rect::new(r.right() - 1.0, r.y + 1.0, 1.0, r.h - 2.0), right.shade(-0.24));
        }
        if !polished { ui.c.fill_rect(Rect::new(r.x,r.bottom()-1.,r.w,1.),Color::rgb(0x656b71)); }
        if g.row>=10. {
            let size = (g.row - 3.0).clamp(8.0, 12.0) as u16;
            let font = if ui.t.style.vintage_2005 { Font::vintage(size) } else { Font::new(size) };
            let text_y=r.cy()-ui.c.line_height(font)/2.;
            ui.c.text_right(font,r.right()-4.,text_y,if pressed||!black {Color::rgb(0x20252a)}else{Color::rgb(0xf4f5f6)},&key_name(key));
        }
    }
    ui.c.pop_clip();
    if !polished && !ui.t.style.studio() { ui.c.fill_rect(Rect::new(k.right(),k.y,1.,k.h),Color::rgb(0x131718)); }
}

fn keyboard_shaped(ui: &mut Ui, l: &Layout, g: &Geom, lit: &[i32], polished: bool) {
    // AQUILA: the octave labels stay on C (its scale is ML Studio's harmony, not Lemon Studio's scale highlighting).
    let root: u8 = 0;
    if g.keys.len() < (TOP_KEY+1) as usize {
        ui.c.push_clip(l.keys);
        for &key in &g.keys {
            let row=Rect::new(l.keys.x,g.y_of(key),l.keys.w,g.row-1.0);
            if row.bottom()<l.keys.y || row.y>l.keys.bottom(){continue;}
            let color=if lit.contains(&key){ui.t.key_lit}else if is_black(key){ui.t.key_black_left}else{ui.t.key_white_left};
            ui.c.fill_rect(row,color);
            if g.row>=10.0 {ui.c.text_right(Font::new(10),row.right()-4.0,row.y,ui.t.key_label,&key_name(key));}
        }
        ui.c.pop_clip();
        return;
    }

    let t = ui.t;
    let k = l.keys;
    let stretch = k.w / 71.0;
    ui.hit(k, Action::PianoKeys, keyboard_hint());
    ui.c.push_clip(k);
    // White keys: a stepped horizontal gradient (§4), with a dark right edge. Lemon: flat keys.
    let lemon = super::lemon(ui) || t.style.graphite;
    let bands = if lemon { 1 } else { 6 };
    for i in 0..bands {
        let x = k.x + (k.w - 1.0) * i as f32 / bands as f32;
        let w = (k.w - 1.0) / bands as f32 + 1.0;
        let c = if lemon { t.key_white } else { t.key_white_left.mix(t.key_white, i as f32 / (bands - 1) as f32) };
        ui.c.fill_rect(Rect::new(x, k.y, w, k.h), c);
    }
    if !polished {
        ui.c.fill_rect(Rect::new(k.right() - 1.0, k.y, 1.0, k.h), ui.t.s(0x7e8289));
    }
    let (lo, hi) = g.visible_keys();
    // Lit white keys: the row plus half of each neighbouring black row (the white-key shape).
    let (row, half) = (g.row, (g.row / 2.0).floor());
    for &key in lit.iter().filter(|&&key| !is_black(key) && (lo..=hi).contains(&key)) {
        let y = g.y_of(key);
        let top = if is_black(key + 1) { y - half } else { y };
        let bottom = if is_black(key - 1) { y + row - 1.0 + half } else { y + row - 1.0 };
        for i in 0..bands {
            let x = k.x + (k.w - 1.0) * i as f32 / bands as f32;
            let w = (k.w - 1.0) / bands as f32 + 1.0;
            let c = if lemon { t.key_lit } else { t.key_lit_left.mix(t.key_lit, i as f32 / (bands - 1) as f32) };
            ui.c.fill_rect(Rect::new(x, top, w, bottom - top), c);
        }
        if !polished {
            ui.c.fill_rect(Rect::new(k.right() - 1.0, top, 1.0, bottom - top), t.key_lit_edge);
        }
    }
    let sep = if lemon { t.key_white.mix(t.key_black, 0.34) } else { t.key_white_left.shade(-0.12) };
    if lemon {
        // The gap between two white keys runs on from the black key that parts them.
        for key in (lo - 1..=hi + 1).filter(|&key| is_black(key) && g.keys.contains(&key)) {
            let y = (g.y_of(key) + half).round();
            ui.c.fill_rect(Rect::new(k.x + 38.0 * stretch, y, k.w - 1.0 - 38.0 * stretch, 1.0), sep);
        }
    }
    for key in lo..=hi {
        if !g.keys.contains(&key) { continue; }
        let y = g.y_of(key);
        if (t.style.graphite || t.style.ml_smooth) && !is_black(key) {
            let boundary = y + row + if is_black(key - 1) { half } else { 0. };
            ui.c.fill_cell(Rect::new(k.x, boundary - 1., k.w - 1., 1.), sep);
        }
        match key.rem_euclid(12) {
            0 => {
                // C: darker key, extended half a row up on the right; octave label.
                if !lit.contains(&key) && lemon {
                    ui.c.fill_rect(Rect::new(k.x, y - half, k.w - 1.0, row - 1.0 + half), t.key_c);
                } else if !lit.contains(&key) {
                    let left = t.key_white_left.shade(-0.16);
                    ui.c.fill_rect_gradient(Rect::new(k.x, y, 45.0 * stretch, row - 1.0), left, left, 0.0);
                    ui.c.fill_rect(Rect::new(k.x + 45.0 * stretch, y - half, k.w - 46.0 * stretch, row - 1.0 + half), t.key_c);
                }
                if row >= 10.0 {
                    let font = if t.style.vintage_2005 { Font::vintage(11).bold() } else { Font::new(12) };
                    ui.c.text_right(font, k.right() - 4.0, y + 1.0 + (row - ROW) / 2.0, t.key_label, &key_name(key));
                }
                ui.c.fill_rect(Rect::new(k.x, y + row - 1.0, k.w - 1.0, 1.0), sep);
            }
            5 => ui.c.fill_rect(Rect::new(k.x, y + row - 1.0, k.w - 1.0, 1.0), sep),
            _ => {}
        }
        // A scale's root (not C) on a white key: the label on a band of the C key's colour over its right end.
        if root != 0 && row >= 10.0 && key.rem_euclid(12) == i32::from(root) && !is_black(key) {
            if !lit.contains(&key) {
                ui.c.fill_rect(Rect::new(k.x + 45.0, y, k.w - 46.0, row - 1.0), t.key_c);
            }
            ui.c.text_right(Font::new(12), k.right() - 4.0, y + 1.0 + (row - ROW) / 2.0, t.key_label, &key_name(key));
        }
    }
    for key in lo..=hi {
        if !g.keys.contains(&key) { continue; }
        if is_black(key) {
            let y = g.y_of(key);
            let (left, right) = if lit.contains(&key) { (t.key_black_lit_left, t.key_black_lit) } else { (t.key_black_left, t.key_black) };
            if t.style.ml_smooth {
                let cap = Rect::new(k.x - 3., y + 0.5, 44. * stretch + 3., (row - 1.).max(1.));
                ui.c.fill_rect_gradient(cap, right.shade(0.13), right, 2.);
                continue;
            }
            if t.style.vintage_2005 {
                let face = if lit.contains(&key) { right } else { Color::rgb(0x39454b) };
                crate::vintage::metal(ui.c, Rect::new(k.x, y, 46.0 * stretch, row), face);
                continue;
            }
            if lemon {
                // Rounded at the playing end; the left end runs under the clip.
                // A shadow on the white keys, the key, and the light along its top.
                let key_at = Rect::new(k.x - 6.0, y, 45.0 * stretch + 6.0, row);
                let radius = 3.0f32.min(row / 2.0);
                ui.c.fill_rrect(Rect::new(key_at.x, key_at.y + 1.0, key_at.w + 1.5, key_at.h), radius, Color::rgb(0).with_alpha(90));
                ui.c.fill_rrect(key_at, radius, right.shade(-0.25));
                ui.c.fill_rect_gradient(Rect::new(key_at.x, key_at.y + 1.0, key_at.w - 3.0, (row - 4.0).max(1.0)), right.mix(Color::rgb(0xffffff), 0.16), right, 2.0f32.min(row / 3.0));
                continue;
            }
            for i in 0..6 {
                let c = left.mix(right, i as f32 / 5.0);
                let x = k.x + stretch * if i == 0 { 0.0 } else { 10.0 + 8.0 * (i - 1) as f32 };
                let w = stretch * if i == 0 { 10.0 } else if i == 5 { 3.0 } else { 8.0 };
                ui.c.fill_rect(Rect::new(x, y, w, row), c);
            }
        }
    }
    // A scale's root on a black key: light text on the key itself.
    if root != 0 && is_black(i32::from(root)) && row >= 10.0 {
        for key in (lo..=hi).filter(|k| k.rem_euclid(12) == i32::from(root)) {
            let y = g.y_of(key);
            ui.c.text_right(Font::new(12), k.x + 47.0, y + 1.0 + (row - ROW) / 2.0, t.key_white, &key_name(key));
        }
    }
    ui.c.pop_clip();
    // Divider between keyboard and grid.
    if t.style.studio() {
        let px = 1.0 / ui.c.scale;
        ui.c.fill_cell(Rect::new(k.right() - px, l.grid.y, px, k.h), Color::rgb(0).with_alpha(150));
    } else if !polished {
        ui.c.fill_rect(Rect::new(k.right(), l.grid.y, 1.0, k.h), ui.t.s(0x131718));
        ui.c.fill_rect(Rect::new(k.right() + 1.0, l.grid.y, 1.0, k.h), ui.t.s(0x000000));
    }
}

/// Vertical step / beat / bar lines over `area`, in `line(fill)` colors per horizontal band.
fn columns(ui: &mut Ui, s: &State, g: &Geom, area: Rect, bands: &[(f32, f32, Color)], bar: Color) {
    let snap = s.piano.snap.grid(s.global_snap.now);
    let mut unit = crate::piano_snap::unit(s).unwrap_or(g.step).max(1);
    // Thin out fine divisions gradually, retaining the selected triplet family.
    // This affects the drawing only; note placement still uses the selected snap.
    while unit as f32 * g.ppt < 5.0 && unit < g.beat {
        unit = unit.saturating_mul(2).min(g.beat);
    }
    let bars_only = snap == Some(crate::playlist::Snap::Bar);
    let first = g.tick_at(area.x).floor().max(0.0) as u32;
    let end = g.tick_at(area.right()).ceil().max(0.0) as u32;
    let scale = ui.c.scale;
    let flush = crate::clean_preview::design(s).is_some();
    // A time line on the first column reads as an unwanted rule beside the keyboard and event labels.
    let inside = |x: f32| x >= area.x && x < area.right()
        && (!flush || (x * scale).round() > (area.x * scale).round());
    let smooth = s.ml_smooth;
    let stronger = smooth && crate::prefs::index(&crate::prefs::SMOOTH_GRID) == 1;
    let mut draw = |tick, strength| {
        let x = g.x_of(tick as f32).floor();
        if inside(x) {
            if smooth {
                let alpha = match (strength == 0x12, stronger) {
                    (true, true) => 72, (true, false) => 37, (false, true) => 34, (false, false) => 16,
                };
                ui.c.fill_cell(Rect::new(x, area.y, 1. / scale, area.h), ui.t.text.with_alpha(alpha));
                return;
            }
            for &(y, h, c) in bands {
                ui.c.fill_rect(Rect::new(x, y, 1.0, h), sub(ui.t, c, strength));
            }
        }
    };
    if let Some(detail)=crate::piano_snap::detail(s) {
        for tick in detail.lines(first,end,g.ppt){
            let (bar,beat)=g.line_at(tick);
            if !bar {draw(tick,if beat {0x12}else{0x0a});}
        }
    } else if !bars_only {
        if unit as f32 * g.ppt >= 5.0 {
            for tick in (first - first % unit..end).step_by(unit as usize) {
                let (bar, beat) = g.line_at(tick);
                if !bar {
                    draw(tick, if beat { 0x12 } else { 0x0a });
                }
            }
        } else {
            for (i, &(start, _, beat)) in g.bars.iter().enumerate() {
                let stop = g.bars.get(i + 1).map_or(end, |r| r.0.min(end));
                if stop <= first || beat as f32 * g.ppt < 5.0 { continue; }
                let offset = first.saturating_sub(start);
                for tick in (start + offset - offset % beat..stop).step_by(beat as usize) {
                    draw(tick, 0x12);
                }
            }
        }
    }
    for (i, &(start, length, _)) in g.bars.iter().enumerate() {
        let stop = g.bars.get(i + 1).map_or(end, |r| r.0.min(end));
        if stop <= first { continue; }
        let offset = first.saturating_sub(start);
        for tick in (start + offset - offset % length..stop).step_by(length as usize) {
            let x = g.x_of(tick as f32).floor();
            if inside(x) {
                if smooth {
                    ui.c.fill_cell(Rect::new(x, area.y, 1. / scale, area.h),
                        ui.t.text.with_alpha(if stronger { 114 } else { 76 }));
                } else {
                    ui.c.fill_rect(Rect::new(x, area.y, 1.0, area.h), bar);
                }
            }
        }
    }
}

fn grid(ui: &mut Ui, s: &State, l: &Layout, g: &Geom, range: Option<(f32, f32)>) {
    grid_rows(ui, s, l, g, l.grid, false);
    if let Some((x0, x1)) = range {
        let r = Rect::span(x0, x1, l.grid.y, l.grid.bottom()).intersect(&l.grid);
        if r.w > 0.0 {
            grid_rows(ui, s, l, g, r, true);
        }
    }
}

/// The note-grid rows and columns, clipped to `clip` (`selecting` = the red time-selection tint). Rows of the pitch
/// classes light in `piano::highlight_spans` from each tick on take the light row colour, the others the dark one
/// (spec: ui/piano-scale-highlighting.md §2, §3); the harmony shading (`Key and scale...`) colours every row instead.
fn grid_rows(ui: &mut Ui, s: &State, l: &Layout, g: &Geom, clip: Rect, selecting: bool) {
    let t = ui.t;
    let gr = l.grid;
    let (white, black) = if selecting { (t.pr_row_sel, t.pr_row_black_sel) } else { (t.pr_row, t.pr_row_black) };
    ui.c.push_clip(clip);
    let flush = crate::clean_preview::design(s).is_some();
    if !selecting {
        if flush { ui.c.fill_cell(gr, white.with_alpha(255)); }
        else { ui.c.fill_rect(gr, white.with_alpha(255)); }
    }
    let scale = ui.c.scale;
    let pixel = 1.0 / scale;
    let (lo, hi) = g.visible_keys();
    // ML Smooth draws flat rows: a line only under each C, or a faint one under every row with its defined grid.
    let defined = s.ml_smooth && crate::prefs::index(&crate::prefs::SMOOTH_GRID) == 1;
    let row = |ui: &mut Ui, key: i32, fill: Color, line: Color, bands: &mut Vec<(f32, f32, Color)>| {
        let y = g.y_of(key);
        let bottom = ((y + g.row) * scale).round() / scale;
        let line_y = bottom - pixel;
        let (face, rule) = (Rect::new(gr.x, y, gr.w, g.row), Rect::new(gr.x, line_y, gr.w, pixel));
        let octave = key.rem_euclid(12) == 0;
        if flush { ui.c.fill_cell(face, fill); } else { ui.c.fill_rect(face, fill); }
        if s.ml_smooth {
            if octave || defined { ui.c.fill_cell(rule, t.text.with_alpha(if octave { 53 } else { 20 })); }
            return;
        }
        let line = if flush && octave { t.pr_line(t.pr_bar) } else { line };
        if flush { ui.c.fill_cell(rule, line); } else { ui.c.fill_rect(rule, line); }
        bands.push((y, (line_y - y).max(0.0), fill));
    };
    let bar = if selecting { ui.t.s(0x0e080c) } else { bar_line(t) };
    if s.piano.harmony.shade {
        let mut bands = Vec::with_capacity((hi - lo + 1).max(0) as usize);
        for key in lo..=hi {
            if !g.keys.contains(&key) { continue; }
            let fill = if s.piano.harmony.allows(key) { white } else { black.shade(-0.18) };
            row(ui, key, fill, sub(t, white, 0x0a), &mut bands);
        }
        columns(ui, s, g, gr, &bands, bar);
    } else {
        let spans = crate::piano::highlight_spans(s);
        for (i, &(from, light)) in spans.iter().enumerate() {
            let x0 = if i == 0 { gr.x } else { g.x_of(from as f32).round().max(gr.x) };
            let x1 = spans.get(i + 1).map_or(gr.right(), |&(to, _)| g.x_of(to as f32).round().min(gr.right()));
            let part = Rect::span(x0, x1.max(x0), gr.y, gr.bottom()).intersect(&clip);
            if part.w <= 0.0 { continue; }
            ui.c.push_clip(part);
            let mut bands = Vec::with_capacity((hi - lo + 1).max(0) as usize);
            for key in lo..=hi {
                if !g.keys.contains(&key) { continue; }
                let pc = key.rem_euclid(12);
                let fill = if light & 1 << pc != 0 { white } else { black };
                // The line under B (the octave) is darker, more so with Note grid highlights off (§3).
                let d = if pc == 11 && !s.piano.highlights { 0x12 } else { 0x0a };
                row(ui, key, fill, sub(t, white, d), &mut bands);
            }
            columns(ui, s, g, gr, &bands, bar);
            ui.c.pop_clip();
        }
    }
    ui.c.pop_clip();
}

fn velocity_panel(
    ui: &mut Ui, s: &State, l: &Layout, g: &Geom, notes: &[Note],
    ch: Option<u16>, sel: &HashSet<usize>, ghosts: bool, harmony: bool,
) {
    let t = ui.t;
    // Splitter with a grip (§1): drag to share the height, double-click to hide / show the event panel (spec:
    // ui/event-panel-splitter.md). The grip stays on a collapsed band so that it can be found.
    if s.studio { studio::seam(ui, l.splitter); } else {
        ui.c.fill_rect(l.splitter, t.window_title);
        ui.hit(l.splitter, Action::PianoSplitter, "Event panel: drag to resize, double-click to hide or show");
        let gx = l.grid.x + l.grid.w / 2.0 - 8.0;
        for i in 0..5 {
            ui.c.fill_rect(Rect::new(gx + i as f32 * 3.0, l.splitter.y + 4.0, 1.0, 1.0), t.text_faint);
        }
    }
    if l.panel.h < 1.0 {
        // Collapsed: only its (empty) place, which the app reads for the window's extent.
        ui.hit(l.panel, Action::PianoVelocity, "");
        return;
    }
    // Label column.
    let polished = crate::clean_preview::design(s).is_some();
    if s.studio { studio::lane_name(ui, s, l.label); } else {
    ui.c.fill_rect(l.label, t.window_title);
    let btn = Rect::new(l.label.x, l.label.y, l.label.w, 22.0);
    let language = crate::prefs::language::Language::current();
    let control = language.text("Control");
    let hov = ui.hit(btn, Action::PianoLaneMenu, "Event panel: choose which note property to edit");
    let ink = if hov || s.lane_menu { t.text } else { t.text_dim };
    if polished {
        let font = Font::new(12);
        let y = btn.cy() - ui.c.line_height(font) / 2.0;
        ui.c.text_clip(font, btn.x + 6.0, y, (btn.w - 20.0).max(0.0), ink, control);
        os_ui::kit::triangle(ui.c, btn.right() - 8.0, btn.cy(), 2.5, os_ui::kit::Dir::Down, ink);
    } else {
        let font = ui.c.fit_font(Font::new(16), control, 48.0);
        ui.c.text_clip(font, l.label.x + 12.0, l.label.y + 2.0, 48.0,
            if hov || s.lane_menu { ui.t.tx(0xffffff) } else { t.text }, control);
        ui.c.fill_polygon(&[(l.label.x + 61.0, l.label.y + 9.0), (l.label.x + 65.0, l.label.y + 12.5), (l.label.x + 61.0, l.label.y + 16.0)], t.text_dim);
        ui.c.fill_rect(Rect::new(l.panel.x - 2.0, l.panel.y, 1.0, l.panel.h), ui.t.s(0x131718));
        ui.c.fill_rect(Rect::new(l.panel.x - 1.0, l.panel.y, 1.0, l.panel.h), ui.t.s(0x000205));
    }
    }

    if s.mpe.open {
        // Register the shared event panel bounds for splitter drags. The
        // expression editor paints its own hits on top of this geometry.
        ui.hit(l.panel, Action::PianoVelocity, "");
        crate::mpe::paint(ui, s, l.panel, notes, s.piano.selection_ref(s.pattern, ch));
        return;
    }
    // Panel grid: horizontal lines every 22 px, then the time columns (§7).
    let panel = l.panel;
    let hint = if s.piano.lane == piano::Lane::Velocity
        && crate::workspace_visibility::shown("enabled_piano-velocity-shapes") {
        "Drag to paint velocity. Right-drag for a ramp. Shift+right-drag to tilt selected velocities."
    } else {
        "Event panel: drag to set this property of notes"
    };
    ui.hit(panel, Action::PianoVelocity, hint);
    let mut areas = s.piano.event_areas(panel);
    let (lane, p) = areas.next().expect("main event lane");
    for (pinned, area) in areas {
        ui.c.push_clip(area);
        ui.c.fill_rect(area, t.pr_row);
        if let Some((a, b)) = s.piano.range {
            ui.c.fill_rect(Rect::span(g.x_of(a as f32), g.x_of(b as f32), area.y, area.bottom()), t.pr_row_sel);
        }
        columns(ui, s, g, area, &[(area.y, area.h, t.pr_row)], bar_line(t));
        control_bars(ui, s, g, area, pinned, ch);
        ui.c.line(area.x, area.y, area.right(), area.y, 1., t.text_dim.with_alpha(90));
        event_lane_label(ui, s, area, pinned, true);
        ui.c.pop_clip();
    }
    ui.c.push_clip(p);
    if polished { ui.c.fill_cell(p, t.pr_row); } else { ui.c.fill_rect(p, t.pr_row); }
    if let Some((a, b)) = s.piano.range {
        let r = Rect::span(g.x_of(a as f32), g.x_of(b as f32), p.y, p.bottom());
        ui.c.fill_rect(r, t.pr_row_sel);
    }
    let mut bands = Vec::new();
    let mut y = p.y;
    let mut i = 0;
    if s.studio {
        // Quarters of the way up.
        for k in 1..4 {
            let y = p.y + p.h * k as f32 / 4.0;
            ui.c.fill_cell(Rect::new(p.x, y, p.w, 1.0 / ui.c.scale), t.text.with_alpha(if k == 2 { 26 } else { 13 }));
        }
        bands.push((p.y, p.h, t.pr_row));
        y = p.bottom();
    }
    while y < p.bottom() {
        let h = 21.0f32.min(p.bottom() - y);
        if !s.ml_smooth { bands.push((y, h, t.pr_row)); }
        if y + 21.0 < p.bottom() {
            let line = Rect::new(p.x, y + 21., p.w, 1. / ui.c.scale);
            if s.ml_smooth { ui.c.fill_cell(line, t.text.with_alpha(if i % 2 == 1 { 35 } else { 16 })); }
            else { ui.c.fill_rect(Rect::new(p.x, y + 21., p.w, 1.), sub(t, t.pr_row, if i % 2 == 1 { 0x12 } else { 0x0a })); }
        }
        y += 22.0;
        i += 1;
    }
    columns(ui, s, g, p, &bands, bar_line(t));
    if lane.is_channel() {
        control_bars(ui, s, g, p, lane, ch);
    }
    if !s.studio || (lane.midi_cc() && piano::stacked_cc_visible()) { event_lane_label(ui, s, p, lane, polished); }
    ui.c.pop_clip();
    if lane == Lane::ChanPitch {
        pitch_scroll(ui, s, p, l.vscroll);
    }
    ui.c.push_clip(p);
    let own = own_colour(ui, s);
    let stems = own.unwrap_or(t.velocity);
    // Paint the reference velocities below the editable channel's controls.
    let reference = notes.iter().enumerate()
        .filter(|(_, n)| ghosts && lane == Lane::Velocity && Some(n.channel) != ch)
        .map(|(i, n)| (i, n, true));
    let editable = notes.iter().enumerate()
        .filter(|(_, n)| !lane.is_channel() && Some(n.channel) == ch)
        .map(|(i, n)| (i, n, false));
    let match_note_colors = crate::workspace_visibility::shown(CONTROL_NOTE_COLORS);
    let part_color = piano::active_clip(s)
        .filter(|_| crate::workspace_visibility::shown(PART_STYLING_VISIBILITY))
        .and_then(|_| s.project.channels.get(s.selected_channel))
        .map(|channel| piano::part_color_for_palette(t, channel.index, channel.rack.piano_part_color));
    for (idx, n, ghost) in reference.chain(editable) {
        let x = g.x_of(n.position as f32).floor();
        if x > p.right() + 4.0 {
            continue;
        }
        let end = g.x_of((n.position + piano::shown_len(s, n)) as f32);
        if end < p.x - 4.0 {
            continue;
        }
        let top = lane.y_of(p, lane.get(n)).round();
        // Bipolar lanes hang the stem from the centre line.
        let base = lane.center().map_or(p.bottom(), |c| lane.y_of(p, c).round());
        let (stem, dot) = if ghost {
            {
                let d = t.appearance.details;
                let c = if d.enabled("detail_ghost_velocity") { t.detail_ghost_velocity } else { t.text_faint };
                (c.with_alpha(d.velocity_alpha.unwrap_or(110)), c.with_alpha(d.velocity_alpha.unwrap_or(80)))
            }
        } else if match_note_colors {
            let selected = sel.contains(&idx);
            let edges = crate::piano_note_mode::gradient_overrides(ui.regular_palette, n.group);
            let (top, bottom, rim, _) = note_colors(t, n, selected, polished, harmony, s.ml_smooth, part_color, own, edges);
            let body = top.mix(bottom, if s.ml_smooth { 0.3 } else { 0.45 });
            if selected && s.ml_smooth {
                (body, t.text)
            } else if selected && polished {
                let body = crate::clean_preview::selection_face(t.accent, body);
                (body, body.shade(-0.20))
            } else {
                (body, rim)
            }
        } else if sel.contains(&idx) {
            (t.note_sel_top.mix(t.note_sel_bottom, 0.4), t.note_sel_rim)
        } else if n.muted() {
            (ui.t.s(0x80858a), ui.t.s(0x474a4d))
        } else {
            (stems, t.velocity_dot)
        };
        if s.studio && !ghost {
            let loud = (own.unwrap_or(t.note_top.mix(t.note_bottom, 0.5)), sel.contains(&idx));
            studio::stem(ui, x, top, base, if n.muted() { stem } else { loud.0 }, loud.1);
            continue;
        }
        ui.c.fill_rect(Rect::new(x, top.min(base), 2.0, (base - top).abs()), stem);
        ui.c.fill_rect(Rect::new(x + 4.0, top, (end - x - 4.0).max(0.0), 1.0), stem);
        ui.c.fill_circle(x + 1.0, top + 0.5, 3.5, stem);
        ui.c.fill_circle(x + 1.0, top + 0.5, 2.5, dot);
    }
    ui.c.pop_clip();
}

/// The pitch lane's own vertical scroll bar with arrow buttons, right of the panel (spec §7b): the window
/// is 482 cents tall over ±4800 cents and each arrow click moves it 455 cents. In the vertical scroll bar's column.
fn event_lane_label(ui: &mut Ui, s: &State, area: Rect, lane: Lane, polished: bool) {
    let t = ui.t;
    let language = crate::prefs::language::Language::current();
    let mapped = crate::midi_out_instrument::controller_number(lane)
        .and_then(|number| crate::midi_out_instrument::mapped_label(s, s.selected_channel, number));
    let label = match (mapped, lane) {
        (Some(label), _) => std::borrow::Cow::Owned(label),
        (None, Lane::MidiCc(number)) => std::borrow::Cow::Owned(format!("CC{number}")),
        (None, _) => std::borrow::Cow::Borrowed(language.text(lane.name())),
    };
    let can_pin = lane.midi_cc() && piano::stacked_cc_visible();
    let clean = polished || s.studio;
    let font = Font::new(if clean { 12 } else { 16 });
    let y = area.y + (22. - ui.c.line_height(font)) / 2.;
    ui.c.text_clip(font, area.x + 6., y, (area.w - if can_pin { 38. } else { 12. }).max(0.),
        if clean { t.text_dim } else { t.text_faint.shade(-0.35) }, &label);
    if can_pin {
        let pinned = s.piano.cc_pinned(lane);
        let rect = Rect::new(area.right() - 24., area.y + 2., 22., area.h.min(20.) - 2.);
        let hint = if pinned { "Unpin this MIDI CC lane" } else { "Pin this MIDI CC lane" };
        let hover = ui.hit(rect, Action::PianoCcPin(lane), language.text(hint));
        ui.c.fill_rect(rect, if hover { t.menu_pop_hi } else { t.menu_pop });
        let cy = rect.cy();
        ui.c.line(rect.cx() - 3., cy, rect.cx() + 3., cy, 1., t.text);
        if !pinned { ui.c.line(rect.cx(), cy - 3., rect.cx(), cy + 3., 1., t.text); }
    }
}

fn pitch_scroll(ui: &mut Ui, s: &State, panel: Rect, vscroll: Rect) {
    let t = ui.t;
    let col = Rect::new(vscroll.x + 2.0, panel.y, vscroll.w - 3.0, panel.h);
    // Small scroll bars: no arrow buttons.
    let btn = if super::small_scrollbars() { 0.0 } else { 20.0_f32.min(col.h / 3.0) };
    let (up, down) = (Rect::new(col.x, col.y, col.w, btn), Rect::new(col.x, col.bottom() - btn, col.w, btn));
    let track = Rect::new(col.x, up.bottom(), col.w, (down.y - up.bottom()).max(1.0));
    // Content in cents: the top edge of the window is `4800 - pos`.
    let total = (2 * piano::PITCH_RANGE) as f32;
    let view = 482.0;
    let top_edge = (s.piano.pitch_center as f32 + view / 2.0).min(piano::PITCH_RANGE as f32);
    super::scrollbar(ui, track, true, piano::PITCH_RANGE as f32 - top_edge, view, total, Scroll::PitchY);
    let arrows = if btn > 0.0 { vec![(up, 1, "Scroll the lane up"), (down, -1, "Scroll the lane down")] } else { Vec::new() };
    for (r, dir, name) in arrows {
        let hov = ui.hit(r, Action::PitchStep(dir), name);
        if t.style.vintage_2005 {
            use os_ui::kit;
            kit::scroll_arrow_button(ui.c, t, r, if dir > 0 { kit::Dir::Up } else { kit::Dir::Down }, kit::State::hover(hov));
            continue;
        }
        ui.c.fill_rect(r, if hov { t.scrollbar.shade(0.2) } else { t.scrollbar.shade(0.1) });
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let d = if dir > 0 { -2.0 } else { 2.0 };
        // Light under High visibility (`os_ui::kit::scroll_arrow`).
        let col = os_ui::kit::scroll_arrow(t, os_ui::kit::State::hover(hov), crate::high_visibility::on()).unwrap_or(t.text_dim);
        ui.c.fill_polygon(&[(cx - 4.0, cy - d), (cx, cy + d), (cx + 4.0, cy - d)], col);
    }
}

/// Channel control lanes (spec: ui/piano-roll.md §7b): a step graph of the lane's points; each bar runs from its
/// point to the next (the last to the panel's end) and is filled from the lane's baseline to the value.
fn control_bars(ui: &mut Ui, s: &State, g: &Geom, p: Rect, lane: Lane, ch: Option<u16>) {
    let (Some(ch), Some(param)) = (ch, lane.param()) else { return };
    // Fills measured from FL; the edge of the volume bars was measured, the others are derived from their fill.
    let (fill, edge) = match lane {
        Lane::ChanVolume => (Color::rgb(0x6e4a4c), Color::rgb(0x895556)),
        Lane::ChanPan => (ui.t.a(0x57643f), ui.t.a(0x6f7d51)),
        _ => (Color::rgb(0x6b4669), Color::rgb(0x865c83)),
    };
    let warp = crate::piano_warp::preview(s);
    let x_of = |tick| g.x_of(warp.map_or(tick, |shape| shape.tick(tick)) as f32);
    let points: Vec<_> = piano::controls(s).iter().filter(|c| c.channel() == ch && piano::control_matches(c, param)).collect();
    let always_label = lane.event_curve() && crate::workspace_visibility::shown(crate::playlist_controls::VALUE_LABELS);
    if lane.midi_cc() {
        let notes = piano::notes(s);
        let mut keys = notes.iter().filter(|n| n.channel == ch).map(|n| n.key);
        if let Some(first) = keys.next() {
            let (low, high) = keys.fold((first, first), |(lo, hi), k| (lo.min(k), hi.max(k)));
            let height = (p.h / (f32::from(high) - f32::from(low) + 3.)).min(8.);
            for n in notes.iter().filter(|n| n.channel == ch) {
                let left = x_of(n.position).max(p.x);
                let right = x_of(n.position.saturating_add(n.length)).min(p.right());
                if right > left {
                    let y = p.cy() + ((f32::from(low) + f32::from(high)) * 0.5 - f32::from(n.key)) * height;
                    ui.c.fill_rect(Rect::new(left, y, right - left, height.clamp(1., 4.)), ui.t.text_dim.with_alpha(45));
                }
            }
        }
    }
    let center = s.piano.pitch_center;
    let base = lane.control_base(p, center).round();
    if lane == Lane::PitchBend {
        ui.c.line(p.x, base, p.right(), base, 1., ui.t.text_dim.with_alpha(100));
    }
    for (i, c) in points.iter().enumerate() {
        let x0 = x_of(c.position).floor();
        let x1 = points.get(i + 1).map_or(p.right(), |n| x_of(n.position).floor());
        if x1 < p.x || x0 > p.right() {
            continue;
        }
        let value = piano::control_value(c);
        let y = lane.control_y(p, value, center).round();
        if lane.event_curve() {
            let next_y = points.get(i + 1).map_or(y, |n| lane.control_y(p, piano::control_value(n), center));
            let ramp = os_model::ControlPoint::curve_cc(param) && value & os_model::ControlPoint::RAMP != 0;
            ui.c.line(x0, y, x1, if ramp { next_y } else { y }, 1.5, ui.t.accent);
            if !ramp { ui.c.line(x1, y, x1, next_y, 1., ui.t.accent); }
            ui.c.fill_circle(x0, y, 3., ui.t.accent);
            let hovered = (ui.mouse.0 - x0).abs() <= 6. && (ui.mouse.1 - y).abs() <= 6.;
            if hovered || always_label {
                ui.c.text(Font::new(10), x0 + 3., (y - 13.).max(p.y), ui.t.text, &lane.event_label(value));
            }
            continue;
        }
        let r = Rect::new(x0, y.min(base), (x1 - x0).max(1.0), (base - y).abs().max(1.0));
        ui.c.fill_rect(r, fill);
        ui.c.fill_rect(Rect::new(x0, r.y, 1.0, r.h), edge);
    }
}

/// Paint after editor frames so the Control menu can extend beyond the Piano Roll.
pub(super) fn paint_lane_menu(ui: &mut Ui, s: &State) {
    if !s.lane_menu || !s.z.contains(&Win::PianoRoll)
        || s.native_view.map_or(s.native_detached.contains(&Win::PianoRoll), |w| w!=Win::PianoRoll) {return;}
    let (r,_)=super::frame_rects(s,Win::PianoRoll,s.win_rect(Win::PianoRoll));
    let (r,harmony)=crate::harmony::dock(s,r);
    let (r,_)=inspector_rect(s,r);
    let l=regions(s,r,harmony.is_some());
    let (w,h)=ui.c.size();
    // Preserve the chosen popup size where it fits; keep every row available on small surfaces.
    let scale=super::popup_scale(ui.c.scale)
        .min(ui.c.scale*(w/316.).max(0.1))
        .min(ui.c.scale*(h/208.).max(0.1));
    ui.scaled(scale,|ui,k|lane_menu(ui,s,&l,k));
}

/// The event panel's Control menu (spec: ui/piano-roll.md §7a): same look as the menu bar dropdowns. `k`: the canvas is
/// at the Pop-ups scaling, a window position `x` is `x / k` (see `Ui::scaled`).
fn lane_menu(ui: &mut Ui, s: &State, l: &Layout, k: f32) {
    let t = ui.t;
    const ROW: f32 = 19.0;
    const HEAD: f32 = 16.0;
    let (w0, w1) = (170.0, 128.0);
    let other = crate::workspace_visibility::shown("visible_piano-midi-cc") && !piano::controller_lanes(s).is_empty();
    let rows = Lane::NOTE_LANES.max(Lane::ALL.len() - Lane::NOTE_LANES + usize::from(other));
    let h = HEAD + rows as f32 * ROW;
    let (win_w,win_h) = ui.c.size();
    let (width,height)=(w0+w1+6.,h+4.);
    let below=(l.label.y+24.)/k;
    let y=if below+height<=win_h-8. {below}else{l.label.y/k-height};
    let r=Rect::new(((l.label.x+9.)/k).clamp(8.,(win_w-width-8.).max(8.)),
        y.clamp(8.,(win_h-height-8.).max(8.)),width,height);
    if crate::clean_preview::design(s).is_some() {
        preview_box(ui, r, t.menu_pop_border, t.menu_pop);
    } else {
        ui.c.fill_rect(r, t.menu_pop);
        ui.c.stroke_rrect(r.inset(1.0), 0.0, 2.0, t.menu_pop_border);
    }
    ui.hit(r, Action::Swallow, "");
    let body = r.inset(2.0);
    let language = crate::prefs::language::Language::current();
    let font = Font::new(14);
    let head = |ui: &mut Ui, x: f32, w: f32, text: &str| {
        ui.c.fill_rect(Rect::new(x, body.y, w, HEAD), t.menu_pop_head);
        ui.c.text_clip(Font::new(12), x + 4.0, body.y + 1.0, w - 8.0, t.menu_pop_head_text, language.text(text));
    };
    head(ui, body.x, w0, "Note properties");
    head(ui, body.x + w0 + 2.0, w1, "Channel controls");
    ui.c.fill_rect(Rect::new(body.x + w0, body.y, 2.0, body.h), t.menu_pop_border);
    for (i, lane) in Lane::ALL.iter().enumerate() {
        if lane.visible() != *lane { continue; }
        // Note properties fill the left column, channel controls the right one.
        let rr = if i < Lane::NOTE_LANES {
            Rect::new(body.x, body.y + HEAD + i as f32 * ROW, w0, ROW)
        } else {
            Rect::new(body.x + w0 + 2.0, body.y + HEAD + (i - Lane::NOTE_LANES) as f32 * ROW, w1, ROW)
        };
        let label = language.text(lane.menu_name());
        if ui.hit(rr, Action::PianoLanePick(i), label) || *lane == s.piano.lane {
            ui.c.fill_rect(rr, t.menu_pop_hi);
        }
        let fitted = ui.c.fit_font(font, label, rr.w - 22.0);
        ui.c.text_clip(fitted, rr.x + 20.0, rr.y + 2.0, rr.w - 22.0, t.menu_pop_text, label);
    }
    if other {
        let rr = Rect::new(body.x + w0 + 2.0,
            body.y + HEAD + (Lane::ALL.len() - Lane::NOTE_LANES) as f32 * ROW, w1, ROW);
        if ui.hit(rr, Action::PianoLanePick(Lane::ALL.len()), language.text("Other MIDI controllers"))
            || matches!(s.piano.lane, Lane::MidiCc(_))
        {
            ui.c.fill_rect(rr, t.menu_pop_hi);
        }
        ui.c.text_clip(Font::new(12), rr.x + 5.0, rr.y + 2.0, rr.w - 10.0, t.menu_pop_text, language.text("Other MIDI CC  ›"));
    }
}

#[cfg(test)]
mod overview_clip_tests{
    use super::*;
    #[test]
    fn piano_row_seams_stay_consistent_while_scrolling() {
        let mut app = crate::app::App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        crate::piano::pattern_mut(&mut app.state).notes.clear();
        app.state.z = vec![Win::PianoRoll];
        app.state.vintage_2005 = true;
        let scale = 1.25;
        let mut canvas = os_ui::Canvas::new(1400, 900, scale).unwrap();
        let mut expected = None;
        for offset in 100..108 {
            app.state.piano.scroll_y = offset as f32;
            app.invalidate();
            app.paint(&mut canvas, None);
            let grid = grid_rect(&app.state);
            let g = Geom::new(&app.state, grid);
            let (lo, hi) = g.visible_keys();
            let x = (grid.x * scale).round() as u32 + 9;
            for key in lo + 1..hi {
                let y = ((g.y_of(key) + g.row) * scale).round() as u32 - 1;
                let seam = canvas.pixmap.pixel(x, y).unwrap();
                assert_eq!(seam, *expected.get_or_insert(seam), "seam at scroll {offset}, key {key}");
            }
        }
        assert!(expected.is_some());
        if let Some(path) = std::env::var_os("LEMON_VINTAGE_PIANO_PREVIEW") {
            canvas.pixmap.save_png(path).unwrap();
        }
    }

    #[test]
    fn ghost_notes_paint_faded_read_only_velocity_bars() {
        let mut app = crate::app::App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.selected_channel = 0;
        app.state.z = vec![Win::PianoRoll];
        app.state.piano.lane = Lane::Velocity;
        crate::piano::pattern_mut(&mut app.state).notes = vec![
            Note { channel: 1, velocity: 32, ..Note::step(0, 192) },
            Note { channel: 1, velocity: 96, ..Note::step(0, 384) },
            Note { channel: 0, velocity: 96, ..Note::step(0, 576) },
        ];
        let original = app.state.project.clone();
        let mut canvas = os_ui::Canvas::new(1400, 900, 1.0).unwrap();
        app.state.piano.ghosts = false;
        app.paint(&mut canvas, None);
        let panel = app.hits.iter().find(|h| h.action == Action::PianoVelocity).unwrap().rect;
        let g = Geom::new(&app.state, grid_rect(&app.state));
        let x = |tick| g.x_of(tick).floor() as u32 + 1;
        let half = (panel.bottom() - panel.h / 2.0).round() as u32;
        let low = (panel.bottom() - panel.h / 8.0).round() as u32;
        assert!(x(576.0) < panel.right() as u32);
        let pixel = |c: &os_ui::Canvas, at, y| c.pixmap.pixel(x(at), y).unwrap();
        let off = [
            pixel(&canvas, 192.0, low), pixel(&canvas, 192.0, half),
            pixel(&canvas, 384.0, half), pixel(&canvas, 576.0, half),
        ];
        app.state.piano.ghosts = true;
        app.invalidate();
        app.paint(&mut canvas, None);
        assert_ne!(pixel(&canvas, 192.0, low), off[0]);
        assert_eq!(pixel(&canvas, 192.0, half), off[1], "the quiet ghost bar ends below this point");
        let tall = pixel(&canvas, 384.0, half);
        assert_ne!(tall, off[2], "the louder ghost bar reaches this point");
        assert_ne!(tall, off[3], "ghosts are faded relative to active velocities");
        assert_eq!(pixel(&canvas, 576.0, half), off[3]);
        assert!(app.state.project == original);
    }

    #[test]
    fn lead_fix_piano_overview_notes_never_paint_over_scroll_arrows(){
        let mut a=crate::app::App::new(None);a.state.session.project=crate::locked::Locked::new(crate::app::test_project());a.state.selected_channel=0;a.state.z=vec![Win::PianoRoll];
        crate::piano::pattern_mut(&mut a.state).notes=vec![Note{length:8192,key:120,..Note::step(0,0)}];
        let mut c=os_ui::Canvas::new(1280,800,1.).unwrap();
        crate::prefs::set_text("piano_mini_preview","0");a.invalidate();a.paint(&mut c,None);let mut off=vec![0;1280*800];c.copy_to_xrgb(&mut off);
        let arrows:Vec<_>=a.hits.iter().filter(|h|matches!(h.action,Action::ScrollStep(crate::app::Scroll::PianoX,_))).map(|h|h.rect).collect();assert_eq!(arrows.len(),2);
        crate::prefs::set_text("piano_mini_preview","1");a.invalidate();a.paint(&mut c,None);let mut on=vec![0;1280*800];c.copy_to_xrgb(&mut on);assert_ne!(off,on,"mini-preview must actually draw");
        for r in arrows{for y in r.y as usize..r.bottom() as usize{for x in r.x as usize..r.right() as usize{assert_eq!(off[y*1280+x],on[y*1280+x],"preview touched arrow at {x},{y}");}}}
        if let Some(out)=std::env::var_os("LEMON_PIANO_OVERVIEW_PREVIEW"){c.pixmap.save_png(out).unwrap();}
    }
}
