// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Mixer window (wide layout: strips plus the selected track's slot panel).
// spec: ui/main-window.md §7 (layout), ui/mixer.md (controls, hints, routing look); fader law: audio/gain-laws.md

mod analog;
mod clean;
mod flat;
mod original;
mod original_art;
mod vintage_cap;
mod console_skin;
mod themed;
pub use console_skin::Finish;
pub(crate) use console_skin::{style_index, STRIPS};
pub(crate) use console_skin::insert_knob;
pub(crate) use traditional::preview_peak_meter;
mod material;

use std::f32::consts::PI;

use os_ui::kit::lemon as lk;
use os_theme::{Palette, chrome::Chrome};
use os_ui::{Color, Font, Glyph, Rect};

use super::track::{self, Picture};
use super::{led, resize_zones, window_body, window_buttons, FrameInfo};
use crate::knobs::KnobId;
use crate::app::{Action, Live, State, Ui, Win, TITLE_H};
use crate::meters;
use crate::mixer::{self as mx, MHit};
use crate::icons::{self, Icon};

pub(crate) use traditional::verify_full_docking;
mod traditional;
mod aero;
mod smooth;
pub(crate) mod studio;
mod vintage_compact;

/// Floating Aero consoles may fit below the Playlist without losing the routing deck.
pub(crate) fn floating_minimum(s:&State,win:Win)->(f32,f32){
    let (width,height)=win.min_size();
    const COMPACT_MIN:f32=360.;
    if win==Win::Mixer && aero::active(s,COMPACT_MIN) { (width,COMPACT_MIN) } else { (width,height) }
}

// Includes the remove-send arrow above the send knob and the space beside both.
const ROUTING_DECK_H: f32 = 64.;
const HARDWARE_FOOTER: f32 = 15.;

// Each strip shows the same destinations. Resolve names and visibility on the first
// strip painted, then reuse them for the rest of this frame (also after project edits).
type Shortcuts = std::cell::OnceCell<[Option<(bool, String)>; mx::Section::ALL.len()]>;

fn section_shortcuts<'a>(s: &State, cache: &'a Shortcuts) -> &'a [Option<(bool, String)>; mx::Section::ALL.len()] {
    cache.get_or_init(|| {
        let shown = crate::workspace_visibility::shown(SECTION_SHORTCUTS);
        mx::Section::ALL.map(|section| {
            if !shown || !crate::workspace_visibility::shown(section.visibility()) { return None; }
            let label = section.label();
            Some(match section.target(s) {
                Some(dst) => (true, format!("Scroll to {label}: {} (keeps current channel selected)", mx::name(s, dst))),
                None => (false, format!("No {label} section found in this project")),
            })
        })
    })
}

fn insertion_button(ui:&mut Ui,s:&State,area:Rect,selection_bottom:f32,n:u16,x:f32){
        let h = selection_bottom - area.y;
        if h<=20. || x<area.x || x>area.right()-10.0 {return;}
        let lane=Rect::new(x-4.0,area.y,8.0,h);
        let action=Action::Mix(MHit::InsertBefore(n));
        ui.hit(lane,Action::Mix(MHit::InsertBoundary(n)),"Pause here to insert a mixer track");
        if s.mixer.insertion_ready && s.mixer.insertion_hover.is_some_and(|(t,_,_)|t==n) && lane.outset(5.).contains(ui.mouse.0,ui.mouse.1) {
            let y=ui.mouse.1.clamp(lane.y+10.0,lane.bottom()-10.0);
            let button=Rect::new(x-9.0,y-9.0,18.0,18.0);
            ui.hit(button,action,"Insert an empty mixer track here");
            ui.c.fill_rect_gradient(button,ui.t.accent.mix(ui.t.button_hi,0.48),ui.t.button_hi,9.0);
            ui.c.stroke_rrect(button,9.0,1.0,ui.t.accent);
            icons::draw(ui.c,Icon::Plus,button.inset(3.0),ui.t.tx(0xffffff));
        }
}


pub const STRIP_W: f32 = 84.0;
pub(crate) const SECTION_SHORTCUTS: &str = "visible_mixer-section-shortcuts";
pub(crate) const SECTION_COLLAPSE: &str = "visible_mixer-section-collapse";
pub(crate) const STEREO_SEPARATION: &str = "visible_mixer-stereo-separation";
pub fn strip_width(s: &State) -> f32 {if studio::active(s) {return studio::W;} if mx::view(s)==crate::rack_mixer::VIEW{return s.mixer.rack_width.max(if s.mixer.rack_comfortable {160.}else{96.});}if mx::traditional(s) {traditional::width(s)} else if s.fl_aero && mx::view(s)==mx::WIDE && s.mixer.full_size==0 && crate::workspace_visibility::shown(mx::AERO_MIXER) {96.} else {mx::full_size(s).1}}
fn pixel_grid(s: &State, x: f32) -> f32 {
    (x * s.ui_scale).round() / s.ui_scale
}

pub fn channel_width(s: &State, n: u16) -> f32 {
    let base = strip_width(s);
    let width = if mx::view(s) == crate::rack_mixer::VIEW && crate::rack_mixer::mapped::get(s,n).is_some() {
        if s.mixer.rack_comfortable {160.} else {128.}
    } else if mx::view(s) == crate::rack_mixer::VIEW && crate::rack_mixer::slot(s, n).is_some() {
        s.mixer.rack_auto_width.get(&n).copied().unwrap_or(base).max(base)
    } else { base };
    pixel_grid(s, width)
}
const FIXED_MASTER_GAP: f32 = 9.0;
pub(crate) const SEPARATOR_WIDTHS: [f32; 4] = [9.0, 12.0, 15.0, 19.0];
pub(crate) const FOLDED_SEPARATOR_EXTRA: f32 = 4.0;
pub(crate) const SECTION_BUTTON_HEIGHT: f32 = 21.0;

#[derive(Clone, Copy)]
struct SectionDivider {
    count: u16,
    collapsible: bool,
    collapsed: bool,
    openness: f32,
}

impl SectionDivider {
    fn width(self, open: f32) -> f32 {
        open + FOLDED_SEPARATOR_EXTRA * (1.0 - self.openness)
    }
}

#[derive(Clone, Copy)]
struct InsertSlot {
    offset: f32,
    gutter: f32,
    width: f32,
    section: Option<SectionDivider>,
    hidden_by: Option<u16>,
    partial: bool,
}

impl InsertSlot {
    fn left(self) -> f32 { self.offset + self.gutter }
    fn right(self) -> f32 { self.left() + self.width }
    fn center(self) -> f32 { self.left() + self.width / 2.0 }
}

struct InsertBank {
    slots: Vec<InsertSlot>,
    end: f32,
    master_gap: f32,
}

impl InsertBank {
    fn new(s: &State) -> Self {
        Self::layout(s, None)
    }

    fn scrolling(s: &State, docks: &traditional::DockedBanks) -> Self {
        Self::layout(s, Some(docks))
    }

    fn layout(s: &State, docks: Option<&traditional::DockedBanks>) -> Self {
        let names = mx::separator_names();
        let controls = crate::workspace_visibility::shown(SECTION_COLLAPSE);
        let last = mx::inserts(s);
        let fixed_master_boundary = traditional::refined(s);
        // The fixed divider replaces the leading section marker in this view.
        // Leave the project's group metadata available to the other Mixer views.
        let first_section = if fixed_master_boundary { 2 } else { 0 };
        let mut separators = (first_section..=last)
            .filter(|&n| mx::has_separator_named(s, n, &names)).peekable();
        // Round each column width once, then accumulate device pixels. Rounding
        // both ends of a logical gutter separately makes identical gutters vary by a pixel.
        let scale = s.ui_scale;
        let open_width = if s.vintage_2005 { FIXED_MASTER_GAP }
            else { SEPARATOR_WIDTHS[crate::prefs::index(&crate::prefs::MIXER_SEPARATOR_WIDTH)]
                + f32::from(crate::prefs::slider(&crate::prefs::SEPARATOR_EXTRA)) };
        let mut end_px = 0.0;
        let mut hidden_by = None;
        let mut remaining = f32::INFINITY;
        let filtering = s.studio && (s.mixer.scope != mx::ViewScope::All || s.mixer.channel_filter.is_some());
        let slots = (0..=last).map(|n| {
            let shown = mx::track_visible_in_filter(s, n);
            let separator = !filtering && separators.next_if_eq(&n).is_some();
            let mut section = None;
            if separator {
                hidden_by = None;
                let start = n.max(1);
                let limit = separators.peek().copied().unwrap_or(last + 1);
                let count = limit.saturating_sub(start);
                let collapsible = controls && count > 0;
                let id = collapsible.then(|| mx::track(s, n)).flatten().map(|track| track.runtime_id);
                let collapsed = id.is_some_and(|id| s.mixer.collapsed_sections.contains(&id));
                let openness = id.map_or(1., |id| s.mixer.section_motion.openness(&id, !collapsed));
                section = Some(SectionDivider { count, collapsible, collapsed, openness });
                if collapsed { hidden_by = Some(n); }
                remaining = if openness == 1. {
                    f32::INFINITY
                } else if openness == 0. {
                    0.
                } else {
                    let full = (start..limit).filter(|&track| !docks.is_some_and(|d| d.contains(track)))
                        .map(|track| (channel_width(s, track) * scale).round()).sum::<f32>();
                    (full * openness).round()
                };
            }
            let gutter_px = if n == 0 || docks.is_some_and(|d| d.has_divider(n)) { 0.0 }
                else { (section.map_or(0.0, |section| section.width(open_width)) * scale).round() };
            let full = if n > 0 && shown && remaining > 0. && !docks.is_some_and(|d| d.contains(n)) {
                channel_width(s, n)
            } else { 0. };
            let full_px = (full * scale).round();
            let width_px = full_px.min(remaining);
            remaining -= width_px;
            let partial = width_px < full_px;
            let width = if partial { width_px / scale } else { full };
            let slot = InsertSlot { offset: end_px / scale, gutter: gutter_px / scale,
                width, section, hidden_by, partial };
            end_px += gutter_px + width_px;
            slot
        }).collect::<Vec<_>>();
        let master_gap = pixel_grid(s, if fixed_master_boundary {
            open_width
        } else {
            slots[0].section.map_or(FIXED_MASTER_GAP, |section| section.width(open_width))
        });
        Self { slots, end: end_px / scale, master_gap }
    }

    fn get(&self, n: u16) -> Option<InsertSlot> {
        self.slots.get(usize::from(n)).copied()
    }

    fn visible(&self, scroll: f32, width: f32) -> impl Iterator<Item = (u16, InsertSlot)> + '_ {
        self.slots.iter().copied().enumerate()
            .filter(move |(_, slot)| slot.right() > slot.offset && slot.right() > scroll && slot.offset < scroll + width)
            .map(|(i, slot)| (i as u16, slot))
    }

    fn scroll(&self, s: &State, view: f32, tail: f32) -> f32 {
        s.mixer_scroll.min((self.end + tail - view).max(0.0))
    }

    // A clipped strip at the trailing edge exposes half of every control.
    // Test the same snapped boundaries as painting, leaving the scroll range
    // intact so keyboard navigation and the final insert still reach the edge.
    fn clipped_tail(&self, s: &State, area: Rect, origin: f32) -> Option<u16> {
        if !s.fl_aero || mx::view(s) != mx::WIDE || area.w < channel_width(s, 0) {
            return None;
        }
        let edge = (area.right() * s.ui_scale).round();
        let index = self.slots.partition_point(|slot| ((origin + slot.right()) * s.ui_scale).round() <= edge);
        let slot = self.slots.get(index)?;
        let left = ((origin + slot.left()) * s.ui_scale).round();
        // Keep section animations and narrow viewports usable.
        (!slot.partial && left < edge && left > (area.x * s.ui_scale).round()).then_some(index as u16)
    }

    fn shows_track(&self, n: u16) -> bool {
        n == 0 || self.get(n).is_some_and(|slot| slot.width > 0.0)
    }

    fn origin(&self, s: &State, area: Rect, tail: f32) -> f32 {
        pixel_grid(s, area.x - self.scroll(s, area.w, tail))
    }

    fn can_insert_before(&self, n: u16) -> bool {
        // A visible insert can sit directly against a folded divider. The '+' straddles the boundary.
        n > 0 && self.shows_track(n) && self.shows_track(n - 1)
            && !self.slots[usize::from(n)].partial && !self.slots[usize::from(n - 1)].partial
    }
}

pub(crate) fn can_insert_before(s: &State, n: u16) -> bool {
    let pins = traditional::docks_for_window(s);
    (pins.is_empty() && s.mixer.collapsed_sections.is_empty() && !s.mixer.section_motion.running())
        || InsertBank::scrolling(s, &pins).can_insert_before(n)
}

pub(crate) fn mixer_track_docked(s: &State, n: u16) -> bool {
    traditional::docks_for_window(s).track(n).is_some()
}

pub(crate) fn toggle_section(s: &mut State, n: u16, old_max: Option<f32>) {
    let before = bank_scroll_span(s);
    let bank = InsertBank::new(s);
    let Some(section) = bank.get(n).and_then(|slot| slot.section).filter(|section| section.collapsible) else { return };
    let Some(id) = mx::track(s, n).map(|track| track.runtime_id) else { return };
    if section.collapsed {
        s.mixer.collapsed_sections.remove(&id);
    } else {
        s.mixer.collapsed_sections.insert(id);
    }
    let animate = s.cables.borrow().animations();
    s.mixer.section_motion.start(id, section.collapsed, animate, std::time::Instant::now());
    s.mixer.insertion_hover = None;
    s.mixer.insertion_ready = false;
    clamp_section_scroll(s, old_max, before);
}

fn bank_scroll_span(s: &State) -> f32 {
    let docks = traditional::docks_for_window(s);
    let bank = InsertBank::scrolling(s, &docks);
    bank.end + bank.master_gap - docks.center.w
}

fn clamp_section_scroll(s: &mut State, max: Option<f32>, previous: f32) {
    if let Some(max) = max {
        let new_max = (max + bank_scroll_span(s) - previous).max(0.);
        s.mixer_scroll = s.mixer_scroll.min(new_max);
    }
}

pub(crate) fn tick_sections(app: &mut crate::app::App, now: std::time::Instant, animate: bool) {
    if !app.state.mixer.section_motion.running() { return; }
    let before = bank_scroll_span(&app.state);
    let max = app.bar(crate::app::Scroll::MixerX).map(|bar| bar.max);
    app.state.mixer.section_motion.advance(now, animate);
    clamp_section_scroll(&mut app.state, max, before);
    app.damage_win(crate::app::Win::Mixer);
}

fn paint_insert(ui: &mut Ui, slot: InsertSlot, x: f32, area: Rect, draw: impl FnOnce(&mut Ui)) {
    if slot.width <= 0. { return; }
    if slot.partial {
        let clip = Rect::new(x, area.y, slot.width, area.h).intersect(&area);
        ui.c.push_clip(clip);
        ui.clip_live_controls(clip, draw);
        ui.c.pop_clip();
    } else {
        draw(ui);
    }
}

pub(crate) fn reveal_section(s: &mut State, track: u16) -> bool {
    if track == 0 || s.mixer.collapsed_sections.is_empty() || mixer_track_docked(s, track) { return false; }
    let bank = InsertBank::new(s);
    let leader = bank.get(track).and_then(|slot| slot.hidden_by).and_then(|n| mx::track(s, n));
    let Some(id) = leader.map(|track| track.runtime_id) else { return false };
    s.mixer.section_motion.remove(&id);
    s.mixer.collapsed_sections.remove(&id)
}

pub(crate) fn visible_range(s: &State, first: u16, last: u16) -> impl Iterator<Item = u16> + use<> {
    let bank = (!s.mixer.collapsed_sections.is_empty() || s.mixer.section_motion.running())
        .then(|| InsertBank::new(s));
    let docks = if bank.is_some() { Some(traditional::docks_for_window(s)) } else { None };
    (first..=last).filter(move |&n| bank.as_ref().is_none_or(|bank| bank.shows_track(n))
        || docks.as_ref().is_some_and(|docks| docks.track(n).is_some()))
}

fn strip_insertion(ui: &mut Ui, s: &State, mut area: Rect, n: u16, x: f32, slot: InsertSlot, top: f32, bottom: f32) {
    if slot.section.is_some() {
        let start = top + SECTION_BUTTON_HEIGHT + 5.0;
        area.h -= start - area.y;
        area.y = start;
    }
    ui.clip_hit_rect(area, |ui| insertion_button(ui, s, area, bottom, n, x));
}

pub(super) fn preview_enable_square(ui: &mut Ui, x: f32, y: f32, enabled: bool) {
    if ui.c.fl_aero {
        let tint = if enabled { os_ui::aero::lime(ui.c) } else { ui.t.button_border };
        os_ui::aero::orb(ui.c, x, y, 5.5, tint);
        return;
    }
    let scale = ui.c.scale;
    let side = (9.12 * scale).round().max(1.0);
    let origin = |center: f32| (center * scale - side * 0.5).round() / scale;
    let face = Rect::new(origin(x), origin(y), side / scale, side / scale);
    ui.c.fill_cell(face, if enabled { ui.t.indicator_on } else { ui.t.indicator_off });
}

fn preview_stereo_knob(ui: &mut Ui, id: KnobId, x: f32, y: f32, radius: f32, hit: Rect, value: f32) {
    let edge = 1.0 / ui.c.scale;
    let active = ui.knob_highlight(id, ui.hovering(hit));
    if ui.c.fl_aero { return os_ui::aero::dial(ui.c,x,y,radius,value,active,false); }
    if ui.c.ml_clear { return os_ui::kit::clear_dial(ui.c, ui.t, x, y, radius, value, true, active); }
    let face = if active { ui.t.button_hi } else { ui.t.knob_cap };
    let rim = ui.t.splitter_dark.mix(ui.t.text_dim, 0.30);
    let sweep = (value.clamp(0.0, 1.0) - 0.5) * 1.5 * PI;
    let neutral = -PI / 2.0;
    let angle = neutral + sweep;
    ui.c.fill_circle(x, y, radius, face);
    ui.c.stroke_circle(x, y, radius - edge / 2.0, edge, rim);
    if sweep.abs() > 0.035 {
        ui.c.arc(x, y, radius - 1.5 * edge, neutral, sweep, 1.25 * edge, ui.t.knob_ring);
    }
    let pointer = |length| (x + length * angle.cos(), y + length * angle.sin());
    let (ax, ay) = pointer(radius * 0.47);
    let (bx, by) = pointer(radius * 0.77);
    ui.c.line(ax, ay, bx, by, 1.25 * edge, ui.t.knob_pointer);
}

pub(crate) fn normal_clean_full(s: &State) -> bool {
    s.ml_smooth && s.smooth_clean_strip && mx::view(s) == mx::WIDE
}

fn polish_full(s: &State) -> bool {
    mx::view(s) == mx::WIDE && !normal_clean_full(s) && crate::clean_preview::design(s).is_some()
}

fn full_header_top(s: &State, ly: &Ly) -> f32 {
    if polish_full(s) { pixel_grid(s, ly.top + TITLE_H) } else { ly.y(HEAD_Y0) }
}

fn section_divider(
    ui: &mut Ui, s: &State, n: u16, section: Option<SectionDivider>, bounds: Rect, clip: Rect, bottom_radius: f32,
) {
    if section.is_none() && (n != 0 || s.vintage_2005) { return; }
    // Snap the gutter's edges once, then give each side the same pixel inset.
    // The solid card shares the neighbouring channels' bottom edge.
    let scale = ui.c.scale;
    let outer = snap_rect_edges(bounds, scale);
    let snap = |value: f32| (value * scale).round() / scale;
    let ultra = mx::ultra_compact(s);
    let refined = ultra || traditional::refined(s) || ui.c.graphite;
    let border = if refined { 1.0 } else { scale.round().max(1.0) } / scale;
    let vintage = s.vintage_2005;
    let face_bounds = if vintage { outer.inset(border) }
        else { Rect::new(outer.x + border, outer.y, outer.w - 2.0 * border, outer.h) };
    if face_bounds.is_empty() { return; }
    let t = ui.t;
    let custom = ui.mixer_separator_color;
    let face = custom.unwrap_or(if ui.c.graphite { t.sunken } else { t.mixer_separator });
    let divider_face = |canvas: &mut os_ui::Canvas| {
        if refined {
            separator_face(canvas, outer, bottom_radius, t.splitter_dark);
            let bottom_inset = if ultra || polish_full(s)
                || (mx::traditional(s) && crate::clean_preview::design(s).is_some())
            {
                0.0
            } else {
                border
            };
            let inside = Rect::new(face_bounds.x, face_bounds.y, face_bounds.w, face_bounds.h - bottom_inset);
            separator_face(canvas, inside, (bottom_radius - border).max(0.0), face);
        } else {
            separator_face(canvas, face_bounds, bottom_radius, face);
        }
    };
    let Some(section) = section else {
        divider_face(ui.c);
        if refined && n == 0 && s.vintage_2005 && outer.h >= 24.0 {
            let ink = os_theme::fl::readable(t.text_dim, face, 0.38);
            for offset in [-3.2, 0.0, 3.2] {
                ui.c.fill_circle(outer.cx(), outer.cy() + offset, 0.92, ink);
            }
        }
        return;
    };
    let label = mx::section_label(s, n);
    let fallback;
    let name = if label.is_empty() {
        fallback = mx::name(s, if n == 0 && section.count == 0 { 0 } else { n.max(1) });
        &fallback
    } else { label };
    let hidden_start = n.max(1);
    let selected = section.collapsed && (hidden_start..hidden_start + section.count).contains(&s.selected_mixer);
    let button_height = if s.vintage_2005 { 18.0 } else { SECTION_BUTTON_HEIGHT };
    let button = Rect::new(bounds.x, bounds.y, bounds.w, button_height);
    let mut hot = ui.hit(bounds.intersect(&clip), Action::Mix(MHit::SectionMenu(n)),
        format!("{name} · Right-click to rename separator"));
    if section.collapsible {
        let target = if section.collapsed { bounds } else { button };
        hot |= ui.hit(target.intersect(&clip), Action::Mix(MHit::SectionCollapse(n)),
            format!("{} {name} ({} {}) · Right-click to rename separator",
                if section.collapsed { "Expand" } else { "Collapse" }, section.count,
                if section.count == 1 { "track" } else { "tracks" }));
    }
    let inherited_ink = if selected { t.accent } else if hot { t.text } else { t.text.mix(face, 0.12) };
    let ink = if vintage {
        custom.map_or(if selected { t.accent } else { t.text }, |face| {
            os_ui::kit::button_ink_on(face, lk::ink_on(face))
        })
    } else {
        os_theme::fl::readable(inherited_ink, face, 0.36)
    };
    if vintage { ui.c.fill_cell(outer, Color::rgb(0x000000)); }
    if refined { divider_face(ui.c); }
    ui.c.push_clip(face_bounds);
    if vintage {
        if let Some(face) = custom {
            ui.c.fill_cell(face_bounds, face);
            if selected {
                let edge = Rect::new(face_bounds.right() - border, face_bounds.y, border, face_bounds.h);
                ui.c.fill_cell(edge, face.mix(ink, 0.45));
            }
        } else if section.collapsed {
            ui.c.fill_cell(face_bounds, t.mixer_panel.mix(ink, if hot { 0.24 } else { 0.14 }));
        } else {
            crate::vintage::mixer_divider(ui.c, face_bounds);
            if section.collapsible {
                let cap = Rect::new(face_bounds.x, face_bounds.y, face_bounds.w, button.bottom() - face_bounds.y);
                ui.c.fill_rrect(cap, 1.5, if hot { t.button_hi } else { t.mixer_panel });
            }
        }
        if section.collapsible {
            let (cx, cy) = (face_bounds.cx(), button.cy());
            let dir = if section.collapsed { 1.0 } else { -1.0 };
            ui.c.polyline(&[(cx - 1.8 * dir, cy - 3.8), (cx + 1.8 * dir, cy), (cx - 1.8 * dir, cy + 3.8)], 1.4, ink);
        }
    } else {
        if !refined { divider_face(ui.c); }
        if section.collapsible {
            separator_arrow(ui.c, s.mixer.separator_arrow, outer.cx(),
                outer.y + snap(button_height) * 0.5, (face_bounds.w / 7.0).min(1.0), section.collapsed, ink);
        }
    }
    if section.collapsed || !label.is_empty() {
        let text = if section.collapsed { format!("{name} ({})", section.count) } else { name.to_owned() };
        let top = button.bottom() + 4.0;
        if face_bounds.bottom() > top {
            let font_size = if section.collapsed { 10 } else { 8 };
            let fit = if vintage { font_size } else { (face_bounds.w * 0.82).round().clamp(7.0, 40.0) as u16 };
            let font = Font::new(fit).bold();
            let end = top + ui.c.text_width(font, &text);
            let left = face_bounds.cx() - ui.c.line_height(font) / 2.0;
            let label_area = Rect::new(face_bounds.x, top, face_bounds.w, face_bounds.bottom() - top);
            ui.c.push_clip(label_area);
            if vintage && !section.collapsed && custom.is_none() {
                ui.c.fill_cell(label_area, t.mixer_panel);
            }
            ui.c.text_vertical(font, left, end, ink, &text);
            ui.c.pop_clip();
        }
    }
    ui.c.pop_clip();
}

fn separator_face(c: &mut os_ui::Canvas, bounds: Rect, bottom_radius: f32, face: Color) {
    if bottom_radius > 0.0 {
        let radius = bottom_radius.min(bounds.w * 0.5).min(bounds.h * 0.5);
        c.fill_rrect_matched(bounds, radius, face);
        // Keep the square header and the rounded bottom of the channel cards.
        c.fill_cell(Rect::new(bounds.x, bounds.y, bounds.w, radius), face);
    } else {
        c.fill_cell(bounds, face);
    }
}

fn separator_arrow(c: &mut os_ui::Canvas, arrow: mx::SeparatorArrow, cx: f32, cy: f32,
    horizontal_fit: f32, collapsed: bool, ink: Color,
) {
    use mx::SeparatorArrow;
    let dir = if collapsed { horizontal_fit } else { -horizontal_fit };
    let chevron = [(-2.2, -2.9), (-1.2, -3.8), (2.2, 0.0),
        (-1.2, 3.8), (-2.2, 2.9), (0.35, 0.0)];
    match arrow {
        SeparatorArrow::Chevron => c.fill_polygon(&chevron.map(|(x, y)| (cx + dir * x, cy + y)), ink),
        SeparatorArrow::Triangle => c.fill_polygon(&[(cx - 2.3 * dir, cy - 3.7),
            (cx + 2.3 * dir, cy), (cx - 2.3 * dir, cy + 3.7)], ink),
        SeparatorArrow::DoubleChevron => {
            for offset in [-1.8, 1.8] {
                c.fill_polygon(&chevron.map(|(x, y)| (cx + dir * (x * 0.64 + offset), cy + y * 0.9)), ink);
            }
        }
    }
}

pub(crate) fn channel_span(s: &State, n: u16) -> (f32, f32) {
    let bank = InsertBank::scrolling(s, &traditional::docks_for_window(s));
    if n == 0 { return (0.0, channel_width(s, 0)); }
    bank.get(n).map_or((bank.end, channel_width(s, 0)), |slot| {
        let slot = slot.hidden_by.and_then(|leader| bank.get(leader)).unwrap_or(slot);
        (slot.offset, slot.gutter + slot.width)
    })
}

pub fn channel_offset(s: &State, n: u16) -> f32 {
    channel_span(s, n).0
}
fn parallel_meter_balance(s: &State, height: f32, travel: f32) -> (f32, mx::MeterFaderBalance) {
    // Meters and faders live side by side in these layouts. Leave some room above
    // both rails so either can grow without moving into the controls above.
    let reserve = (travel * 0.16).min((travel - 40.0).max(0.0) / 2.0).min(72.0).max(0.0);
    (reserve, mx::MeterFaderBalance::new(s.mixer.meter_fader_balance, height, -reserve, reserve))
}

fn meter_fader_grip(ui: &mut Ui, gutter: Rect, y: f32, balance: mx::MeterFaderBalance) {
    if !balance.can_resize() || gutter.w < 3.0
        || !crate::workspace_visibility::shown(mx::METER_FADER_BALANCE_VISIBILITY)
    {
        return;
    }
    let grip = Rect::new(gutter.x, y - 11.0, gutter.w, 22.0).intersect(&gutter);
    if grip.h < 18.0 { return; }
    ui.hit(grip, Action::MixerMeterBalance(balance), "Drag up for longer faders · drag down for taller meters");
    let hot = ui.hovering(grip);
    let dot = if hot { ui.t.text } else { ui.t.text_dim };
    if hot {
        ui.c.fill_rrect(grip, 2.0, ui.t.button_hi);
    }
    for offset in [-4.0, 0.0, 4.0] {
        ui.c.fill_circle(grip.cx(), y + offset, 1.2, dot);
    }
}

pub fn fader_per_px(s: &State,track:u16) -> f64 {
    let r=super::frame_rects(s,Win::Mixer,s.win_rect(Win::Mixer)).0;
    if studio::active(s) { return studio::per_px(s); }
    if aero::active(s, r.h) {
        let header = full_header_top(s, &Ly::for_state(r, s));
        return 1. / f64::from(aero::travel(header, r.bottom(), mx::full_size(s).2));
    }
    if traditional::alt_active(s) {
        return traditional::alt_fader_per_px(s, r);
    }
    if mx::ultra_compact(s) {
        return traditional::ultra_fader_per_px(s, r);
    }
    if smooth::active(s) {
        return 1. / f64::from(smooth::travel(s, r));
    }
    if mx::traditional(s) {
        return if s.vintage_2005 { traditional::vintage_fader_per_px(s, r) }
            else { traditional::fader_per_px(s, r) };
    }
    if s.vintage_2005 && mx::view(s) == mx::WIDE {
        let top = Ly::for_state(r, s).y(TRACK_Y0);
        return 1.0 / f64::from((r.bottom() - 105.0 - top).max(1.0));
    }
    let mut ly = Ly::for_state(r, s);
    if mx::view(s) == crate::rack_mixer::VIEW {
        let (reserve, balance) = ly.rack_balance(s, r.bottom());
        if track != 0 {
            let travel = r.bottom() - 78.0 - (ly.y(LED_Y) + 12.0);
            return 1.0 / f64::from((travel - reserve - balance.offset).max(1.0));
        }
        ly.balance = balance;
    }
    FADER_PER_PX / f64::from(ly.fader_scale())
}
/// Shorter channel-strip fader travel: 0.8 is unity, zero lands at reference y=970.
pub const FADER_PER_PX: f64 = 1.0 / 274.0;
/// Fader change per wheel notch: 4 px of drag. Fitted to the one measurement (spec: ui/mixer.md §4): three notches up
/// from unity read `103%  0.8dB  1.09`, which puts a notch between 0.0088 and 0.0092.
pub const FADER_NOTCH: f64 = 4.0 * FADER_PER_PX;

// Vertical layout at the default 1080p window (spec §7): absolute y for a window top of 83;
// bottom-anchored values are offsets from the window bottom.
const HEAD_Y0: f32 = 107.0; // header numbers row
const HEAD_Y1: f32 = 127.0;
const METER_Y0: f32 = 130.0;
const METER_Y1: f32 = 620.0;
const PANEL_Y0: f32 = 128.0; // dark head panel behind meter, name, LED, pan
const PANEL_Y1: f32 = 687.0;
const LED_Y: f32 = 652.0;
const PAN_Y: f32 = 675.5;
const SEP_Y: f32 = 706.0;
const SWAP_Y: f32 = 724.0;
const RING_Y: f32 = 742.0;
const TRACK_Y0: f32 = 704.0;
const HANDLE_0DB: f32 = 750.8; // handle centre at 0 dB (value 0.8)

/// dB marks of the level scale and their measured y positions (number centres).
const SCALE: [(&str, f32); 17] = [
    ("3", 181.0), ("0", 241.0), ("3", 301.0), ("6", 360.0), ("9", 419.0), ("12", 479.0), ("15", 535.0), ("18", 588.0),
    ("21", 639.0), ("24", 686.0), ("27", 728.0), ("30", 766.0), ("33", 799.0), ("36", 826.0), ("39", 848.0), ("42", 866.0),
    ("45", 880.0),
];

/// The "C" column's marks as (label, reference y), top down: the default scale's `SCALE`, its first mark the "+3"; with
/// `alt` ("Alternate meter scale") 0, 3 … 30 at the heights the default law puts the levels `meters::ALTERNATE` maps
/// them to, with no +3 (spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and Startup
/// project").
pub fn scale_marks(alt: bool, floor: f32) -> Vec<(&'static str, f32)> {
    if !alt {
        return SCALE.to_vec();
    }
    SCALE[1..].iter().zip(meters::ALTERNATE).map(|(&(m, _), (_, d))| (m, meters::law_y(d, floor, false))).collect()
}

/// Height of the mixer window the absolute y values above were measured at (1080p workspace).
const REF_H: f32 = 997.0;
/// Reference y of the window top.
const REF_TOP: f32 = 83.0;
/// Height of the parts that do not scale: header, head-panel controls and the bottom controls.
const FIXED_H: f32 = 218.0;
/// The least height of a row of the channel's knobs in the Studio skin's strips.
const KNOB_ROW: f32 = 38.0;
const FADER_COMPRESSION: f32 = 0.88;
const STRIP_FADER_COMPRESSION:f32=0.55;

/// How much the mixer's stretchy parts (meter, level scale, fader) are scaled at window `r`:
/// 1 at the measured height; the rest of the strip keeps its size.
pub fn scale(r: Rect) -> f32 {
    ((r.h - FIXED_H) / (REF_H - FIXED_H)).max(0.2)
}

/// The actual fader travel scale, shared by drawing and pointer input.
pub fn fader_scale(r:Rect)->f32 {scale(r)*FADER_COMPRESSION}

/// Give the space saved from the fader to the channel controls; bottom stays fixed.
struct Ly {
    top: f32,
    k: f32,
    compression:f32,
    height: f32,
    balance: mx::MeterFaderBalance,
}

impl Ly {
    fn new(r: Rect) -> Ly {
        Ly { top: r.y, k: scale(r), compression: FADER_COMPRESSION, height: r.h,
            balance: mx::MeterFaderBalance::new(0.0, r.h, 0.0, 0.0) }
    }

    fn fader_scale(&self) -> f32 {
        self.k * self.compression - self.balance.offset / (981.0 - 692.0)
    }

    fn rack_balance(&self, s: &State, bottom: f32) -> (f32, mx::MeterFaderBalance) {
        parallel_meter_balance(s, self.height, bottom - 100.0 - (self.y(LED_Y) + 12.0))
    }

    fn for_state(r: Rect, s: &State) -> Ly {
        let mut ly = Self::new(r);
        if mx::view(s) == crate::rack_mixer::VIEW || (s.vintage_2005 && mx::view(s) == mx::WIDE) {
            ly.compression = STRIP_FADER_COMPRESSION;
        }
        if mx::view(s) == mx::WIDE && s.mixer.full_size > 0 {
            // Larger controls get more vertical room while keeping a useful fader travel.
            ly.compression = STRIP_FADER_COMPRESSION;
        }
        if mx::view(s) != crate::rack_mixer::VIEW {
            let fader = (981.0 - 692.0) * ly.fader_scale();
            ly.balance = mx::MeterFaderBalance::new(s.mixer.meter_fader_balance, r.h,
                -(fader * 0.5).min(74.0), (fader - 68.0).max(0.0));
        }
        ly
    }

    fn y(&self, abs: f32) -> f32 {
        let (m0, m1, f0, f1) = (130.0 - REF_TOP, 620.0 - REF_TOP, 692.0 - REF_TOP, 981.0 - REF_TOP);
        let ry = abs - REF_TOP;
        let k = self.k;
        let original_panel = (m1 - m0) + (f1 - f0) * (1.0 - self.compression);
        let panel = original_panel * k + self.balance.offset;
        let y = if ry < m0 {
            ry
        } else if ry < m1 {
            m0 + (ry - m0) / (m1 - m0) * panel
        } else if ry < f0 {
            m0 + panel + (ry - m1)
        } else if ry < f1 {
            m0 + panel + (f0 - m1) + (ry - f0) * self.fader_scale()
        } else {
            m0 + original_panel * k + (f0 - m1) + (f1 - f0) * k * self.compression + (ry - f1)
        };
        self.top + y
    }
}

fn neon_fx_button(ui: &mut Ui, rect: Rect, label: &str, font: Font, on: bool, hover: bool) {
    let t = ui.t;
    if on {
        // A lit face and solid indicator keep the state legible even at minimum glow.
        let ink = t.accent;
        ui.c.fill_rrect(rect, 3.0, t.mixer_panel.mix(ink, if hover { 0.40 } else { 0.29 }));
        ui.c.stroke_rrect(rect.inset(0.5), 2.5, 1.0, ink);
        ui.c.fill_rrect(Rect::new(rect.x + 3.0, rect.cy() - 2.0, 2.0, 4.0), 1.0, ink);
        ui.c.text_center(font, Rect::new(rect.x + 3.0, rect.y, rect.w - 3.0, rect.h), ink, label);
    } else {
        let ink = if hover { t.text } else { t.text_dim };
        os_ui::kit::neon_face(ui.c, t, rect, 3.0, t.button_border, os_ui::kit::State::hover(hover));
        ui.c.text_center(font, rect, ink, label);
    }
}

fn channel_lock(ui: &mut Ui, s: &State, track: u16, rect: Rect) {
    if !crate::workspace_visibility::shown("visible_mixer-channel-lock") || mx::track(s, track).is_none() { return; }
    let channel_locked = mx::individually_locked(s, track);
    let group_locked = mx::group_locked(s, track);
    let locked = channel_locked || group_locked;
    let hint = match (group_locked, channel_locked) {
        (true, true) => "Group and channel locked · right-click for lock options",
        (true, false) => "Mixer group locked · right-click for lock options",
        (false, true) => "Unlock Mixer channel · right-click for lock options",
        (false, false) => "Lock Mixer channel · right-click for lock options",
    };
    let hot = ui.hit(rect, Action::Mix(MHit::Lock(track)), hint);
    let t = ui.t;
    // The Studio skin's open padlock appears under the mouse.
    if s.studio && !locked && !hot { return; }
    // Group locks keep their separate warning colour.
    let ink = if group_locked { Color::rgb(0xff5656) }
        else if channel_locked { if t.style.neon_3036 { t.accent } else { Color::rgb(0x2096f3) } } else if hot { t.text } else { t.text_dim };
    super::playlist::draw_padlock(ui.c, rect.cx(), rect.cy(), (rect.w / 14.).min(0.86), ink, locked);
}

pub fn fader_db_text(v: f64) -> String {
    let gain = os_engine::laws::fader_gain(v);
    if gain <= 0.0 { "-inf dB".into() } else { format!("{:+.1} dB", 20.0 * gain.log10()) }
}


pub fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    if normal_clean_full(s) {
        // Use the ordinary Clean Modern desk for this window. Keep the workspace's
        // attachment, input routing and window geometry alive while it is painted.
        let workspace = ui.t;
        let clean_text = ui.c.set_clean_typography(false);
        let graphite = std::mem::replace(&mut ui.c.graphite, false);
        let smooth = std::mem::replace(&mut ui.c.ml_smooth, false);
        ui.t = ui.regular_palette;
        ui.c.mute_theme_font(true);
        paint_mixer(ui, s, r, f);
        ui.c.mute_theme_font(false);
        ui.t = workspace;
        ui.c.graphite = graphite;
        ui.c.ml_smooth = smooth;
        ui.c.set_clean_typography(clean_text);
    } else if polish_full(s) {
        let previous = ui.c.set_clean_typography(false);
        paint_mixer(ui, s, r, f);
        ui.c.set_clean_typography(previous);
    } else {
        paint_mixer(ui, s, r, f);
    }
}

fn full_insert_area(s: &State, frame: Rect, client: Rect, master_gap: f32) -> Rect {
    let panel = mx::effects_panel_width();
    let start = if s.vintage_2005 || mx::inspector_left(s) { frame.x + panel } else { frame.x };
    let end = start + (frame.w - panel - 7.0);
    let insert_x = pixel_grid(s, start) + channel_width(s, 0) + master_gap;
    Rect::new(insert_x, client.y, end - insert_x, client.h)
}

fn paint_mixer(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    if studio::active(s) { return studio::paint(ui, s, r, f); }
    if mx::traditional(s) {traditional::paint(ui,s,r,f);return;}
    let width = channel_width(s, 0);
    let panel_w = mx::effects_panel_width();
    window_body(ui, r);
    let outer = r;
    let inner = super::float_frame(ui, s, Win::Mixer, r);
    let r = inner.unwrap_or(r);
    let full_title = r;
    let left = s.vintage_2005 || mx::inspector_left(s);
    let inspector = Rect::new(if left { r.x } else { r.right() - panel_w }, r.y, panel_w, r.h);
    let r = if left { Rect::new(r.x + panel_w, r.y, r.w, r.h) } else { r };
    let frame = if s.vintage_2005 { Rect::new(r.x, r.y, r.w - panel_w, r.h) } else { full_title };
    let mut client = super::window_frame_ex(ui, Win::Mixer, frame, "", 0.0, false, !s.vintage_2005 || inner.is_some());
    client.x = r.x;
    client.w = r.w - panel_w;
    let buttons_x = full_title.right() - 58.0;
    let title_right = buttons_x - super::WINDOW_DETACH_OFFSET - 6.0;
    let size_picker = if mx::view(s) == mx::WIDE && crate::workspace_visibility::shown(mx::FULL_SIZE_VISIBILITY) {
        let end = if left { full_title.right() - 96.0 } else { inspector.x - 6.0 };
        // Preserve the size picker beside the left inspector, including
        // inside the floating frame at the minimum window width.
        let reserve = if !aero::available(s, r.h) { 124. }
            else if end - r.x >= 240. + 64. { 240. } else { 164. };
        let max_w = if s.studio { 92.0 } else { 152.0 };
        let width = (end - r.x - reserve).clamp(0.0, max_w);
        (width >= 64.0).then(|| header_control(end - width, full_title.y, width, TITLE_H, ui.c.scale))
    } else { None };
    let tools_end = if left && aero::available(s, r.h) { full_title.right() - 96. } else { r.right() - panel_w };
    title_tools(ui, s, r, size_picker.map_or(tools_end, |p| p.x - 8.));
    if r.h < 2.0 * TITLE_H {
        // Collapsed to the title bar: only the slot panel's title with the window buttons.
        s.cables.borrow_mut().clear();
        if panel_w>0. {slot_panel(ui, s, inspector, title_right);}
        window_buttons(ui, Win::Mixer, buttons_x, full_title.y, ui.t.tx(0xd4dade), ui.t.tx(0xffffff));
        return;
    }
    let ly = Ly::for_state(r,s);
    let smooth_rows = smooth::bank_rows(s);
    let shortcuts = Shortcuts::new();

    let strips = Rect::new(r.x, client.y, r.w - panel_w - 7.0, client.h);
    let fill = if s.ml_smooth { os_theme::ml_smooth::palette().mixer_bg }
        else if ui.mixer_finish == Finish::Theme { ui.t.mixer_bg } else { ui.t.s(0x232527) };
    let bank_face=Rect::new(r.x, client.y, r.w - panel_w, client.h);
    let aero_compact = aero::active(s, r.h);
    let aero_wide = s.fl_aero && mx::view(s) == mx::WIDE;
    let aero_full = aero_wide && !aero_compact;
    if aero_wide { aero::full::backdrop(ui, bank_face); }
    else { ui.c.fill_rect(bank_face, fill); }
    let deck_height = if aero_compact { aero::deck_height(mx::full_size(s).2) } else { ROUTING_DECK_H };
    if aero_compact {
        let deck = Rect::new(strips.x, r.bottom() - deck_height, strips.w, deck_height);
        os_ui::aero::panel(ui.c, deck, Color::rgb(0x83cce6).with_alpha(168), 7.);
    }
    ui.hit(strips, Action::MixerArea, "Mixer");
    let ordinary_bank = InsertBank::new(s);
    let docks = traditional::DockedBanks::new(s, full_insert_area(s, full_title, client, ordinary_bank.master_gap), &ordinary_bank);
    let bank = if docks.is_empty() { ordinary_bank } else { InsertBank::scrolling(s, &docks) };
    let bottom = r.bottom();

    // Fixed master strip; inserts scroll immediately beside it.
    let master_x = pixel_grid(s, r.x);
    let header_top = full_header_top(s, &ly);
    let master_header = Rect::new(master_x, header_top, width, ly.y(HEAD_Y1) + 1.0 - header_top);
    if aero_full {
        let tint=mx::track(s,0).and_then(|track|track.color).map(super::rgb);
        aero::full::head(ui,master_header,s.selected_mixer==0,tint);
        ui.c.text_center(Font::new(14).bold(),master_header,ui.t.text,"M");
    } else if polish_full(s) {
        let face = Chrome::MixerHeader.or(ui.t, ui.t.mixer_channel_header);
        ui.c.fill_cell(master_header, face);
        ui.c.text_center(console_font(ui, s, 14), master_header, ui.t.text, "M");
    } else if ui.t.style.vintage_2005 {
        vintage_number(ui, master_header, 0);
    } else {
        if matches!(mx::view(s), mx::WIDE | crate::rack_mixer::VIEW) {
            let tint = s.project.mixer.iter().find(|m| m.index == 0).and_then(|m| m.color).map(super::rgb);
            number_plate(ui, master_header, tint);
        } else {
            ui.c.fill_rect(master_header, ui.t.s(0x2b2e30));
        }
        ui.c.text_center(console_font(ui,s,14),Rect::new(master_x,ly.y(HEAD_Y0),width,21.),ui.t.text,"M");
    }
    let lemon = super::lemon(ui);
    let gap = Rect::new(master_x + width, client.y, bank.master_gap, client.h);
    let area = docks.center;
    if aero_compact {
        // Register the shoulder first. The route buttons, send knobs and
        // dividers painted above it retain their entire interaction areas.
        let shoulder = Rect::new(area.x, bottom - 26., area.w, 26. - aero::FOOTER);
        ui.hit(shoulder, Action::Scrollbar(crate::app::Scroll::MixerX), "Drag to scroll");
    }
    let top = header_top;
    let card_bottom = if polish_full(s) { pixel_grid(s, bottom - super::CLEAN_MIXER_FOOTER) } else { bottom };
    let divider_height = card_bottom - top - if s.vintage_2005 { 16.0 } else { 0.0 };
    let master_divider_height = if polish_full(s) { bottom - top } else { divider_height };
    if polish_full(s) {
        ui.c.fill_cell(Rect::new(gap.x, top, gap.w, master_divider_height), fill);
    } else {
        ui.c.fill_rect(gap, ui.t.s(0x1a1e20));
    }
    let master_section = bank.slots[0].section;
    if master_section.is_some() || ui.c.graphite {
        let bounds = Rect::new(gap.x, top, gap.w, master_divider_height);
        section_divider(ui, s, 0, master_section, bounds, gap, 0.0);
    }
    let (y, balance) = if smooth::active(s) {
        smooth::balance_grip(s, r, header_top)
    } else if mx::view(s) == crate::rack_mixer::VIEW {
        let top = ly.y(LED_Y) + 12.0;
        let (reserve, balance) = ly.rack_balance(s, bottom);
        (top + reserve + balance.offset, balance)
    } else {
        (ly.y(680.0), ly.balance)
    };
    if !aero::active(s, r.h) { meter_fader_grip(ui, gap, y, balance); }
    ui.c.push_clip(area);
    let scroll = bank.scroll(s, area.w, width);
    let origin = bank.origin(s, area, width);
    let tail = bank.clipped_tail(s, area, origin);
    for (n, slot) in bank.visible(scroll, area.w) {
        let x = origin + slot.offset;
        let paint = |ui: &mut Ui| {
            let left = origin + slot.left();
            let ends_at_gutter = bank.get(n + 1).is_some_and(|next| next.gutter > 0.0);
            if Some(n) != tail {
                paint_insert(ui, slot, left, area, |ui| strip(ui, s, n, left, bottom, f, &ly, ends_at_gutter, &shortcuts, smooth_rows));
            }
            if !polish_full(s) {
                let bounds = Rect::new(x, top, slot.gutter, divider_height);
                section_divider(ui, s, n, slot.section, bounds, area, 0.0);
            }
        };
        if mx::view(s) == mx::WIDE {
            let bounds = Rect::new(x, client.y, slot.gutter + slot.width, client.h);
            ui.part(crate::app::Seg::MixerStrip(n), bounds, |ui| ui.clip_hit_rect(area, paint));
            if polish_full(s) {
                let divider = Rect::new(x, top, slot.gutter, divider_height);
                section_divider(ui, s, n, slot.section, divider, area, 0.0);
            }
        } else {
            ui.clip_hit_rect(area, paint);
        }
    }
    for (n, slot) in bank.visible(scroll, area.w) {
        if Some(n) != tail && bank.can_insert_before(n) {
            strip_insertion(ui, s, area, n, origin + slot.offset, slot, top, bottom - deck_height);
        }
    }
    // "+" after the last strip, at the fader handle's height (spec: ui/mixer.md §1).
    let px = origin + bank.end + 14.0;
    let pb = Rect::new(px - 9.0, ly.y(HANDLE_0DB) - 9.0, 18.0, 18.0);
    if px < area.right() + 10.0 && (!s.fl_aero || mx::view(s) != mx::WIDE || pb.right() <= area.right()) {
        let hov = ui.hit(if docks.is_empty() { pb } else { pb.intersect(&area) }, Action::Mix(MHit::Add), "Add more tracks");
        if aero_wide {
            let tint = if hov { os_ui::aero::lime(ui.c) } else { os_ui::aero::ICE };
            os_ui::aero::glass(ui.c, pb, tint, 5.);
            icons::draw(ui.c, Icon::Plus, pb.inset(3.), os_theme::fl_aero::INK);
        } else {
            if hov && lemon {
                ui.c.fill_rrect(pb, lk::r_btn(ui.t), ui.t.button_hi);
            } else if hov {
                ui.c.stroke_rrect(pb, 3.0, 1.0, ui.t.h(0xf09a28));
            }
            icons::draw(ui.c, Icon::Plus, pb.inset(3.0), if hov { ui.t.tx(0xffffff) } else { ui.t.tx(0x9aa1a5) });
        }
    }
    ui.c.pop_clip();
    let mut master = Ly::for_state(r, s);
    if mx::view(s) == crate::rack_mixer::VIEW {
        master.balance = ly.rack_balance(s, bottom).1;
    }
    strip(ui, s, 0, master_x, bottom, f, &master, bank.master_gap > 0.0, &shortcuts, smooth_rows);

    for &(track, section, bounds) in &docks.dividers {
        if !mx::track_visible_in_filter(s, track) { continue; }
        let divider = Rect::new(bounds.x, top, bounds.w, divider_height);
        section_divider(ui, s, track, Some(section), divider, bounds, 0.0);
    }
    for &(track, bounds) in &docks.fixed {
        if !mx::track_visible_in_filter(s, track) { continue; }
        ui.c.push_clip(bounds);
        ui.part(crate::app::Seg::MixerStrip(track), bounds, |ui| {
            ui.clip_hit_rect(bounds, |ui| strip(ui, s, track, bounds.x, bottom, f, &ly, true, &shortcuts, smooth_rows));
            if crate::workspace_visibility::shown(mx::MIXER_DOCK_VISIBILITY) {
                ui.c.fill_cell(Rect::new(bounds.x + 2.0, header_top, (bounds.w - 4.0).max(0.0), 2.0 / ui.c.scale), ui.t.accent);
            }
        });
        ui.c.pop_clip();
    }

    if crate::workspace_visibility::shown("visible_mixer-cables") {
        cables(ui, s, strips, bottom, &bank, &docks, aero_compact);
    } else {
        s.cables.borrow_mut().clear();
    }

    // Catch every footer click after strip and cable hits, including below the handle.
    let footer_y = if aero_compact { bottom - aero::FOOTER }
        else if polish_full(s) { card_bottom } else { bottom - 26.0 };
    let footer = Rect::new(strips.x, footer_y, strips.w, bottom - footer_y);
    ui.hit(footer, Action::Swallow, "Mixer scroll area");
    let sb = Rect::new(area.x, footer.y, area.w, footer.h);
    ui.live(Live::MixerScroll, if docks.is_empty() { area.union(&sb) } else { strips.union(&sb) });
    if hardware_finish(ui, s) {
        let lane = Rect::new(strips.x, bottom - HARDWARE_FOOTER, strips.w, HARDWARE_FOOTER);
        ui.c.fill_cell(lane, Color::rgb(0x252728));
        ui.c.fill_cell(Rect::new(lane.x, lane.y, lane.w, 1.0 / ui.c.scale), Color::rgb(0x555752));
        super::mixer_footer_scrollbar(ui, sb, scroll, area.w, bank.end + width, lane.y, super::MixerFooter::Hardware);
    } else if ui.c.graphite {
        let baseline = if polish_full(s) { card_bottom } else { bottom - 3. };
        let style = if polish_full(s) { super::MixerFooter::Clean } else { super::MixerFooter::Underline };
        super::mixer_footer_scrollbar(ui, sb, scroll, area.w, bank.end + width, baseline, style);
    } else {
        crate::views::scrollbar(ui, sb, false, scroll, area.w, bank.end + width, crate::app::Scroll::MixerX);
    }

    if panel_w>0. {ui.part(crate::app::Seg::MixerInspector, inspector, |ui| {
        if !crate::strip_layout::inspector(ui, s, inspector) {
            slot_panel(ui, s, inspector, title_right);
        }
    });}
    if !s.vintage_2005 {
        mixer_title_rule(ui, full_title, client.y);
    }
    window_buttons(ui, Win::Mixer, buttons_x, full_title.y, ui.t.tx(0xd4dade), ui.t.tx(0xffffff));
    if let Some(picker) = size_picker {
        let hover = ui.hit(picker, Action::Mix(MHit::Layout), "Full Mixer size");
        os_ui::kit::combo(ui.c, ui.t, picker, crate::prefs::language::Language::current().text(mx::full_size(s).0), Font::new(12), os_ui::kit::State::hover(hover));
    }
    resize_zones(ui, s, Win::Mixer, outer);
}

/// The routing cables (spec: ui/mixer.md §5): one from the current track's ⬇ into each of its send knobs, sagging
/// and swinging (crate::cable). Sockets on strips scrolled out of view still hold their cable's end.
fn cables(ui: &mut Ui, s: &State, strips: Rect, bottom: f32, bank: &InsertBank, docks: &traditional::DockedBanks, compact: bool) {
    let area = docks.center;
    let width = channel_width(s, 0);
    let origin = bank.origin(s, area, width);
    let socket_x = |n: u16| match n {
        0 => pixel_grid(s, strips.x) + width / 2.0,
        n => docks.track(n).map_or_else(|| origin + bank.get(n).map_or(0.0, InsertSlot::center), |rect| rect.cx()),
    };
    let fixed = |n| n == 0 || docks.track(n).is_some();
    let tail = bank.clipped_tail(s, area, origin);
    let shows = |n| fixed(n) || (Some(n) != tail && bank.shows_track(n));
    let clip = |n| if n == 0 { strips } else { docks.track(n).unwrap_or(area) };
    // Each cable is plugged in under the middle of its ⬇ and its knob, which are drawn again over the cables' ends.
    let hardware = hardware_finish(ui, s);
    let q = if mx::view(s) == mx::WIDE { mx::full_size(s).2 } else { 1. };
    let (ay, ky) = routing_centers(bottom, q, hardware, compact);
    let cur = s.selected_mixer;
    if !shows(cur) {
        s.cables.borrow_mut().clear();
        return;
    }
    let from = (socket_x(cur), ay);
    let mut sends: Vec<_> = mx::track(s, cur).into_iter().flat_map(|source| source.routes.iter().copied())
        .filter(|&n| n != cur && shows(n))
        .filter_map(|n| Some((n, mx::send(s, cur, n)?))).collect();
    // Keep the existing draw order, including for projects with unordered or repeated destinations.
    sends.sort_unstable_by_key(|&(n, _)| n);
    sends.dedup_by_key(|send| send.0);
    if sends.iter().any(|&(n, _)| cur == 0 || n == 0) {
        master_cable_scroll_region(ui, s, strips, area, bottom);
    }
    if s.vintage_2005 {
        s.cables.borrow_mut().clear();
        if crate::workspace_visibility::shown("visible_mixer-cables") {
            for &(n,level) in &sends {
                ui.c.push_clip(if cur==0 || n==0 {strips}else{area});
                crate::vintage::cable(ui.c,from,(socket_x(n),ky),bottom - 10.0,if level>0. {ui.t.accent}else{ui.t.text_dim});
                ui.c.pop_clip();
            }
        }
        if !sends.is_empty() && crate::workspace_visibility::shown("visible_mixer-cables") {
            ui.c.push_clip(if cur==0 {strips}else{area});
            down_arrow(ui,s,from.0,ay);ui.c.pop_clip();
            for &(n,level) in &sends {
                ui.c.push_clip(if n==0 {strips}else{area});
                send_knob(ui,s,n,socket_x(n),ky,level);ui.c.pop_clip();
            }
        }
        return;
    }
    let ink = routing_ink(ui, s);
    let mut cables = s.cables.borrow_mut();
    cables.begin(cur);
    for &(n, level) in &sends {
        // A send at zero is dimmed, as its knob.
        let col = if level <= 0.0 { ink.mix(ui.t.s(0x26292b), 0.65) } else { ink };
        cables.connect(n, from, (socket_x(n), ky), fixed(cur) || fixed(n), col);
    }
    cables.end();
    if hardware && !ui.c.visible(Rect::new(strips.x, bottom - 72., strips.w, 72.)) { return; }
    // Cables between inserts are clipped where the inserts scroll; those into the master are not.
    let mut deck_points = Vec::new();
    for (master, pts, col) in cables.each() {
        ui.c.push_clip(if master { strips } else { area });
        if compact {
            original::fit_cable(pts, bottom - aero::deck_height(q) + 2., bottom - aero::FOOTER - 2., &mut deck_points);
            ui.c.rounded_polyline(&deck_points, 3.2, Color::rgb(0x155f7e));
            ui.c.rounded_polyline(&deck_points, 1.8, col);
        } else if hardware {
            original::fit_cable(pts, bottom - 55., bottom - HARDWARE_FOOTER - 4., &mut deck_points);
            ui.c.rounded_polyline(&deck_points, 3.2, Color::rgb(0x1b262b));
            ui.c.rounded_polyline(&deck_points, 1.6, col);
        } else {
            // However short the mixer is, a cable hangs inside it.
            original::fit_cable(pts, f32::NEG_INFINITY, bottom - 4.0, &mut deck_points);
            ui.c.polyline(&deck_points, 2.0, col);
        }
        ui.c.pop_clip();
    }
    drop(cables);
    if sends.is_empty() {
        return;
    }
    ui.c.push_clip(clip(cur));
    ui.clip_hit_rect(clip(cur), |ui| down_arrow(ui, s, from.0, ay));
    ui.c.pop_clip();
    for (n, level) in sends {
        ui.c.push_clip(clip(n));
        ui.clip_hit_rect(clip(n), |ui| send_knob(ui, s, n, socket_x(n), ky, level));
        ui.c.pop_clip();
    }
}

/// Master cables can cross the fixed strip and gutter. Vintage cables stay in the routing deck.
fn master_cable_scroll_region(ui: &mut Ui, s: &State, strips: Rect, inserts: Rect, bottom: f32) {
    let top = if hardware_finish(ui, s) { strips.y.max(bottom - ROUTING_DECK_H) }
        else if s.vintage_2005 { strips.y.max(bottom - 56.0) } else { strips.y };
    ui.live(Live::MixerScroll, Rect::new(strips.x, top, inserts.x - strips.x, bottom - top));
}

const HEADER_CONTROL_HEIGHT: f32 = 19.0;
const OUTLINED_HEADER_HEIGHT: f32 = 16.0;

fn header_control(x: f32, top: f32, width: f32, bar_height: f32, scale: f32) -> Rect {
    super::centered_title_control(Rect::new(x, top, width, bar_height), HEADER_CONTROL_HEIGHT, scale)
}

fn primary_header_actions(ui: &mut Ui, s: &State, bar: Rect, attached: bool, centered: bool) -> (f32, Option<f32>) {
    const MIN_WIDTH: f32 = 44.0;
    let scale = ui.c.scale;
    let gap = (if s.studio && !centered { 4.0 } else { 6.0 } * scale).round() / scale;
    let active = s.project.analog_console.enabled;
    let language = crate::prefs::language::Language::current();
    let desk = if active { crate::analog_console::desk_name(&s.project) } else { language.text("Console") };
    let console_label = format!("{desk} ▾");
    let refined = !centered && (traditional::refined(s) || ui.c.graphite);
    let mut buttons = [
        (language.text(if attached { "Detach from Arranger" } else { "Attach to Arranger" }),
         language.text(if attached { "Detach" } else { "Attach" }), MHit::AttachPlaylist, attached, crate::attached_mixer::BUTTON_VISIBILITY),
        (language.text("Mix Assistant"), language.text("Mix"), MHit::MixAssistant, false, crate::mix_assistant::VISIBILITY),
        (console_label.as_str(), language.text("Console"), MHit::AnalogConsole, active, crate::analog_console::VISIBILITY),
    ].into_iter().filter(|button| crate::workspace_visibility::shown(button.4)).collect::<Vec<_>>();
    let capacity = ((bar.w + gap) / (MIN_WIDTH + gap)).floor() as usize;
    buttons.truncate(capacity);
    if buttons.is_empty() { return (bar.x, None); }
    let gaps = gap * (buttons.len() - 1) as f32;
    let available = (bar.w - gaps) / buttons.len() as f32;
    let labels = buttons.iter().filter(|b| !header_uses_icon(b.2));
    let full_padding = if refined { 13.0 } else { 24.0 };
    let full = labels.clone().map(|b| ui.c.text_width(Font::new(11), b.0) + full_padding).fold(MIN_WIDTH, f32::max);
    let studio_tight = s.studio && !centered && mx::view(s) == mx::WIDE && bar.w < 680.0;
    let compact = full > available || studio_tight;
    let width = if compact {
        labels.map(|b| ui.c.text_width(Font::new(11), b.1) + if studio_tight { 12.0 } else { 16.0 }).fold(MIN_WIDTH, f32::max).min(available)
    } else {
        full.max(MIN_WIDTH)
    };
    let width = (width * scale).floor() / scale;
    let total = width * buttons.len() as f32 + gaps;
    let start = if centered { bar.cx() - total / 2.0 } else { bar.x };
    for (i, (label, short, action, on, _)) in buttons.into_iter().enumerate() {
        let x = start + i as f32 * (width + gap);
        let rect = if refined {
            super::centered_title_control(Rect::new(x, bar.y, width, bar.h), OUTLINED_HEADER_HEIGHT, scale)
        } else {
            header_control(x, bar.y, width, bar.h, scale)
        };
        let label = if compact { short } else { label };
        if attached || refined {
            attached_header_button(ui, rect, label, action, on, refined);
        } else {
            attached_button(ui, rect, label, Action::Mix(action), on);
        }
    }
    (start + total, Some(width))
}

fn attached_header_button(ui: &mut Ui, r: Rect, label: &str, action: MHit, on: bool, outlined: bool) {
    let scale = ui.c.scale;
    let x = (r.x * scale).round() / scale;
    let right = (r.right() * scale).round() / scale;
    let r = Rect::new(x, r.y, right - x, r.h);
    let command = Action::Mix(action);
    let pressed = ui.down(r, &command);
    let hint = match action {
        MHit::AttachPlaylist if on => "Detach from Arranger",
        MHit::AttachPlaylist => "Attach to Arranger",
        MHit::MixAssistant => "Mix Assistant",
        MHit::AnalogConsole => "Analog Console",
        _ => label,
    };
    let hover = ui.hit(r, command, hint.to_owned());
    let t = ui.t;
    let base = os_theme::chrome::Chrome::MixerAction.or(t, t.track_header.mix(t.inspector_panel, 0.5));
    let hover_face = os_theme::chrome::Chrome::MixerActionHover.or(t, base.mix(t.text_dim, 0.07));
    let pressed_face = os_theme::chrome::Chrome::MixerActionPressed.or(t, base.mix(t.text_dim, 0.12));
    let face = if pressed { pressed_face } else if hover { hover_face } else { base };
    let edge_color = os_theme::chrome::Chrome::MixerActionEdge.or(t, base.mix(t.text, 0.29));
    if outlined && t.style.graphite {
        os_ui::kit::bordered(ui.c, r, 0., edge_color, face);
    } else if outlined {
        let edge = 1.0 / scale;
        ui.c.fill_rrect_matched(r, 3.2, edge_color);
        ui.c.fill_rrect_matched(r.inset(edge), (3.2 - edge).max(0.0), face);
    } else {
        ui.c.fill_rrect(r, 2.0, face);
    }
    let ink = if on && action == MHit::AnalogConsole { t.accent } else { os_theme::chrome::Chrome::MixerActionInk.or(t, t.text) };
    let ink = os_ui::kit::button_ink_on(face, ink);
    if header_uses_icon(action) {
        header_action_icon(ui.c, r, action, on, ink, face);
    } else {
        ui.c.text_center(Font::new(11), r, ink, label);
    }
}

fn header_uses_icon(hit: MHit) -> bool {
    mx::header_appearance(hit).is_some_and(|style| crate::prefs::index(style) == 1)
}

fn header_action_icon(c: &mut os_ui::Canvas, button: Rect, hit: MHit, active: bool, ink: Color, face: Color) {
    let (x, y) = (button.cx(), button.cy());
    match hit {
        MHit::AttachPlaylist => {
            // Playlist lanes and an arrow between the docked and floating positions.
            c.stroke_rrect(Rect::new(x - 9., y - 5.5, 9.5, 11.), 1.5, 1.1, ink);
            for row in [-2.5, 0., 2.5] {
                c.line(x - 7., y + row, x - 2., y + row, 1., ink);
            }
            let direction = if active { 1. } else { -1. };
            let tip = x + 5. + direction * 3.5;
            let tail = x + 5. - direction * 3.5;
            c.line(tail, y, tip, y, 1.3, ink);
            c.polyline(&[(tip - direction * 2.8, y - 2.8), (tip, y), (tip - direction * 2.8, y + 2.8)], 1.3, ink);
        }
        MHit::MixAssistant => {
            c.polyline(&[(x - 8., y + 2.5), (x - 5., y + 2.5), (x - 3., y - 2.),
                (x - 0.5, y + 4.), (x + 1.5, y + 1.5), (x + 4., y + 1.5)], 1.3, ink);
            c.fill_polygon(&[(x + 5., y - 6.), (x + 6.2, y - 3.2), (x + 9., y - 2.),
                (x + 6.2, y - 0.8), (x + 5., y + 2.), (x + 3.8, y - 0.8),
                (x + 1., y - 2.), (x + 3.8, y - 3.2)], ink);
        }
        MHit::AnalogConsole => {
            for (offset, gain) in [(-8., -2.), (-3., 1.5), (2., -1.)] {
                let col = x + offset;
                c.line(col, y - 5.5, col, y + 5.5, 1.2, ink);
                let cap = Rect::new(col - 1.8, y + gain - 1.3, 3.6, 2.6);
                if active {
                    c.fill_rrect(cap, 0.6, ink);
                } else {
                    c.fill_rrect(cap, 0.6, face);
                    c.stroke_rrect(cap, 0.6, 0.9, ink);
                }
            }
            c.polyline(&[(x + 5., y + 0.5), (x + 7.5, y + 3.), (x + 10., y + 0.5)], 1.15, ink);
        }
        _ => {}
    }
}

fn title_tools(ui: &mut Ui, s: &State, r: Rect, right: f32) -> (f32, Option<f32>) {
    let language = crate::prefs::language::Language::current();
    let lead = if aero::available(s, r.h) && right - r.x >= 154. {
        let icon_only = right - r.x <= 225.;
        let caption=if right-r.x>660. && !mx::inspector_left(s) {
            let label=crate::prefs::language::Language::current().text("Mixer");
            let r=Rect::new(r.x+5.,r.y,66.,TITLE_H);
            let font=ui.c.fit_font(Font::new(16).bold(),label,r.w);
            ui.c.text_center(font,r,ui.t.text,label);
            72.
        } else {0.};
        let width = if icon_only { 20. } else { 74. };
        let button = header_control(r.x + caption + 5., r.y, width, TITLE_H, ui.c.scale);
        let detailed = !aero::active(s, r.h);
        let hover = ui.hit(button, Action::Mix(MHit::AeroDetails),
            "Switch between the compact ML Aero mixer and all channel controls");
        os_ui::aero::glass(ui.c, button, if hover {os_ui::aero::SKY} else {os_ui::aero::ICE}, 5.);
        if icon_only {
            icons::draw(ui.c, if detailed { Icon::ArrowUp } else { Icon::ArrowDown }, button.inset(2.), ui.t.text);
        } else {
            ui.c.text_center(Font::new(12).bold(), button, ui.t.text, language.text(if detailed {"Compact"} else {"Details"}));
        }
        width + 8. + caption
    } else if ui.c.ml_smooth && right-r.x>515. {60.}else{0.};
    if lead>0. && ui.c.ml_smooth {
        ui.c.text(Font::new(12).bold(),r.x+10.,r.y+3.,ui.t.text,language.text("Mixer"));
        ui.c.fill_cell(Rect::new(r.x+lead-3.,r.y+4.,1.,15.),ui.t.window_border);
    }
    let r=Rect::new(r.x+lead,r.y,r.w-lead,r.h);
    let mut next = r.x + 132.0;
    let count = mx::selected(s).len();
    if count > 1 && next + 50.0 <= right && crate::workspace_visibility::shown(mx::SOLO_BUTTON_VISIBILITY) {
        let button = header_control(next, r.y, 48.0, TITLE_H, ui.c.scale);
        next = attached_button(ui, button, language.text("Solo"), Action::Mix(MHit::SoloSelection), s.mixer.solo.is_some()).right() + 8.0;
    }
    let filter_reserve = if s.studio && mx::view(s) == mx::WIDE && count <= 1 && right - next >= 34.0 { 34.0 } else { 0.0 };
    let bar = Rect::new(next, r.y, (right - next - filter_reserve).max(0.0), TITLE_H);
    let (end, button_width) = primary_header_actions(ui, s, bar, crate::attached_mixer::active(s), false);
    next = end + if button_width.is_some() { 8.0 } else { 0.0 };
    if count > 1 {
        let label = language.text("{count} tracks selected").replace("{count}", &count.to_string());
        let label_w = (ui.c.text_width(Font::new(12), &label) + 10.0).min((right - next - if s.studio { 30.0 } else { 5.0 }).max(0.0));
        ui.c.text_clip(Font::new(12), next, r.y + 3.0, label_w, ui.t.accent, &label);
        if s.studio && mx::view(s) == mx::WIDE {
            next = studio_filter_overflow_button(ui, s, next + label_w + 4.0, r.y, TITLE_H, right, true);
        }
    } else if s.studio && mx::view(s) == mx::WIDE {
        next = studio_filter_bar(ui, s, next, r.y, TITLE_H, right);
    }
    let y = r.y + 11.5;
    let ob = Rect::new(r.x + 3.0, y - 9.0, 16.0, 18.0);
    let hov = ui.hit(ob, Action::Mix(MHit::Options), "Mixer options");
    chevron(ui, r.x + 11.0, y, true, if hov { ui.t.tx(0xffffff) } else { ui.t.tx(0xc4ccd0) });
    let pb = Rect::new(r.x + 27.0, y - 8.0, 16.0, 16.0);
    let hov = ui.hit(pb, Action::Mix(MHit::AddAfter), "Add a new track after the selected track");
    icons::draw(ui.c, Icon::Plus, pb.inset(1.0), if hov { ui.t.tx(0xffffff) } else { ui.t.tx(0xc4ccd0) });
    for (i, mode, label) in [(0, mx::WIDE, "Full mixer view"), (1, mx::TRADITIONAL+s.mixer.traditional_layout, "Traditional FL-style mixer view"),(2,crate::rack_mixer::VIEW,"Channel Strip mixer view")] {
        if s.vintage_2005 && mode == crate::rack_mixer::VIEW { continue; }
        let mode = if s.vintage_2005 && mode >= mx::TRADITIONAL { mx::TRADITIONAL } else { mode };
        let b=Rect::new(r.x+50.0+i as f32*26.0,y-9.0,23.0,18.0);
        let hover=ui.hit(b,Action::Mix(MHit::View(mode)),label);
        let active=mx::view(s)==mode;
        ui.c.fill_rrect(b,3.0,if active {ui.t.accent} else if hover {ui.t.button_hi} else {ui.t.s(0x292f32)});
        let ink=if active {ui.t.s(0x182024)} else {ui.t.text};
        let (columns, width) = match mode {
            crate::rack_mixer::VIEW => (1, 7.0),
            mx::TRADITIONAL.. => (3, 4.0),
            _ => (2, 7.0),
        };
        mixer_view_icon(ui.c, b, columns, width, ink);
    }
    (next, button_width)
}

fn studio_filter_overflow_button(ui: &mut Ui, s: &State, x: f32, y: f32, h: f32, right: f32, highlight_any: bool) -> f32 {
    let w = 22.0;
    if x + w > right { return x; }
    let bh = 18.0_f32.min(h - 2.0).max(14.0);
    let r = Rect::new(x, y + (h - bh) * 0.5, w, bh);
    let hov = ui.hit(r, Action::Mix(MHit::FilterOverflow), "Mixer views, filters, and Sends on Faders");
    let send_lit = s.mixer.sends_on_faders;
    let active = highlight_any && (send_lit || s.mixer.scope != mx::ViewScope::All || s.mixer.channel_filter.is_some());
    let fill = if send_lit && highlight_any {
        Color::rgb(0xe8a33a)
    } else if active {
        ui.t.accent
    } else if hov {
        ui.t.button_hi
    } else {
        ui.t.button
    };
    let ink = if active { os_theme::design::ink_on(fill) } else { ui.t.text };
    ui.c.fill_rrect(r, 3.0, fill);
    chevron(ui, r.cx(), r.cy(), true, ink);
    x + w + 2.0
}

pub(super) fn studio_filter_bar(ui: &mut Ui, s: &State, mut x: f32, y: f32, h: f32, right: f32) -> f32 {
    if !s.studio { return x; }
    let language = crate::prefs::language::Language::current();
    let font = Font::new(11);
    let cy = y + h * 0.5;
    let bh = 18.0_f32.min(h - 2.0).max(14.0);
    let by = cy - bh * 0.5;
    let items: [(Option<mx::ViewScope>, bool, Option<mx::ChannelFilter>, &str, &str, bool); 7] = [
        (Some(mx::ViewScope::Single), false, None, "Single", "Show the selected track and its routing", false),
        (Some(mx::ViewScope::Tracks), false, None, "Tracks", "Show mixer tracks assigned to channels or inputs", false),
        (Some(mx::ViewScope::All), false, None, "All", "Show all mixer tracks", false),
        (None, true, None, "Sends", "Sends on Faders: adjust sends from the selected track on destination faders", true),
        (None, false, Some(mx::ChannelFilter::Audio), "Audio", "Filter audio and input tracks", false),
        (None, false, Some(mx::ChannelFilter::Inst), "Inst", "Filter instrument tracks", false),
        (None, false, Some(mx::ChannelFilter::Bus), "Bus", "Filter bus tracks receiving routed signal", false),
    ];
    let widths: [f32; 7] = items.map(|it| (ui.c.text_width(font, language.text(it.3)) + 8.0).ceil());
    let total: f32 = widths.iter().enumerate().map(|(i, &w)| {
        w + 2.0 + if i == 2 || i == 3 { 3.0 } else { 0.0 }
    }).sum();
    let needs_overflow = x + total > right;
    // Reserve 2 px pill advance + 2 px gap + 22 px button + 2 px margin so `▸` always fits on every OS/font.
    let limit = if needs_overflow { right - 28.0 } else { right };
    let mut hidden_active = false;
    let mut clipped = false;
    for (i, &(scope, sends, filter, label, tip, send_tint)) in items.iter().enumerate() {
        let gap_before = if i == 3 || i == 4 { 3.0 } else { 0.0 };
        let w = widths[i];
        let on = scope.is_some_and(|sc| s.mixer.scope == sc)
            || (sends && s.mixer.sends_on_faders)
            || filter.is_some_and(|f| s.mixer.channel_filter == Some(f));
        if clipped || x + gap_before + w > limit {
            clipped = true;
            if on && (sends || filter.is_some() || scope.is_some_and(|sc| sc != mx::ViewScope::All)) {
                hidden_active = true;
            }
            continue;
        }
        x += gap_before;
        let action = if let Some(sc) = scope {
            Action::Mix(MHit::Scope(sc))
        } else if sends {
            Action::Mix(MHit::SendsOnFaders)
        } else {
            Action::Mix(MHit::Filter(filter.unwrap_or(mx::ChannelFilter::Audio)))
        };
        let r = Rect::new(x, by, w, bh);
        let hov = ui.hit(r, action, tip);
        let fill = if on {
            if send_tint { Color::rgb(0xe8a33a) } else { ui.t.accent }
        } else if hov {
            ui.t.button_hi
        } else {
            ui.t.button
        };
        let ink = if on { os_theme::design::ink_on(fill) } else { ui.t.text };
        ui.c.fill_rrect(r, 3.0, fill);
        ui.c.text_center(font, r, ink, language.text(label));
        x += w + 2.0;
    }
    if needs_overflow {
        x = studio_filter_overflow_button(ui, s, x + 2.0, y, h, right, hidden_active);
    }
    x
}

fn mixer_view_icon(c: &mut os_ui::Canvas, button: Rect, columns: usize, width: f32, ink: Color) {
    // Snap the outlines and controls to the same device-pixel grid.
    let scale = c.scale;
    let edge = scale.round().max(1.0);
    let width = (width * scale).round().max(2.0 * edge + 1.0);
    let height = (12.0 * scale).round();
    let gap = (2.0 * scale).round();
    let total = columns as f32 * width + (columns - 1) as f32 * gap;
    let left = (button.cx() * scale - total / 2.0).round();
    let top = (button.cy() * scale - height / 2.0).round();
    let mut fill = |x: f32, y: f32, w: f32, h: f32| {
        c.fill_cell(Rect::new((left + x) / scale, (top + y) / scale, w / scale, h / scale), ink);
    };
    let inner_width = width - 2.0 * edge;
    for col in 0..columns {
        let x = col as f32 * (width + gap);
        for y in [0.0, height - edge] {
            fill(x, y, width, edge);
        }
        for side in [x, x + width - edge] {
            fill(side, edge, edge, height - 2.0 * edge);
        }
        if columns == 1 {
            // A single console module with three knobs and a fader cap.
            let control_y = |step: f32| (height * step / 5.0 - edge / 2.0).round();
            let knob_x = ((width - edge) / 2.0).round();
            for step in [1.0, 2.0, 3.0] {
                fill(knob_x, control_y(step), edge, edge);
            }
            // Use equal pixel margins on both sides of the fader cap.
            let inset = ((width - 3.0 * scale) / 2.0).round().max(edge);
            fill(inset, control_y(4.0), width - 2.0 * inset, edge);
        } else {
            fill(x + edge, ((height - edge) / 2.0).round(), inner_width, edge);
        }
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u32;
    Color::rgb(ch(a.r, b.r) << 16 | ch(a.g, b.g) << 8 | ch(a.b, b.b))
}

fn shade(c: Color, k: f32) -> Color {
    mix(Color::rgb(0), c, k)
}

/// One meter bar (spec: ui/mixer.md §9, measured from FL): the colour depends on the height, not on the level: green up
/// to "Yellow from", yellow-orange up to "Red from", red above; each zone is a slight vertical gradient. The outer
/// columns are darker, the next ones a touch lighter; a 1 px dark cap sits on the top and the peak-hold line is a
/// 1 px orange line. `ys` maps a level to y; `bottom` is the bar's foot.
#[allow(clippy::too_many_arguments)]
fn analog_vu(ui: &mut Ui, r: Rect, levels: [f32; 2], clipped: bool, selected: bool) {
    let ink = Color::rgb(0x302c24);
    let red = Color::rgb(0xa13d2d);
    ui.c.fill_rrect(r.outset(2.0), 5.0, Color::rgb(0x101213));
    ui.c.stroke_rrect(r.outset(1.0), 4.0, 1.0, if selected { ui.t.accent } else { Color::rgb(0x55534a) });
    ui.c.push_clip(r);
    ui.c.fill_rect(r, Color::rgb(0xe8d9af));
    for row in 0..r.h.ceil() as usize {
        let color = Color::rgb(0xf6e9bf).mix(Color::rgb(0xd8c89c), row as f32 / r.h);
        // Overlap rows on an opaque base: fractional DPI must not expose dark seams.
        ui.c.fill_rect(Rect::new(r.x, r.y + row as f32, r.w, 2.0), color);
    }
    let cx = r.cx();
    let cy = r.bottom() - 13.0;
    let radius = (r.w * 0.40).min(r.h * 0.78);
    let point = |fraction: f32, radius: f32| {
        let angle = (-150.0 + 120.0 * fraction) * PI / 180.0;
        (cx + radius * angle.cos(), cy + radius * angle.sin())
    };
    for i in 0..70 {
        let a = i as f32 / 70.0;
        let b = (i + 1) as f32 / 70.0;
        let (x0, y0) = point(a, radius);
        let (x1, y1) = point(b, radius);
        ui.c.line(x0, y0, x1, y1, if a > meters::vu_fraction(0.0) { 2.5 } else { 1.0 }, if a > meters::vu_fraction(0.0) { red } else { ink });
    }
    for db in [-20.0, -10.0, -7.0, -5.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0] {
        let f = meters::vu_fraction(db);
        let major = matches!(db, -20.0 | -5.0 | 0.0 | 3.0);
        let (x0, y0) = point(f, radius - if major { 6.0 } else { 3.5 });
        let (x1, y1) = point(f, radius);
        let color = if db > 0.0 { red } else { ink };
        ui.c.line(x0, y0, x1, y1, 1.0, color);
        if major && r.h > 48.0 {
            let (x, y) = point(f, radius + 8.0);
            let x = x.clamp(r.x + 9.0, r.right() - 9.0);
            let label = if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") };
            ui.c.text_center(Font::new(9), Rect::new(x - 9.0, y - 5.0, 18.0, 10.0), color, &label);
        }
    }
    ui.c.text_center(Font::new(12), Rect::new(cx - 15.0, cy - 26.0, 30.0, 14.0), ink, "VU");
    // Combine rectified, smoothed stereo levels; anti-phase audio cannot cancel.
    let level = (levels[0] + levels[1]) * 0.5;
    let (x, y) = point(meters::vu_fraction(meters::vu_db(level)), radius - 2.0);
    ui.c.line(cx + 1.0, cy + 1.0, x + 1.0, y + 1.0, 1.5, Color::rgb(0x8c805f).with_alpha(100));
    ui.c.line(cx, cy, x, y, 1.3, ink);
    ui.c.fill_circle(cx, cy, 3.5, ink);
    ui.c.fill_circle(cx, cy, 1.5, Color::rgb(0x84795b));
    ui.c.fill_circle(r.right() - 7.0, r.bottom() - 7.0, 2.5, if clipped { Color::rgb(0xf44030) } else { Color::rgb(0x685743) });
    ui.c.fill_polygon(&[(r.x, r.y), (r.right(), r.y), (r.right(), r.y + r.h * 0.15), (r.x, r.y + r.h * 0.38)], Color::rgb(0xffffff).with_alpha(26));
    ui.c.stroke_rrect(r.inset(0.8), 2.0, 1.0, Color::rgb(0xffffff).with_alpha(75));
    ui.c.pop_clip();
}

fn vu_bar(ui: &mut Ui, r: Rect, amplitude: f32) {
    let height = meters::vu_fraction(meters::vu_db(amplitude)) * r.h;
    let zero = meters::vu_fraction(0.0) * r.h;
    ui.c.fill_rect(Rect::new(r.x, r.bottom() - height.min(zero), r.w, height.min(zero)), ui.t.a(0xd6c16e));
    if height > zero {
        ui.c.fill_rect(Rect::new(r.x, r.bottom() - height, r.w, height - zero), ui.t.a(0xd87848));
    }
}

struct MeterPaint {
    bands: [(Color, Color); 3],
    cap: Color,
    peak: Color,
    style: os_theme::appearance::TraditionalMeter,
    vintage: bool,
}

impl MeterPaint {
    fn legacy(t: &Palette) -> Self {
        Self {
            bands: if t.style.fl_aero {
                [(t.meter_low,Color::rgb(0x47e319)),(t.meter_high,t.meter_high),(t.meter_clip,t.meter_clip)]
            } else { [
                (t.a(0xa0db40), t.a(0xb6db4d)),
                (Color::rgb(0xeec757), Color::rgb(0xfac050)),
                (t.meter_clip, t.meter_clip),
            ] },
            cap: t.s(0x181c1e),
            peak: t.h(0xe16e2f),
            style: Default::default(),
            vintage: t.style.vintage_2005,
        }
    }

    fn traditional(t: &Palette) -> Self {
        if t.style.vintage_2005 {
            return Self::legacy(t);
        }
        Self {
            bands: [
                (t.trad_meter_low_top, t.trad_meter_low_bottom),
                (t.trad_meter_hot_top, t.trad_meter_hot_bottom),
                (t.trad_meter_clip_top, t.trad_meter_clip_bottom),
            ],
            cap: t.trad_meter_cap,
            peak: t.trad_meter_hold,
            style: t.appearance.traditional_meter,
            vintage: false,
        }
    }
}

fn meter_bar(ui: &mut Ui, x: f32, w: f32, bottom: f32, db: f32, hold: f32, cfg: &meters::Settings, ys: &dyn Fn(f32) -> f32) {
    paint_meter_bar(ui.c, x, w, bottom, db, hold, cfg, ys, &MeterPaint::legacy(ui.t));
}

fn paint_meter_bar(c: &mut os_ui::Canvas, x: f32, w: f32, bottom: f32, db: f32, hold: f32,
    cfg: &meters::Settings, ys: &dyn Fn(f32) -> f32, paint: &MeterPaint,
) {
    use meters::k;
    use os_theme::appearance::PeakMeterFill;
    let full_top = ys(12.0);
    let grad = match paint.style.fill {
        Some(PeakMeterFill::Solid) => 0.0,
        _ => paint.style.gradient.unwrap_or(cfg.v[k::GRADIENT]),
    };
    let edge = paint.style.edge.map(|strength| 1.0 - strength).unwrap_or(cfg.v[k::EDGE]);
    let segments = paint.vintage || paint.style.fill == Some(PeakMeterFill::Segments);
    let [green, yellow, red] = paint.bands;
    let y_yel = ys(cfg.v[k::YELLOW_DB]);
    let y_red = ys(cfg.v[k::RED_DB].max(cfg.v[k::YELLOW_DB]));
    if c.fl_aero {
        let area=Rect::new(x,full_top,w,bottom-full_top);
        let top=if db>meters::SILENT {ys(db)} else {bottom};
        aero::led_rows(c,area,|v|{
            let y=bottom-v*area.h;
            if y<top {return Color::rgb(0x0b5253);}
            let (start,end,(a,b))=if y<=y_red {(full_top,y_red,red)}
                else if y<=y_yel {(y_red,y_yel,yellow)} else {(y_yel,bottom,green)};
            mix(a,b,grad*((y-start)/(end-start).max(1.)).clamp(0.,1.))
        });
    } else if db > meters::SILENT {
        let top = ys(db).min(bottom);
        for (z0, z1, (ct, cb)) in [(y_yel, bottom, green), (y_red, y_yel, yellow), (full_top, y_red, red)] {
            let (a, b) = (top.max(z0), z1.min(bottom));
            if b - a < 0.5 {
                continue;
            }
            // Colours at a and b along the zone's gradient (scaled by the gradient setting).
            let at = |y: f32| mix(ct, mix(ct, cb, grad), (y - z0) / (z1 - z0).max(1.0));
            let (ca, cb2) = (at(a), at(b));
            let r = Rect::new(x, a, w, b - a);
            if c.ml_clear && !segments {
                c.fill_cell(r, ct);
                continue;
            }
            if segments {
                let rows = (bottom - b) / 4.0;
                let mut y = bottom - if paint.vintage { rows.ceil() } else { rows.floor() } * 4.0;
                while y > a {
                    let lo = (y - 3.0).max(a);
                    let hi = y.min(b);
                    if hi > lo {
                        c.fill_rect(Rect::new(x, lo, w, hi - lo), at(hi));
                    }
                    y -= 4.0;
                }
                continue;
            }
            c.fill_rect_gradient(r, ca, cb2, 0.0);
            if w >= 4.0 && edge < 1.0 {
                let hl = |color: Color| mix(color, Color::rgb(0xffffff), 0.04);
                c.fill_rect_gradient(Rect::new(x + 1.0, a, 1.0, b - a), hl(ca), hl(cb2), 0.0);
                c.fill_rect_gradient(Rect::new(x + w - 2.0, a, 1.0, b - a), hl(ca), hl(cb2), 0.0);
                c.fill_rect_gradient(Rect::new(x, a, 1.0, b - a), shade(ca, edge), shade(cb2, edge), 0.0);
                c.fill_rect_gradient(Rect::new(x + w - 1.0, a, 1.0, b - a), shade(ca, edge), shade(cb2, edge), 0.0);
            }
        }
        if paint.style.cap.unwrap_or(cfg.v[k::CAP] >= 0.5) && top - 1.0 > full_top {
            c.fill_rect(Rect::new(x, top - 1.0, w, 1.0), paint.cap);
        }
    }
    let thickness = paint.style.hold_width.unwrap_or(1.0);
    // The theme can override visibility. Peak timing remains controlled by Mixer meter settings.
    if paint.style.hold.unwrap_or(cfg.v[k::HOLD_ON] >= 0.5) && hold > meters::SILENT && thickness > 0.0 {
        let y = ys(hold).clamp(full_top, (bottom - thickness).max(full_top));
        c.fill_rect(Rect::new(x, y, w, thickness), paint.peak);
        if w >= 4.0 && edge < 1.0 {
            let shaded = shade(paint.peak, edge);
            c.fill_rect(Rect::new(x, y, 1.0, thickness), shaded);
            c.fill_rect(Rect::new(x + w - 1.0, y, 1.0, thickness), shaded);
        }
    }
}

fn channel_name_ink(t: &Palette, inherited: Color) -> Color {
    Chrome::MixerName.or(t, Chrome::Text.or(t, inherited))
}

fn channel_number_ink(t: &Palette, inherited: Color, face: Option<Color>) -> Color {
    let ink = Chrome::MixerNumber.or(t, Chrome::Text.or(t, inherited));
    face.map_or(ink, |face| os_ui::kit::button_ink_on(face, ink))
}

fn number_plate(ui: &mut Ui, rect: Rect, tint: Option<Color>) {
    console_skin::plate(ui, rect);
    if matches!(ui.mixer_finish, Finish::CleanModern | Finish::Analog) {
        if let Some(color) = tint {
            ui.c.fill_rrect(rect.inset(1.5), 2., color.with_alpha(62));
        }
    }
}

fn vintage_number(ui: &mut Ui, r: Rect, number: u16) {
    crate::vintage::metal(ui.c, r, Color::rgb(0x5f686d));
    crate::vintage::mixer_digits(ui.c, r, number);
}

/// One strip; `left` is its left edge (44 px pitch). Columns: knobs at +22, meter / fader at +32,
/// name and small controls at +12 (spec §7).
fn strip(ui: &mut Ui, s: &State, n: u16, left: f32, bottom: f32, f: &FrameInfo, ly: &Ly, ends_at_gutter: bool, shortcuts: &Shortcuts, smooth_rows: usize) {
    if aero::active(s, ly.height) {
        return aero::strip(ui, s, n, left, full_header_top(s, ly), bottom);
    }
    if smooth::active(s) {
        return smooth::bank_strip(ui, s, n, left, full_header_top(s, ly), bottom, ly.height, smooth_rows);
    }
    strip_body(ui, s, n, left, bottom, f.active_knob, ly, None, ends_at_gutter, shortcuts);
}

/// Same native renderer in the attached Full view, without redundant navigation.
fn strip_body(ui:&mut Ui,s:&State,n:u16,left:f32,bottom:f32,active:Option<KnobId>,ly:&Ly,attached_width:Option<f32>,ends_at_gutter:bool,shortcuts:&Shortcuts){
    let attached=attached_width.is_some();
    let hardware = !attached && hardware_finish(ui, s);
    let polished = !attached && polish_full(s);
    let card_bottom = if polished && n != 0 { pixel_grid(s, bottom - super::CLEAN_MIXER_FOOTER) } else { bottom };
    let show_meters = crate::workspace_visibility::shown("visible_mixer-meters");
    let full=attached||mx::view(s)==mx::WIDE;
    let vintage_full = full && ui.t.style.vintage_2005;
    let aero_full = s.fl_aero && full && !attached;
    let console=full||mx::view(s)==crate::rack_mixer::VIEW;
    let width=attached_width.unwrap_or_else(||channel_width(s,n));
    let vertical=!attached&&mx::view(s)==crate::rack_mixer::VIEW && n!=0;
    let language = crate::prefs::language::Language::current();
    let t = ui.t;
    let comfortable = vertical && s.mixer.rack_comfortable;
    let track = s.project.mixer.iter().find(|m| m.index == n);
    let console_lamp = track.filter(|track| show_console_lights(s, track));
    let selected = s.selected_mixer == n;
    let also = !selected && mx::is_selected(s, n);
    let kx=left+width/2.;
    // The Studio skin's channel strip: inserts on top, level meter by the fader, M S R at the bottom.
    let logic=channel_strip_look(ui,s) && full && !attached;
    // Its name plate stands at the foot: everything from the pan knob down moves up to make room.
    let up=if logic {26.}else{0.};
    let low=|y:f32|ly.y(y)-up;
    let logic_head_end = ly.y(HEAD_Y0) + 33.;
    let logic_track_y1 = bottom - 128.;
    let logic_room = (logic_track_y1 - logic_head_end).max(0.);
    // When the docked Studio mixer is short, keep controls inside [logic_head_end, logic_track_y1]
    // and drop curve, inserts, stereo controls, fader, boxes, and pan cleanly rather than overlapping.
    // It is short as soon as the fader would be too short for a hand and for its numbers.
    let logic_compact = logic && (low(RING_Y) + 16. > logic_track_y1 || low(PAN_Y) + 15. > logic_track_y1 || logic_track_y1 - low(TRACK_Y0) < 72.);
    let logic_show_pan = !logic_compact || logic_room >= 30.;
    let logic_show_boxes = !logic_compact || logic_room >= 46.;
    let logic_show_fader = !logic_compact || logic_room >= 74.;
    let logic_show_curve = !logic_compact || logic_room >= 164.;
    let logic_inserts_h = if !logic_compact {
        0.
    } else {
        // First the fader, as long as a hand needs it and its numbers can be read; then the inserts.
        let overhead = 46. + 84. + if logic_show_curve { 34. } else { 0. };
        let avail = logic_room - overhead;
        if avail >= 18. { avail.min(69.) } else { 0. }
    };
    let logic_curve_y = logic_head_end + 6.;
    let logic_inserts_y = if logic_show_curve { logic_curve_y + 34. } else { logic_head_end + 4. };
    let logic_mid_top = if logic_inserts_h > 0. {
        logic_inserts_y + logic_inserts_h + 4.
    } else if logic_show_curve {
        logic_curve_y + 34.
    } else {
        logic_head_end + 2.
    };
    let logic_pan_y = logic_mid_top + 15.;
    let logic_boxes_y = logic_pan_y + 17.;
    let logic_fader_top = logic_boxes_y + 17.;
    let (mx,sx)=if logic {(kx+2.,kx-30.)}else if vertical {(kx+3.,(kx-if comfortable {35.}else{29.}).max(left+17.))}else if full {(kx+10.,kx-27.)}else{(kx+10.,kx-10.)};


    // Body and the strip divider.
    // The current strip's body is a shade lighter (measured: 0x26292b vs 0x232527).
    let label = mx::name(s, n).to_ascii_lowercase();
    let bus = !attached && n != 0 && (label.contains("mix") || label.contains("bus"));
    let tint = track.and_then(|m| m.color).map(super::rgb);
    let base = if selected { ui.t.s(0x343c40) } else { ui.t.s(0x292f32) };
    let body = if (ui.c.ml_smooth || ui.c.ml_clear) && selected { t.mixer_strip.shade(0.065) } else if ui.c.graphite { t.mixer_strip } else { tint.map_or(base, |c| mix(base, c, 0.12)) };
    let surface = (full && ui.mixer_finish == Finish::CleanModern && !t.style.neon_3036
        && ui.mixer_skin.uses(crate::mixer_skin::Part::Panel))
        .then(|| ui.mixer_skin.palette(t).skin_panel_face);
    let flat_body = t.appearance.assigned_colors.full_mixer.fill(surface.unwrap_or(t.mixer_strip), tint);
    let header = tint.map_or(ui.t.s(0x343b40), |c| mix(ui.t.s(0x303639), c, 0.24));
    let lemon = super::lemon(ui);
    if logic {
        console_skin::panel(ui, Rect::new(left, ly.y(HEAD_Y0), width, bottom - ly.y(HEAD_Y0) - 16.), body, selected || also);
        if let Some(face) = flat_body {
            let face = if selected || also { face.shade(0.08) } else { face };
            ui.c.fill_rrect(Rect::new(left + 1., ly.y(HEAD_Y0), width - 2., bottom - ly.y(HEAD_Y0) - 16.), 5., face);
        }
    } else if aero_full {
        let y=ly.y(HEAD_Y1)+1.;
        aero::full::strip(ui,Rect::new(left,y,width,card_bottom-y),tint,selected || also);
    } else if s.fl_aero {
        let y=ly.y(HEAD_Y1)+1.;
        let panel=Rect::new(left,y,width,card_bottom-y);
        let tint=flat_body.unwrap_or(body);
        os_ui::aero::panel(ui.c,panel,if selected {tint.mix(t.accent_dim,0.38)} else {tint},6.);
    } else if normal_clean_full(s) && ui.mixer_finish == Finish::CleanModern && flat_body.is_none()
        && !ui.mixer_skin.uses(crate::mixer_skin::Part::Panel) {
        let palette = os_theme::ml_smooth::palette();
        let top = ly.y(HEAD_Y1) + 1.0;
        let panel = Rect::new(left, top, width, bottom - top);
        let face = tint.map_or(palette.mixer_strip, |c| palette.mixer_strip.mix(c, 0.12));
        let face = if selected { face.shade(0.08) } else { face };
        ui.c.fill_cell(panel, palette.mixer_separator);
        ui.c.fill_rect_gradient(panel.inset(1.0), face.shade(0.03), face.shade(-0.06), 0.);
    } else if polished || (ui.c.ml_smooth && attached) {
        let y = ly.y(HEAD_Y1) + 1.0;
        ui.c.fill_cell(Rect::new(left, y, width, card_bottom - y), flat_body.unwrap_or(body));
    } else if (console || t.style.vintage_2005) && flat_body.is_none() {
        // Modern selection is drawn once around the whole strip below.
        let panel = Rect::new(left, ly.y(HEAD_Y1) + 1., width, bottom - ly.y(HEAD_Y1) - 1.);
        console_skin::panel(ui, panel, body, selected && !attached && t.style.vintage_2005);
        if normal_clean_full(s) && matches!(ui.mixer_finish, Finish::Original | Finish::Analog)
            && !ui.mixer_skin.uses(crate::mixer_skin::Part::Panel) {
            // Light the existing enamel and grain before painting its legends and controls.
            let light = Color::rgb(0xdcb98a);
            ui.c.fill_rect_gradient(panel.inset(2.), light.with_alpha(if selected { 37 } else { 23 }),
                light.with_alpha(6), 0.);
        }
    } else if lemon {
        // Lemon (spec: ui/lemon-design.md §8): each strip is a rounded card on the dark gap colour.
        let card = Rect::new(left, ly.y(HEAD_Y1) + 1.0, width, bottom - ly.y(HEAD_Y1) - 1.0);
        ui.c.fill_rect(card, ui.t.s(0x131517));
        let side = pixel_grid(s, 1.5);
        ui.c.fill_rrect(Rect::new(card.x + side, card.y + 1.0, card.w - 2.0 * side, card.h - 4.0), lk::r_panel(t), flat_body.unwrap_or(body));
    } else {
        ui.c.fill_rect(Rect::new(left, ly.y(HEAD_Y1) + 1.0, width, bottom - ly.y(HEAD_Y1) - 1.0), flat_body.unwrap_or(body));
        ui.c.fill_rect(Rect::new(left + width - 1.0, ly.y(HEAD_Y1) + 1.0, 1.0, bottom - ly.y(HEAD_Y1) - 1.0), ui.t.s(0x1c1f21));
    }
    // Select from the strip body. Below it, only explicit send controls and the footer take clicks.
    let top = if polished { full_header_top(s, ly) } else { ly.y(HEAD_Y0) };
    let hov = ui.hit(Rect::new(left, top, width, (bottom - ROUTING_DECK_H - top).max(0.)), Action::Mix(MHit::Strip(n)), mx::name(s, n));

    // Header number (insert strips only; the master's "M" sits in the fixed header band).
    if logic {
        let head = ly.y(HEAD_Y0);
        let side = (ly.y(HEAD_Y1) + 1.0 - head - 4.0).clamp(12.0, 28.0);
        let picture = Rect::new(kx - side / 2.0, head + 2.0, side, side);
        let name = mx::name(s, n);
        let drawing = if n == 0 { Picture::Output } else {
            Picture::named(&name).unwrap_or(if mx::receives(s, n) { Picture::Bus } else { Picture::Notes })
        };
        track::tile(ui, picture, drawing, tint, mx::audible(s, n));
        if n != 0 {
            let hr = Rect::new(left, top, width, ly.y(HEAD_Y1) + 1.0 - top);
            ui.live(Live::MixerNumber(n), hr.outset(2.));
            let row = Rect::new(left + 4.0, head + 4.0, picture.x - left - 6.0, 15.0);
            let font = console_font(ui, s, 10);
            let ink = if selected { t.main() } else if also || hov { t.text } else { t.text_faint };
            ui.c.text_center(font, row, channel_number_ink(t, ink, None), &n.to_string());
        }
    } else if n != 0 && !attached {
        let hr = Rect::new(left, top, width, ly.y(HEAD_Y1) + 1.0 - top);
        ui.live(Live::MixerNumber(n), hr.outset(2.));
        if full && t.style.vintage_2005 {
            vintage_number(ui, hr, n);
        } else {
            let header_override = Chrome::MixerHeader.get(t);
            if aero_full {
                aero::full::head(ui,hr,selected || also,tint);
            } else if s.fl_aero {
                os_ui::aero::glass(ui.c,hr,if selected {t.accent_dim} else {t.button},5.);
            } else if let Some(face) = header_override {
                if polished { ui.c.fill_cell(hr, face); } else { ui.c.fill_rect(hr, face); }
            } else if console {
                number_plate(ui, hr, tint);
                if ui.mixer_finish==Finish::Original {
                    original::screw(ui,hr.x+7.,hr.cy());
                    original::screw(ui,hr.right()-7.,hr.cy());
                }
            } else {ui.c.fill_rect(hr,header);}
            let c = if hov { t.tx(0xe1e8eb) } else { t.tx(0x939fa5) };
            if ui.c.graphite && let Some(color) = tint {
                let rail = if polished { Rect::new(hr.x, hr.y, hr.w, 2.0 / ui.c.scale) }
                    else { Rect::new(hr.x + 1.0, hr.y, hr.w - 2.0, 2.0) };
                ui.c.fill_cell(rail, color);
            }
            let ink = if ui.c.graphite { if selected { t.text } else { t.text_dim } } else { channel_number_ink(t, c, header_override) };
            if aero_full { ui.c.text_center(Font::new(14).bold(),hr,t.text,&n.to_string()); }
            else { ui.c.text_center(console_font(ui,s,14), Rect::new(left, ly.y(HEAD_Y0), width, 21.0), ink, &n.to_string()); }
        }
    }

    if vertical {
        let pane=vertical_rect(left,width,ly);
        if flat_body.is_none() {
            console_skin::panel(ui,Rect::new(left,pane.bottom()+1.,width,bottom-pane.bottom()-17.),body,selected && t.style.vintage_2005);
        }
        let deck=Rect::new(kx-(width-8.).min(112.)/2.,low(LED_Y)-10.,(width-8.).min(112.),bottom-low(LED_Y)-8.);
        console_skin::well(ui,deck);
        crate::rack_mixer::paint_slot(ui,s,n,pane);
        crate::rack_mixer::paint_pager(ui,s,n,pane);
        let name=Rect::new(left+3.,pane.bottom()+18.,width-6.,18.);
        ui.live(Live::MixerName(n), name);
        console_skin::plate(ui,name);
        let padding = if width > 110. && ui.mixer_finish == Finish::Original { 11. } else { 3. };
        let font = console_font(ui,s,11);
        let label=crate::channel_icons::label(ui.c,s,n,Rect::new(name.x+padding,name.y,name.w-2.*padding,name.h),channel_name_ink(ui.t,ui.t.text));
        fitted_center(ui.c, font, label,
            channel_name_ink(ui.t, ui.t.text), &mx::name(s,n));
        if width>110. && ui.mixer_finish==Finish::Original {original::screw(ui,name.x+5.,name.cy());original::screw(ui,name.right()-5.,name.cy());}
    } else {
    // Dark head panel (name, LED, pan) with a rounded bottom.
    if console {
        let well = Rect::new(left + 3.0, ly.y(PANEL_Y0) + 2.0, width - 6.0,
            ly.y(PANEL_Y1) - ly.y(PANEL_Y0) + 1.0);
        if aero_full {
            aero::full::insert(ui,well,selected || also);
        } else if s.fl_aero {
            os_ui::aero::panel(ui.c,well,t.mixer_strip,6.);
        } else if ui.c.graphite {
            ui.c.fill_cell(well, t.mixer_strip);
        } else if let Some(color) = surface {
            ui.c.fill_rect(well, flat_body.unwrap_or(color));
        } else {
            console_skin::well(ui, well);
        }
    } else {
        ui.c.fill_rrect(Rect::new(left + 1.0, ly.y(PANEL_Y0), width - 2.0, ly.y(PANEL_Y1) - ly.y(PANEL_Y0)), 9.0, ui.t.s(0x1d1f21));
        ui.c.fill_rect(Rect::new(left + 1.0, ly.y(PANEL_Y0), width - 2.0, 12.0), ui.t.s(0x1d1f21));
    }
    let standard=n!=0 && track.is_some_and(|m|m.channel_layout==0);
    let meter_top = ly.y(METER_Y0) + 4.0;
    let meter_max = if attached {46.} else if vintage_full {
        ((low(LED_Y) - meter_top) * 0.42).clamp(64.0, 210.0)
    } else if full { 64.0 } else { 61.6 };
    let meter_height = (ly.y(METER_Y1) - ly.y(METER_Y0) - ly.balance.offset - 26.0)
        .clamp(38.0, meter_max);
    let meter_height = if ly.balance.offset == 0.0 { meter_height } else {
        (meter_height + ly.balance.offset).max(20.0)
    };
    let meter = Rect::new(left + 6.0, meter_top, width - 12.0, meter_height);
    let meter = if s.fl_aero && full && !attached && n!=0 && !standard {
        // Expand only into space too small to hold the channel control bank.
        let available=ly.y(LED_Y)-meter.y-52.;
        if available-meter.h < 80. { Rect {h:available.max(meter.h),..meter} } else {meter}
    } else {meter};
    let aero_meter=aero_full && !ui.mixer_skin.uses(crate::mixer_skin::Part::Meter);
    let meter = if aero_meter && !standard && show_meters && ly.height>=620. {
        let available=ly.y(LED_Y)-52.-meter.bottom();
        let extra=aero::full::extra_height(available,track.is_some_and(|m|m.is_vocal()));
        Rect {h:meter.h+extra,..meter}
    } else {meter};
    // The Studio skin's strip: the equaliser's curve on top, then the inserts or, when asked for, the VU meter.
    let curve = Rect::new(left+5., if logic_compact { logic_curve_y } else { ly.y(HEAD_Y0)+39. }, width-10., 30.);
    let logic_master_bottom = low(LED_Y) - 6.;
    let logic_master_min_controls = if crate::master_assistant::AVAILABLE { 80. } else { 30. };
    let logic_master_inserts_room = logic_master_bottom - (curve.bottom() + 4.) - 10. - logic_master_min_controls;
    // On a short Studio Master strip, reserve the space below the icon for headphone/Master Assistant
    // controls rather than painting empty curve/insert boxes underneath them.
    let logic_master_has_inserts = !(logic && n == 0) || !logic_compact && logic_master_inserts_room >= 69.;
    let boxed_h = if logic_compact {
        logic_inserts_h
    } else if standard {
        (low(LED_Y)-ly.y(PANEL_Y0)-46.).max(40.)
    } else if logic {
        let room = (low(LED_Y) - 6. - (curve.bottom() + 4. + 8.)).max(0.);
        // The channel's knobs, or the room they would have taken for its effects when they would be too small to turn.
        if n == 0 {
            if logic_master_has_inserts {
                (room - 6.0 * 54.0).clamp(69.0, 155.0).min(logic_master_inserts_room)
            } else {
                0.
            }
        } else if room - 69.0 >= KNOB_ROW * if track.is_some_and(|m| m.is_vocal()) { 8.0 } else { 6.0 } { (room - 6.0 * 54.0).clamp(69.0, 155.0) } else { room }
    } else {
        (ly.y(METER_Y1)-ly.y(METER_Y0)-26.).clamp(35.,69.)
    };
    let boxed = Rect::new(left+5., if logic_compact { logic_inserts_y } else { curve.bottom()+4. }, width-10., boxed_h);
    let mut meter=if logic {boxed}else if standard {Rect::new(left+14.,ly.y(PANEL_Y0)+29.,width-28.,(ly.y(LED_Y)-ly.y(PANEL_Y0)-45.).max(40.))}else{meter};
    if full && standard && !logic_compact && let Some(track) = track.filter(|m| !m.clip_fx && crate::analog_console::preamp_visible()) {
        let control = Rect::new(left + 3., meter.bottom() - 34., width - 6., 34.);
        meter.h = (control.y - 2. - meter.y).max(1.);
        compact_mic_pre(ui, s, track, control);
    }
    if !full && console_lamp.is_some() {
        meter.x += CONSOLE_LAMP_GUTTER;
        meter.w -= CONSOLE_LAMP_GUTTER;
    }
    if logic && logic_show_curve && logic_master_has_inserts {strip_curve(ui, s, n, curve);}
    if logic && !(show_meters && s.mixer.peak_view.contains(&n)) {
        if logic_master_has_inserts && (!logic_compact || logic_inserts_h >= 18.) {
            strip_inserts(ui, s, n, meter);
            if let Some(track) = console_lamp { console_slit(ui, s, track, meter); }
        }
    } else if show_meters && logic_master_has_inserts && (!logic_compact || logic_inserts_h >= 18.) {
        // Leave the control bank and balance geometry anchored to the original
        // bottom edge. Only the displayed meter trades places with the name.
        let meter = if aero_meter && !standard && ly.height>=620. {Rect {y:meter.y+20.,..meter}} else {meter};
        ui.live(Live::Meter(n), meter.outset(if full {4.0}else{2.0}));
        let levels = s.mixer.meters.get(usize::from(n)).map_or([0.0; 2], |m| m.vu);
        let clipped = s.mixer.meters.get(usize::from(n)).is_some_and(|m| m.hold.iter().any(|&db| db >= 0.0));
        let custom_meter = ui.mixer_skin.uses(crate::mixer_skin::Part::Meter);
        let peak=(standard && !custom_meter) || s.mixer.peak_view.contains(&n);
        if aero_meter {
            aero::full::meter(ui,s,n,meter,peak,clipped);
        } else if peak && !logic {
            let levels = s.mixer.meters.get(usize::from(n));
            if full {
                let db = levels.map_or([meters::SILENT; 2], |m| m.db);
                console_skin::peak(ui, meter, db, clipped, selected, polished);
            } else {
                peak_window(ui, meter, levels, clipped);
            }
        } else if console {console_skin::vu(ui,meter,levels,clipped,selected||also,polished);} else { analog_vu(ui, meter, levels, clipped, selected||also); }
        let hint=if aero_meter && peak {
            let db=s.mixer.meters.get(n as usize).map_or([meters::SILENT;2],|m|m.db);
            format!("Peak meter | L {:+.1} dB / R {:+.1} dB",db[0],db[1])
        } else {
            let db = levels.map(meters::vu_db);
            format!("Click to switch VU / peak meter | VU L {:+.1} / R {:+.1}", db[0], db[1])
        };
        ui.hit(meter, Action::Mix(MHit::Meter(n)), hint);
        if let Some(track) = console_lamp {
            if full { console_slit(ui, s, track, meter); }
            else { console_lights(ui, s, track, meter); }
        }
    }
    let name = track.and_then(|m| m.name.clone()).unwrap_or_else(|| if n == 0 { language.text("Master").to_owned() } else { language.text("Bus {n}").replace("{n}", &n.to_string()) });
    let enamel = console && ui.mixer_finish == console_skin::Finish::Original;
    let name_c = if ui.c.graphite {
        t.text
    } else if enamel {
        track.and_then(|m| m.color)
            .map(|c| mix(super::rgb(c), Color::rgb(0xe1ddd1), 0.35))
            .unwrap_or(if selected || also { Color::rgb(0xf0ece0) } else { Color::rgb(0xc8c5ba) })
    } else {
        channel_name_ink(t, track.and_then(|m| m.color).map(|c| mix(super::rgb(c), t.tx(0xe1e7eb), 0.22))
            .unwrap_or(if selected || also { t.text } else { t.tx(0xaab2b7) }))
    };
    if bus && !standard && !logic && (!ui.c.graphite || full) {
        let badge = Rect::new(left + 23.0, meter.bottom() + if aero_meter {25.}else{23.}, width - 46.0, 9.0);
        let accent = tint.unwrap_or(ui.t.tx(0xa6bbc5));
        if vintage_full {
            crate::vintage::recess(ui.c, badge, Color::rgb(0x415055));
        } else if !ui.c.graphite {
            ui.c.fill_rrect(badge, 3.0, mix(ui.t.s(0x252b2f), accent, 0.25));
            ui.c.stroke_rrect(badge, 3.0, 1.0, mix(ui.t.s(0x62676b), accent, 0.45));
        }
        let badge_ink = if ui.c.graphite { ui.t.text.mix(accent, 0.35) } else if enamel { Color::rgb(0xe1e7eb) } else { ui.t.tx(0xe1e7eb) };
        fitted_center(ui.c, console_font(ui,s,8), badge, badge_ink, language.text("MIX BUS"));
        ui.c.fill_rect(Rect::new(left + 4.0, ly.y(PANEL_Y1) + 2.0, width - 8.0, 3.0), accent);
    }
    let name_rect = if logic {Rect::new(left + 4.0, bottom - 81.0, width - 8.0, 20.0)} else {Rect::new(left + 5.0, if standard || (aero_meter && ly.height>=620.) {ly.y(PANEL_Y0)+5.}else{meter.bottom()+5.}, width - 10.0, 18.0)};
    if !attached {
    ui.live(Live::MixerName(n), name_rect);
    if aero_full {
        let label=crate::channel_icons::label(ui.c,s,n,name_rect.inset(1.),t.text);
        let font=label_font(ui.c,Font::new(13).bold(),&name,label.w);
        ui.c.push_clip(label);
        ui.c.text_center(font,label,t.text,&name);
        ui.c.pop_clip();
    } else if vintage_full {
        crate::vintage::recess(ui.c, name_rect, Color::rgb(0x435055));
        let ink = Color::rgb(0xc0ccd0).mix(name_c, 0.36);
        let label=crate::channel_icons::label(ui.c,s,n,Rect::new(name_rect.x+5.,name_rect.y,name_rect.w-10.,name_rect.h),ink);
        let width = label.w;
        let font = label_font(ui.c, Font::vintage(11).bold(), &name, width);
        let y = name_rect.cy() - ui.c.line_height(font) / 2.0;
        ui.c.text_clip(font, label.x, y, width, ink, &name);
    } else if logic {
        // The name plate carries the track's colour.
        let face = tint.unwrap_or(t.button);
        lk::raised_face(ui.c, name_rect, 4., face);
        let ink = Chrome::MixerName.or(t, tint.map_or(t.text, os_theme::design::ink_on));
        let font = Font::new(11).bold();
        if ui.c.text_width(font, &name) <= name_rect.w - 6. {
            ui.c.text_center(font, name_rect, ink, &name);
        } else {
            let y = (name_rect.cy() - ui.c.line_height(font) / 2.).round();
            ui.c.text_clip(font, name_rect.x + 4., y, name_rect.w - 6., ink, &name);
        }
    } else {
        if console && !ui.c.graphite {console_skin::plate(ui,name_rect);}
        let label=crate::channel_icons::label(ui.c,s,n,name_rect.inset(2.),name_c);
        fitted_center(ui.c, console_font(ui,s,12), label, name_c, &name);
    }
    }
    if n==0 && !logic_compact {
        let show_ma = crate::master_assistant::AVAILABLE;
        let (y, short) = if logic {
            let top = if logic_master_has_inserts { meter.bottom() + 10. } else { curve.y };
            let avail = (logic_master_bottom - top).max(0.);
            let short = avail < 145.;
            let need = if short && show_ma { 71. } else if short { 24. } else { 127. };
            if logic_master_has_inserts {
                (top.min((logic_master_bottom - need).max(meter.bottom() + 6.)), short)
            } else {
                (top + ((avail - need) * 0.5).max(0.).round(), short)
            }
        } else {
            let y = (meter.bottom() + 28.).min(low(LED_Y) - 95.);
            (y, low(LED_Y) - y < 145.)
        };
        headphones_controls(ui, s, Rect::new(left + 8., y, width - 16., 80.), short);
        let below = y + if short { 34. } else { 90. };
        if show_ma && (!logic || below + 37. <= logic_master_bottom) {
            master_assistant_controls(ui, s, Rect::new(left + 7., below, width - 14., 42.), false);
        }
    }
    // On a short Master the same two stand where its curve and inserts would be.
    if n == 0 && logic_compact {
        let (y, room) = (logic_head_end + 2., logic_pan_y - 15. - logic_head_end - 2.);
        if room >= 26. { headphones_controls(ui, s, Rect::new(left + 8., y, width - 16., 80.), true); }
        if room >= 62. && crate::master_assistant::AVAILABLE { master_assistant_controls(ui, s, Rect::new(left + 7., y + 28., width - 14., 42.), false); }
    }
    let controls_top = meter.bottom() + if attached || logic { 8. } else { 36. };
    let controls_bottom = if logic { low(LED_Y) - 6. } else { low(LED_Y) - 16. };
    let controls = Rect::new(left+4.,controls_top,width-8.,(controls_bottom-controls_top).max(0.));
    // A VU repaint must redraw the strip background but can retain the complete
    // dynamics/EQ control bank, including its hit targets and live readouts.
    if !logic_compact {
        if full && !attached && n != 0 && !standard && controls.h >= 80. {
            ui.part(crate::app::Seg::MixerControls(n), controls.outset(4.), |ui| {
                channel_controls_style(ui, s, n, active, controls, full, false);
            });
        } else {
            channel_controls_style(ui, s, n, active, controls, full, false);
        }
    }
    if n != 0 && !standard && !logic {
        let switch = if ui.c.graphite && full {
            Rect::new(left + width * 0.20 - 11., ly.y(PAN_Y) - 12., 22., 24.)
        } else { Rect::new(left + 7., low(LED_Y) - 14., 18., 44.) };
        knobs_switch(ui, s, n, switch);
    }
    }
    let standard=n!=0 && track.is_some_and(|m|m.channel_layout==0);
    let control_x=if vertical {sx}else if n==0 || logic || (ui.c.graphite && full) {kx}else{kx+6.};
    let enabled = mx::audible(s, n);
    let knob_scale=if full {mx::full_size(s).2}else{1.};
    let pan_r = 13. * knob_scale.min(1.15);
    let logic_boxes_y_pos = if logic_compact { logic_boxes_y } else { low(TRACK_Y0) - 14. };
    let logic_pan_center = if logic_compact { logic_pan_y } else { (low(PAN_Y) - 3.).min(logic_boxes_y_pos - pan_r - 3.) };
    let led_x=control_x+if full {23.*knob_scale}else{0.};
    let hit_radius=if full {8.5} else {7.};
    let led_y=if logic { logic_pan_center } else { low(if full {PAN_Y}else{LED_Y}) };
    if logic {
        if logic_show_pan && n != 0 && !standard {
            let power = Rect::new(sx - 9., led_y - 9., 18., 18.);
            let on = !track.is_some_and(|m| m.strip_bypassed);
            let hover = ui.hit(power, Action::Mix(MHit::StripBypass(n)), if on { "Bypass the channel knobs, keeping their settings" } else { "Turn the channel knobs back on" });
            clean::power(ui, power, on, hover);
        }
    } else {
    ui.hit(Rect::new(led_x-hit_radius,led_y-hit_radius,2.*hit_radius,2.*hit_radius), Action::Mix(MHit::Led(n)), "Mute; right-click solo; Alt-click solo with inputs");
    if polished {
        preview_enable_square(ui, led_x, led_y, enabled);
    } else if console {if full {console_skin::lamp(ui,led_x,led_y,enabled,Color::rgb(0xb7d98b),5.);} else {console_skin::lamp(ui,led_x,led_y,enabled,Color::rgb(0xb7d98b),4.);}}else{led(ui, control_x, low(LED_Y), enabled);}
    }
    let lock_margin = if t.style.neon_3036 { 4.0 } else { 0.0 };
    let lock = if led_x + 23. + lock_margin <= left + width {
        Rect::new(led_x + 9., led_y - 7., 14., 14.)
    } else {
        Rect::new(led_x - 7., led_y - 23., 14., 14.)
    };
    channel_lock(ui, s, n, lock);
    if full && !logic {ui.c.text_center(console_font(ui,s,9),Rect::new(control_x-17.,low(PAN_Y)-14.*knob_scale-11.,34.,12.),if aero_full {t.text} else {Color::rgb(0xc5cccf)},&language.text("Pan").to_uppercase());}
    let pan = KnobId::MixPan(n);
    let pan_y_center = if logic { logic_pan_center } else { low(PAN_Y) };
    let pan_hit=Rect::new(control_x-14.*knob_scale,pan_y_center-14.*knob_scale,28.*knob_scale,28.*knob_scale);
    if logic_show_pan {
        ui.hit(pan_hit, Action::Knob(pan), s.knob_hint(pan));
    }
    if logic {
        if logic_show_pan {
            track::pan(ui, control_x, logic_pan_center, pan_r, s.knob(pan), ui.hovering(pan_hit));
        }
        // What the fader and the meter read.
        if logic_show_boxes {
            let (w, h) = ((width - 13.) / 2., 13.);
            let boxes = Rect::new(left + 5., logic_boxes_y_pos, width - 10., h);
            ui.live(Live::Meter(n), boxes);
            let (shown_level, is_send) = mx::fader_display(s, n);
            let dimmed = mx::send_on_faders_dim(s, n);
            let volume = 20. * os_engine::laws::fader_gain(shown_level).log10();
            let peak = s.mixer.meters.get(usize::from(n)).filter(|_| show_meters).map_or(meters::SILENT, |m| m.hold[0].max(m.hold[1]));
            let level_ink = if is_send { Color::rgb(0xe8a33a) } else if dimmed { t.text_faint } else { t.text };
            for (k, (db, ink)) in [(volume as f32, level_ink), (peak, track::lit_ink(Color::rgb(if peak >= 0. { 0xff453a } else { 0x30c04c }), t.sunken_dark))].into_iter().enumerate() {
                let place = Rect::new(boxes.x + k as f32 * (w + 3.), boxes.y, w, h);
                ui.c.fill_rrect(place, 3., t.sunken_dark);
                if db > -90. {
                    let text = if db <= -10. { format!("{db:.0}") } else { format!("{db:.1}") };
                    ui.c.text_center(Font::new(9), place, ink, if text == "-0.0" { "0.0" } else { &text });
                } else if k == 0 {
                    ui.c.text_center(Font::new(9), place, t.text_dim, "-∞");
                }
            }
        }
    } else if console {console_skin::knob(ui,pan,control_x,low(PAN_Y),10.5*knob_scale,s.knob(pan),Color::rgb(0xb5b7a7),ui.hovering(pan_hit));}else{mixer_knob(ui, pan, control_x, low(PAN_Y), 10.5, 15.0, s.knob(pan), Some(true));}

    // Reverse polarity (⇕) and swap left / right (⇔) buttons, lit when on, then the separation knob (§4).
    // Give the Full Mixer's stereo controls clearance below the panel edge.
    let (pol, swp) = (track.is_some_and(|m| m.polarity), track.is_some_and(|m| m.swap));
    let vertical_top = low(LED_Y) + 12.0;
    let (rack_reserve, rack_balance) = if vertical {
        ly.rack_balance(s, bottom)
    } else {
        (0.0, mx::MeterFaderBalance::new(0.0, ly.height, 0.0, 0.0))
    };
    let top = if vertical { vertical_top + rack_reserve + rack_balance.offset } else if logic_compact { logic_fader_top } else { low(TRACK_Y0) };
    let (sep_y, swap_y, ring_y) = if vertical {
        let polarity_y=low(PAN_Y)+30.;
        (polarity_y,polarity_y+20.,polarity_y+44.)
    } else if logic_compact {
        (top + 8., top + 25., top + 45.)
    } else {
        let control_top = top + if full { 5.0 } else { 0.0 };
        (control_top + SEP_Y - TRACK_Y0, control_top + SWAP_Y - TRACK_Y0,
            control_top + RING_Y - TRACK_Y0 + if console { 4.0 } else { 0.0 })
    };
    let ring_y=ring_y+8.*(knob_scale-1.);
    let pr = Rect::new(sx - 8.0, sep_y - 8.0, 16.0, 16.0);
    let show_pol = !logic || (logic_show_fader && pr.y >= top && pr.bottom() <= logic_track_y1);
    if show_pol {
        let hp = ui.hit(pr, Action::Mix(MHit::Polarity(n)), "Reverse polarity");
        if console {console_skin::signal_switch(ui,pr,pol,hp,false);} else {
        let mut g = Glyph::new();
        g.polygon(&[(sx - 5.0, sep_y - 1.5), (sx, sep_y - 6.0), (sx + 5.0, sep_y - 1.5)]);
        g.polygon(&[(sx - 5.0, sep_y + 1.5), (sx, sep_y + 6.0), (sx + 5.0, sep_y + 1.5)]);
        ui.c.glyph(if pol { ui.t.h(0xf3b234) } else if hp { ui.t.tx(0xffffff) } else { ui.t.tx(0xb7c3ca) }, &g);
        }
    }
    let wr = Rect::new(sx - 8.0, swap_y - 8.0, 16.0, 16.0);
    let show_swp = !logic || (logic_show_fader && wr.y >= top && wr.bottom() <= logic_track_y1);
    if show_swp {
        let hw = ui.hit(wr, Action::Mix(MHit::Swap(n)), "Swap left & right channels");
        if console {console_skin::signal_switch(ui,wr,swp,hw,true);} else {
        let mut g = Glyph::new();
        g.polygon(&[(sx - 1.0, swap_y - 6.0), (sx - 7.0, swap_y), (sx - 1.0, swap_y + 6.0)]);
        g.polygon(&[(sx + 1.5, swap_y - 6.0), (sx + 7.5, swap_y), (sx + 1.5, swap_y + 6.0)]);
        ui.c.glyph(if swp { if ui.t.style.neon_3036 { ui.t.accent } else { Color::rgb(0x5fb6f0) } } else if hw { ui.t.tx(0xffffff) } else { ui.t.tx(0xb7c3ca) }, &g);
        ui.c.fill_rect(Rect::new(sx - 0.5, swap_y - 6.0, 1.0, 12.0), ui.t.s(0x5a6266));
        }
    }
    if !full || crate::workspace_visibility::shown(STEREO_SEPARATION) {
        let sep = KnobId::MixSep(n);
        let radius = if polished {
            let requested = crate::clean_preview::design(s).and_then(|d| d.mixer_stereo_knob_radius).unwrap_or(9.5);
            requested.min(sx - left - 2.0)
        } else { 8.0 * knob_scale };
        let hit_radius = if polished { radius + 2.0 } else { 11.0 * knob_scale };
        let knob_y = if polished { ring_y.max(wr.bottom() + hit_radius + 1.0 / ui.c.scale) } else { ring_y };
        let sep_hit = Rect::new(sx - hit_radius, knob_y - hit_radius, 2.0 * hit_radius, 2.0 * hit_radius);
        let show_sep = !logic || (logic_show_fader && sep_hit.y >= top && sep_hit.bottom() <= logic_track_y1 && ring_y + 16.0 * knob_scale <= logic_track_y1);
        if show_sep {
            ui.hit(if console { sep_hit } else { sep_hit.inset(2.0) }, Action::Knob(sep), s.knob_hint(sep));
            if polished {
                preview_stereo_knob(ui, sep, sx, knob_y, radius, sep_hit, s.knob(sep));
            } else if console {
                console_knob(ui, sep, sx, ring_y, 8.0*knob_scale, s.knob(sep), Color::rgb(0xa7c4bd), ui.hovering(sep_hit));
                let ink = if logic { t.text_dim } else { Color::rgb(0xa7c4bd) };
                for x in [sx - 2.0, sx + 2.0] {
                    ui.c.stroke_circle(x, ring_y + 14.0*knob_scale, 2.6, 0.8, ink);
                }
            } else {
                mixer_knob(ui, sep, sx, ring_y, 6.0, 9.5, s.knob(sep), Some(true));
            }
        }
    }

    // Fader: track, gain marks, handle (green on the selected strip, with the track lit below it).
    let track_y1 = bottom - if attached { 65. } else if vertical { 78. } else if logic { 128. } else { 105. };
    let attached_travel = (track_y1-top-20.).max(1.);
    if logic_show_fader {
    let rail = Rect::new(mx - 2.0, top, 4.0, (track_y1 - top).max(0.0));
    if full && show_meters
        && crate::workspace_visibility::shown(mx::meter_appearance::FADER_PEAK)
        && rail.h >= 24.0
    {
        let peak = Rect::new(rail.x - 21.0, rail.y, 7.0, rail.h);
        strip_peak_meter(ui, s, n, peak);
    }
    if vertical && show_meters {
        // A compact, visibly segmented stereo meter beside the fader, including
        // dim unlit LEDs so silence never looks like an unexplained black box.
        let inset = if console_lamp.is_some() { CONSOLE_LAMP_GUTTER } else { 0.0 };
        let meter_top = vertical_top + rack_reserve - rack_balance.offset;
        let r = Rect::new(mx + 14.0 + inset, meter_top, 8.0, (bottom - 100.0 - meter_top).max(1.0));
        if let Some(track) = console_lamp {
            console_lights(ui, s, track, r);
        }
        ui.live(Live::Meter(n),r.outset(2.));
        ui.c.stroke_rrect(r.outset(1.),1.,1.,Color::rgb(0x687166));
        let db=s.mixer.meters.get(usize::from(n)).map_or([meters::SILENT;2],|m|m.db);
        let steps=(r.h/5.).floor().max(1.) as usize;
        for side in 0..2 {for step in 0..steps {
            let threshold=-60.+60.*(step+1) as f32/steps as f32;
            let lit=db[side]>=threshold;
            let color=if threshold>=-3. {0xda715c}else if threshold>=-12. {0xc7b46e}else{0x9ab77c};
            let color=if lit{Color::rgb(color)}else{Color::rgb(color).mix(Color::rgb(0x252b25),0.87)};
            let h=r.h/steps as f32;
            ui.c.fill_rect(Rect::new(r.x+side as f32*4.,r.bottom()-(step+1) as f32*h,3.,(h-1.).max(1.)),color);
        }}
    }

    if vintage_full {
        let plate = Rect::new(mx - 14.0, top - 3.0, 28.0, (track_y1 - top + 7.0).max(4.0));
        crate::vintage::recess(ui.c, plate, Color::rgb(0x546167));
        crate::vintage::fader_guide(ui.c, mx, top, track_y1);
    } else if aero_full {
        aero::full::rail(ui,rail);
    } else if ui.c.fl_aero {
        ui.c.fill_rrect(rail.outset(0.7),2.,os_ui::aero::WHITE);
        ui.c.fill_rect_gradient(rail,Color::rgb(0x134668),Color::rgb(0x508bac),2.);
    } else if ui.c.ml_clear {
        flat::clear_rail(ui, mx, top, track_y1, t.splitter_dark);
    } else if hardware_finish(ui, s) {
        ui.c.fill_rrect(rail.outset(0.7), 2., Color::rgb(0x696353));
        ui.c.fill_rrect(rail, 1.7, Color::rgb(0x101212));
    } else if polished {
        ui.c.fill_cell(rail, t.splitter_dark);
    } else if lemon {
        ui.c.fill_rrect(rail, 2.0, ui.t.s(0x141618));
    } else {
        ui.c.fill_rect(Rect::new(mx - 1.5, rail.y, 3.0, rail.h), ui.t.s(0x141618));
    }
    if logic && show_meters {
        let r = Rect::new(mx + 14., top - 2., 11., (track_y1 - top + 4.).max(1.));
        ui.live(Live::Meter(n), r.outset(2.));
        clean::level_meter(ui, r, s.mixer.meters.get(usize::from(n)));
        // As many numbers as there is room for; those at the ends always.
        let (mut last, foot) = (f32::NEG_INFINITY, clean::meter_y(r, -48.).round());
        for db in [0., -6., -12., -18., -24., -36., -48.] {
            let y = clean::meter_y(r, db).round() + if db == 0. { 2. } else { 0. };
            if !matches!(db, 0. | -48.) && (y - last < 11. || foot - y < 11.) { continue; }
            last = y;
            ui.c.text_mid(console_font(ui, s, 9), r.right() + 1.5, y, t.text_dim, &format!("{:.0}", db.abs()));
        }
        ui.hit(r, Action::Mix(MHit::Meter(n)), if s.mixer.peak_view.contains(&n) { "Show the inserts" } else { "Show the VU meter" });
    }
    if console && !vintage_full {
        let mut last_label = f32::NEG_INFINITY;
        for db in [6.,0.,-6.,-12.,-18.,-30.] {
            let y = if attached { top + 10. + (1.-fader_value(db).min(1.))*attached_travel }
                else if vertical { top+(1.-fader_value(db))*(track_y1-top) }
                else { low(HANDLE_0DB+(0.8-fader_value(db))*274.) }.floor();
            if y>=top && y<track_y1-2. {
                let ink=if logic {if db==0. {t.text_dim}else{t.text_faint}}else if s.fl_aero {t.text_dim} else {Color::rgb(if db==0. {0xe8dbb6}else{0x9a9f93})};
                if logic {
                    ui.c.fill_rect(Rect::new(mx-10.,y,6.,1.),ink);
                    continue;
                }
                ui.c.line(mx-8.,y,mx-3.,y,1.,ink);ui.c.line(mx+3.,y,mx+8.,y,1.,ink);
                if aero_full {
                    if y-last_label>=11. {
                        // Keep the entire signed number beyond the silver cap
                        // and its drop shadow, even at the unity position.
                        let x=(mx+20.).min(left+width-15.);
                        let label=Rect::new(x,y-5.5,(left+width-x-1.).min(17.),11.);
                        let value=format!("{db:.0}");
                        let font=ui.c.fit_font(Font::new(9).bold(),&value,label.w);
                        ui.c.text_center(font,label,t.text,&value);
                        last_label=y;
                    }
                } else if !vertical && y-last_label>=10. {
                    ui.c.text_center(console_font(ui,s,9),Rect::new(mx+8.,y-5.,19.,10.),ink,&format!("{db:.0}"));
                    last_label=y;
                }
            }
        }
    } else if !console { fader_marks(ui, mx, track_y1, ly); }
    let logic_cap_half = if ui.c.ml_clear || ui.c.ml_smooth || polished { 7.0 }
        else if ui.c.fl_aero { 8.0 }
        else if ui.c.graphite { 6.0 }
        else if ui.mixer_finish == Finish::Analog { 17.0 }
        else if ui.mixer_finish == Finish::Original { 14.0 }
        else if ui.mixer_finish == Finish::CleanModern && !ui.mixer_skin.uses(crate::mixer_skin::Part::Fader) { 16.0 }
        else { 13.0 };
    let (displayed, is_send) = if attached { (s.displayed_volume(n), false) } else { mx::fader_display(s, n) };
    let dimmed = !attached && mx::send_on_faders_dim(s, n);
    let v = displayed as f32;
    // max/min, not clamp: a very short window gives track_y1 < top.
    let position = |value: f32| if attached {
        top + 10. + (1.-value.clamp(0.,1.))*attached_travel
    } else if logic_compact {
        let lo = top + logic_cap_half;
        let hi = (track_y1 - logic_cap_half).max(lo);
        lo + (1.0 - value.clamp(0.0, 1.0)) * (hi - lo)
    } else if vertical || vintage_full {
        top + (1.0 - value.clamp(0.0, 1.0)) * (track_y1 - top).max(1.0)
    } else {
        let pad = if logic { logic_cap_half } else { 5.0 };
        low(HANDLE_0DB + (0.8 - value) * 274.0).min(track_y1 - pad).max(top + pad)
    };
    let hy = position(v);
    if vintage_full {
        crate::vintage::fader_unity(ui.c, mx, position(0.8), 10.0);
    }
    let send_amber = Color::rgb(0xe8a33a);
    if is_send {
        ui.c.fill_rrect(Rect::new(mx - 1.5, hy, 3.0, track_y1 - hy), 1.5, send_amber);
    } else if selected && ui.c.ml_clear {
        let end = if console && ui.mixer_finish != Finish::Original { position(0.8) } else { track_y1 };
        flat::clear_rail(ui, mx, hy.min(end), hy.max(end), t.accent);
    } else if selected && console && !t.style.vintage_2005 && ui.mixer_finish != Finish::Original {
        let unity_y = position(0.8);
        ui.c.fill_rect(Rect::new(mx-1.,hy.min(unity_y),2.,(hy-unity_y).abs()), t.main());
    } else if selected && !t.style.vintage_2005 {
        if hardware_finish(ui, s) {
            ui.c.fill_rect(Rect::new(mx - 1., hy, 2., track_y1 - hy), routing_ink(ui, s));
        } else if lemon {
            ui.c.fill_rrect(Rect::new(mx - 1.5, hy, 3.0, track_y1 - hy), 1.5, t.accent);
        } else {
            ui.c.fill_rect(Rect::new(mx - 1.0, hy, 2.0, track_y1 - hy), ui.t.a(0x8ec63a));
        }
    }
    let wide_cap=aero_full && rail.h>=32.;
    let reach=if wide_cap {15.} else if console {11.} else {9.};
    let margin=if vertical {13.}else if wide_cap {6.}else if logic_compact {2.}else{5.};
    let fader_tip = if is_send {
        mx::level_text(&format!("Send from {} to {}", mx::name(s, s.selected_mixer), mx::name(s, n)), f64::from(v))
    } else if dimmed {
        format!("(not routed) {}", mx::level_text("Volume", f64::from(v)))
    } else {
        mx::level_text("Volume", f64::from(v))
    };
    let hov = ui.hit(Rect::new(mx-reach,top-margin,2.*reach,track_y1-top+2.*margin), Action::Fader(n), fader_tip);
    if attached { ui.live(Live::AttachedFader(n), Rect::new(mx-11.,top+10.,22.,attached_travel)); }
    if wide_cap {
        aero::silver_cap(ui,Rect::new(mx-14.5,hy-11.,29.,22.),selected || hov);
    } else if ui.c.fl_aero {
        os_ui::aero::fader(ui.c,Rect::new(mx-10.,hy-8.,20.,16.),selected || hov);
    } else if ui.c.ml_clear {
        flat::clear_fader(ui,mx,hy,selected,hov);
    } else if ui.c.ml_smooth {
        flat::smooth_fader(ui, mx, hy, hov);
    } else if polished {
        flat::preview_fader(ui, mx, hy, selected, hov);
    } else if console {console_skin::fader(ui,mx,hy,selected,hov);}else{fader_handle(ui, mx, hy, selected, hov);}
    }

    // The strip deck keeps recording/FX on the right, clear of the long fader and routing controls.
    let master = n == 0;
    let by = bottom;
    let fx_on = !s.mixer.all_fx_bypassed && track.is_none_or(|m| m.slots_enabled);
    let button_x=if vertical {(kx+if comfortable {37.}else{32.}).min(left+width-if comfortable {19.}else{15.})}else{mx};
    let button_w=if comfortable {32.}else if vertical {24.}else{30.};
    let button_h=if comfortable {22.}else{17.};
    if logic {
        strip_switches(ui, s, n, Rect::new(kx - (width - 8.).min(104.) / 2., by - 120., (width - 8.).min(104.), 35.), fx_on);
    } else if !attached {
    let fx_button = Rect::new(button_x-button_w/2., by - if vertical {67.}else{79.}, button_w, button_h);
    let fx_hover = ui.hit(fx_button, Action::Mix(MHit::Effects(n)), if fx_on { "Effects enabled — click to bypass this channel's plugins" } else { "Effects bypassed — click to enable this channel's plugins" });
    if ui.t.style.neon_3036 {
        neon_fx_button(ui, fx_button, "FX", console_font(ui,s,11), fx_on, fx_hover);
    } else if vintage_full {
        crate::vintage::mixer_switch(ui.c, fx_button, false, fx_on, fx_hover);
    } else {
    if !(console) {
        ui.c.fill_rrect(fx_button, 3.0, if fx_on { ui.t.a(0x465d49) } else { ui.t.s(0x272d30) });
        ui.c.stroke_rrect(fx_button, 3.0, 1.0, if fx_hover { ui.t.accent } else { ui.t.s(0x64776a) });
    }
        let (lit, on_lit) = switch_colors(ui, 0x90ae75);
        let face_ink = console.then(|| console_skin::button(ui,fx_button,fx_on,fx_hover,lit));
        let ink = if hardware { face_ink.unwrap_or(t.text) } else if console && fx_on { on_lit }
            else if fx_on { t.tx(0xe4efd8) } else { t.text_dim };
        ui.c.text_center(console_font(ui,s,11), fx_button, ink, "FX");
    }
    }
    // One aligned navigation column, visually separate from record arm and FX.
    let navigation_top=ring_y+22.*knob_scale;
    let navigation_step=((by-40.-navigation_top)/4.).clamp(13.,16.);
    let shortcut_scale = if full { (mx::full_size(s).1 / 84.0).sqrt().min(1.55) } else { 1.0 };
    let full_top = (by - if logic { 210.0 } else { 13.0 + 119.0 * shortcut_scale }).max(navigation_top);
    let shortcuts_end = by - if logic { 124.0 } else if hardware { 27.0 } else { 13.0 };
    let full_step = ((shortcuts_end - full_top) / mx::Section::ALL.len() as f32).min(if logic { 17.2 } else { 16.0 } * shortcut_scale);
    let size = ((if hardware { 9.0 } else { 8.0 }) * shortcut_scale).round() as u16;
    let shortcut_font = if full && !vintage_full && !logic { Font::light(size, 0).natural() } else { console_font(ui, s, 8) };
    let shortcut_x = left + if logic { 4.0 } else if polished || hardware { 2.0 } else { 8.0 };
    let shortcut_width = if logic {
        (mx - 12.0 - shortcut_x).clamp(18.0, 36.0)
    } else if hardware {
        let last_bottom = full_top + mx::Section::ALL.len() as f32 * full_step - 2.;
        let right = if last_bottom > send_center(by, knob_scale, true) - 13. * knob_scale {
            kx - 13. * knob_scale
        } else { button_x - button_w / 2. };
        (32.0 * shortcut_scale).min(right - shortcut_x - 2.0)
    } else if polished {
        mx::Section::ALL.into_iter().map(|section| ui.c.text_width(shortcut_font, section.label()) + 8.0)
            .fold(0.0, f32::max).ceil().min((button_x - button_w / 2.0 - shortcut_x - 2.0).max(1.0))
    } else {
        18.0 * shortcut_scale
    };
    for (i, section) in mx::Section::ALL.into_iter().enumerate() {
        // The jumps do the same from every strip: the fixed master shows them once.
        if attached || (logic && !master) {break;}
        let Some((available, hint)) = &section_shortcuts(s, shortcuts)[i] else { continue };
        let b = if full {
            // Keep the left column clear of the knob and beside the footer controls.
            if full_step < 10.0 { break; }
            Rect::new(shortcut_x, full_top + i as f32 * full_step, shortcut_width, full_step - 2.0)
        } else if vertical {
            Rect::new(sx - 10.0, navigation_top + i as f32 * navigation_step, 20.0, 12.0)
        } else {
            Rect::new(left + 8.0, by - 150.0 - if master { 30.0 } else { 0.0 } + i as f32 * 16.0, 22.0, 12.0)
        };
        let b = if polished || hardware { snap_rect_edges(b, ui.c.scale) } else { b };
        let action = if *available { Action::Mix(MHit::Jump(n, section)) } else { Action::Swallow };
        let hover = ui.hit(b, action, hint.clone()) && *available;
        if polished {
            let t = ui.t;
            ui.c.fill_cell(b, if hover { t.button_hi } else { t.button });
            super::panel_outline(ui.c, b, t.button_border);
        } else if console {
            console_skin::button(ui, b, false, hover, Color::rgb(0x91a290));
        } else {
            ui.c.fill_rrect(b, 2.0, if hover { ui.t.button_hi } else { ui.t.s(0x252d32) });
            ui.c.stroke_rrect(b, 2.0, 1.0, if hover { ui.t.accent } else { ui.t.s(0x3b474d) });
        }
        let ink = if hardware && *available { Color::rgb(0xe4dfd1) } else if hardware { Color::rgb(0x888c84) } else if logic && *available { t.text } else if *available { t.tx(0xb9c8d0) } else { t.text_dim };
        if hardware { original::key_label(ui.c, b, shortcut_font, ink, language.text(section.label())); }
        else { fitted_center(ui.c, shortcut_font, b.inset(1.), ink, language.text(section.label())); }
    }
    if master && !attached && !logic {
        let (all_x, all_width) = if hardware || aero_full {
            let half = (button_x - shortcut_x - shortcut_width - 2.).min(left + width - button_x - 4.).min(20.);
            (button_x - half, 2. * half)
        } else if polished {
            let x = (shortcut_x + shortcut_width + 2.0).max(button_x - button_w / 2.0);
            (x, (left + width - x - 4.0).clamp(18.0, 50.0))
        } else if full { (left + 10.0 + shortcut_width, 50.) } else { (mx - 25.0, 50.) };
        let mut all = Rect::new(all_x, by - 98.0, all_width, 17.0);
        // In a short Channel Strip deck the wider master button must clear the width knob.
        if console && !polished && !hardware && !aero_full && all.y < ring_y+18. && all.bottom()>ring_y-12. {all.x=(sx+13.).min(left+width-52.);}
        let on = !s.mixer.all_fx_bypassed && s.project.mixer.iter().any(|m|m.slots_enabled);
        let hover = ui.hit(all, Action::Mix(MHit::AllEffects), if on { "Bypass ALL mixer effects (keeps your individual choices)" } else { "Restore ALL mixer effects to your previous choices" });
    if !(console) {
        ui.c.fill_rrect(all, 3.0, if on { ui.t.a(0x50694a) } else { ui.t.s(0x665037) });
        ui.c.stroke_rrect(all, 3.0, 1.0, if hover { ui.t.accent } else { ui.t.s(0x899182) });
    }
        let (lit, on_lit) = switch_colors(ui, 0x9caf75);
        let face_ink = console.then(|| console_skin::button(ui,all,on,hover,lit));
        let ink = if hardware { face_ink.unwrap_or(t.text) } else if console && on { on_lit } else { t.tx(0xe4efd8) };
        let label = if on { language.text("ALL FX") } else { language.text("FX OFF") };
        if hardware { original::key_label(ui.c, all, Font::light(10, 0).natural(), ink, label); }
        else { fitted_center(ui.c, console_font(ui,s,10), all.inset(2.), ink, label); }
    }
    if !master && !attached && !logic {
    let armed=s.mixer.recording.armed.contains(&n);
    let record = Rect::new(button_x-button_w/2., by - if comfortable {97.}else if vertical {88.}else{98.}, button_w, button_h);
    let rec_hover = ui.hit(record, Action::Mix(MHit::Disk(n)), if armed { "Disarm disk recording" } else { "Arm disk recording (select an input to arm automatically)" });
    if vintage_full {
        crate::vintage::mixer_switch(ui.c, record, true, armed, rec_hover);
    } else {
    if !(console) {
        ui.c.fill_rrect(record, 3.0, if armed { ui.t.h(0x8f292e) } else { ui.t.s(0x2b3337) });
        ui.c.stroke_rrect(record, 3.0, 1.0, if rec_hover || armed { ui.t.h(0xff6969) } else { ui.t.s(0x667278) });
    }
        let red = os_theme::design::lemon::RECORD;
        let studio = s.studio && !hardware;
        if console {console_skin::button(ui,record,armed,rec_hover,if studio {red}else{Color::rgb(0xbd6053)});}
        let ink = if studio { if armed { Color::rgb(0xffffff) } else { red } }
            else if armed { ui.t.h(0xff6868) } else if hardware { Color::rgb(0x54aeb2) } else { ui.t.h(0xb85858) };
        ui.c.fill_circle(record.cx(), record.cy(), 4.5, ink);
    }

    }

    // Routing (spec: ui/mixer.md §5): the current track's green ⬇ (its cables are drawn over all strips: `cables`),
    // a send knob where the current track sends, else the ▲ "route to this track" button; an orange "^" marks tracks that receive a route.
    if !attached {
    strip_routing(ui, s, n, kx, by, width, knob_scale);
    }
    if !attached {
    // Quiet dividers; selection and explicit group boundaries carry the emphasis.
    let top = if polished { full_header_top(s, ly) } else { ly.y(HEAD_Y0) };
    let height = bottom - top - 16.0;
    let border = if selected || also {
        let ink = if full && t.style.vintage_2005 { Color::rgb(0x92a2a7) } else { routing_ink(ui, s) };
        flat_body.map_or(ink, |face| os_theme::fl::readable(ink, face, 0.35))
    } else { ui.t.s(0x464f54) };
    let outline = Rect::new(left + 0.75, top + 0.75, width - 1.5, height - 1.5);
    if ui.c.graphite {
        let seam = 1.0 / ui.c.scale;
        let reserve = if polished && ends_at_gutter { 0.0 } else { seam };
        if reserve > 0.0 {
            ui.c.fill_cell(Rect::new(left + width - reserve, top, reserve, card_bottom - top), t.splitter_dark);
        }
        if selected || also {
            ui.c.fill_cell(Rect::new(left, top, width - reserve, 2.0 * seam), t.accent);
        }
    } else if t.style.vintage_2005 {
        ui.c.stroke_rrect(outline, 0.0, 1.0, border);
    } else if !logic {
        // Round all four edges together: independent stroke spans left projecting
        // horizontal caps at fractional display scales and window positions. A lighter card marks the
        // Studio skin's selection by itself.
        let outline = if selected || also {
            Rect::new(left, top, width, height - 0.75)
        } else {
            outline
        };
        super::panel_outline(ui.c, outline, border);
    }
    }
}


fn strip_routing(ui: &mut Ui, s: &State, n: u16, kx: f32, by: f32, width: f32, knob_scale: f32) {
    draw_routing(ui, s, n, kx, by, width, knob_scale, false);
}

// Hit testing and the animated cable pass must use the same sockets.
fn routing_centers(bottom: f32, scale: f32, hardware: bool, compact: bool) -> (f32, f32) {
    if compact {
        let y = aero::socket_y(bottom, scale);
        (y, y)
    } else {
        (bottom - 38., send_center(bottom, scale, hardware))
    }
}

fn draw_routing(ui: &mut Ui, s: &State, n: u16, kx: f32, by: f32, width: f32, knob_scale: f32, compact: bool) {
    let t = ui.t;
    let hardware = hardware_finish(ui, s);
    let logic = channel_strip_look(ui, s) && mx::view(s) == mx::WIDE;
    let selected = s.selected_mixer == n;
    let master = n == 0;
    let (ay, ky) = routing_centers(by, knob_scale, hardware, compact);
    let cur = s.selected_mixer;
    let cur_name = mx::name(s, cur);
    if selected {
        down_arrow(ui, s, kx, ay);
    } else if let Some(level) = mx::send(s, cur, n) {
        // Send knob (fader law) with its arc, the green "^" that removes the route; its cable is drawn with the others.
        let id = KnobId::Send(cur, n);
        ui.hit(Rect::new(kx-13.*knob_scale,ky-13.*knob_scale,26.*knob_scale,26.*knob_scale), Action::Knob(id), s.knob_hint(id));
        send_knob(ui, s, n, kx, ky, level);
        let ur = if compact {
            Rect::new(kx + 13. * knob_scale + 3., ky - 9., 18., 18.)
        } else if hardware && knob_scale > 1.0 {
            Rect::new(kx + 13.0 * knob_scale + 2.0, ky - 5.0, 12.0, 10.0)
        } else { Rect::new(kx - 6.0, by - if hardware { 62. } else { 61. }, 12.0, 8.0) };
        let hov = ui.hit(ur, Action::Mix(MHit::Unroute(n)), format!("Remove the send from {cur_name} to {}", mx::name(s, n)));
        ui.c.fill_polygon(&[(ur.cx() - 4., ur.cy() + 2.), (ur.cx(), ur.cy() - 2.), (ur.cx() + 4., ur.cy() + 2.)],
            if hov { t.tx(0xffffff) } else { routing_ink(ui, s) });
    } else if !(master && cur == 0) {
        let hint = format!("Enable send from {cur_name} to {}  Ctrl/Shift", mx::name(s, n));
        let hov = ui.hit(route_hit_rect(kx, ay, width), Action::Mix(MHit::Route(n)), hint);
        let mut g = Glyph::new();
        g.polygon(&[(kx - 6.5, ay + 3.0), (kx, ay - 3.5), (kx + 6.5, ay + 3.0)]);
        ui.c.glyph(if hov { t.accent } else if logic { t.text_faint } else { ui.t.tx(0xd8e0e6) }, &g);
        if !master && mx::receives(s, n) {
            ui.c.fill_polygon(&[(kx - 3.5, ay - 9.0), (kx, ay - 12.5), (kx + 3.5, ay - 9.0)], ui.t.h(0xf09a28));
        }
    }
}

fn send_center(bottom: f32, scale: f32, hardware: bool) -> f32 {
    if hardware { bottom - 28. - 13. * scale } else { bottom - 40. + 13. * (scale - 1.) }
}

/// Whether the full view draws the Studio skin's own channel strip.
fn channel_strip_look(ui: &Ui, s: &State) -> bool {
    s.studio && ui.mixer_finish == Finish::CleanModern
}

/// The strip's equaliser and low cut as a curve on a small display.
fn strip_curve(ui: &mut Ui, s: &State, n: u16, r: Rect) {
    let t = ui.t;
    lk::outlined(ui.c, r, 4., t.sunken_dark.mix(t.glyph, 0.10), t.sunken_dark);
    let r = r.inset(1.);
    let zero = r.cy().round();
    ui.c.fill_rect(Rect::new(r.x + 3., zero, r.w - 6., 1.), t.glyph.with_alpha(28));
    let Some(m) = mx::track(s, n).filter(|m| n != 0 && m.channel_layout != 0) else { return };
    let cut = f32::from(m.strip[0]) / 65535.;
    if m.eq.iter().all(|band| band[0] == 0) && cut == 0. {
        return;
    }
    let cut = (cut > 0.).then(|| f64::from(os_dsp::channel_strip::cut_hz(cut)));
    let on = !m.strip_bypassed;
    let points = (r.w / 2.).ceil() as usize;
    let curve: Vec<(f32, f32)> = (0..=points).map(|i| {
        let k = i as f64 / points as f64;
        let hz = 20. * 900f64.powf(k);
        let mut db = os_dsp::mixer::eq_response_db(m.eq, 48000, hz);
        if let Some(cut) = cut { db -= 10. * (1. + (cut / hz).powi(4)).log10(); }
        (r.x + k as f32 * r.w, (zero - db as f32 / 18. * (r.h / 2. - 2.)).clamp(r.y + 1., r.bottom()))
    }).collect();
    let ink = if on { t.main() } else { t.text_faint };
    let mut area = curve.clone();
    area.extend([(r.right(), r.bottom()), (r.x, r.bottom())]);
    ui.c.push_clip(r);
    ui.c.fill_polygon(&area, ink.with_alpha(70));
    ui.c.polyline(&curve, 1.4, ink.mix(Color::rgb(0xffffff), 0.3));
    ui.c.pop_clip();
}

/// A strip's insert slots: its plugins first, then empty ones to fill, as many as fit.
fn strip_inserts(ui: &mut Ui, s: &State, n: u16, r: Rect) {
    let rows = ((r.h + 1.) / 17.).floor().max(1.) as usize;
    let step = ((r.h + 1.) / rows as f32).min(19.);
    let count = mx::slot_count(s, n);
    let slots: Vec<(u8, Option<String>)> = (0..count).map(|i| {
        let k = mx::visible_user_slot(s, n, i);
        (k, mx::slot_name(s, n, k))
    }).collect();
    let used = slots.iter().filter(|(_, name)| name.is_some()).count();
    let mut shown: Vec<_> = slots.iter().filter(|(_, name)| name.is_some())
        .chain(slots.iter().filter(|(_, name)| name.is_none())).take(rows).collect();
    if used <= rows {
        shown.sort_by_key(|(k, name)| (name.is_none(), *k));
    }
    let enabled = !s.mixer.all_fx_bypassed && mx::track(s, n).is_none_or(|m| m.slots_enabled);
    let font = console_font(ui, s, 10);
    for (row, (k, name)) in shown.into_iter().enumerate() {
        let b = Rect::new(r.x, r.y + row as f32 * step, r.w, step - 2.);
        if used > rows && row + 1 == rows {
            let hover = ui.hit(b, Action::Mix(MHit::Strip(n)), format!("{} more effects", used + 1 - rows));
            let ink = clean::insert(ui, b, false, false, hover);
            ui.c.text_center(font, b, ink, &format!("+{}", used + 1 - rows));
            break;
        }
        let hint = name.clone().unwrap_or_else(|| "Add an effect".to_owned());
        let hover = ui.hit(b, Action::Mix(MHit::TrackSlot(n, *k)), hint);
        let ink = clean::insert(ui, b, name.is_some(), enabled && s.displayed_slot_on(n, *k), hover);
        match name {
            Some(name) => {
                // The maker's prefix says nothing here; the hint keeps the whole name.
                let mut name = name.strip_prefix("ML ").unwrap_or(name);
                // A long name loses its last words, not half a letter.
                let mut font = font;
                if ui.c.text_width(font, name) > b.w - 6. {
                    font.size -= 1;
                }
                while ui.c.text_width(font, name) > b.w - 6. {
                    let Some((first, _)) = name.rsplit_once(' ') else { break };
                    name = first;
                }
                if ui.c.text_width(font, name) <= b.w - 6. {
                    ui.c.text_center(font, b, ink, name);
                } else {
                    let y = (b.cy() - ui.c.line_height(font) / 2.).round();
                    ui.c.text_clip(font, b.x + 4., y, b.w - 6., ink, name);
                }
            }
            None if hover => ui.c.text_center(font, b, ink, "+"),
            None => {}
        }
    }
}

/// Effects are on nearly everywhere: only the letters are lit.
fn effects_switch(ui: &mut Ui, r: Rect, label: &str, on: bool, action: Action, hint: &str) {
    let hover = ui.hit(r, action, hint.to_owned());
    let t = ui.t;
    lk::raised_face(ui.c, r, 4., if hover { t.button_hi } else { t.button });
    ui.c.text_center(Font::new(11).bold(), r, if on { track::lit_ink(t.main(), t.button) } else { t.text_faint }, label);
}

/// The switches at a strip's foot: record and effects, then mute and solo.
fn strip_switches(ui: &mut Ui, s: &State, n: u16, r: Rect, fx_on: bool) {
    use os_theme::design::lemon::{MUTE, RECORD, SOLO};
    let (w, h) = ((r.w - 3.) / 2., 16.);
    let cell = |col: usize, row: usize| Rect::new(r.x + col as f32 * (w + 3.), r.y + row as f32 * (h + 3.), w, h);
    if n == 0 {
        let on = !s.mixer.all_fx_bypassed && s.project.mixer.iter().any(|m| m.slots_enabled);
        effects_switch(ui, cell(0, 0), crate::prefs::language::Language::current().text("All FX"), on, Action::Mix(MHit::AllEffects),
            if on { "Bypass ALL mixer effects (keeps your individual choices)" } else { "Restore ALL mixer effects to your previous choices" });
    } else {
        let armed = s.mixer.recording.armed.contains(&n);
        super::letter_button(ui, cell(0, 0), "R", armed, RECORD, Action::Mix(MHit::Disk(n)),
            if armed { "Disarm disk recording" } else { "Arm disk recording (select an input to arm automatically)" });
    }
    effects_switch(ui, cell(1, 0), "FX", fx_on, Action::Mix(MHit::Effects(n)),
        if fx_on { "Effects enabled — click to bypass this channel's plugins" } else { "Effects bypassed — click to enable this channel's plugins" });
    let mute = if n == 0 { Rect::new(r.x, cell(0, 1).y, r.w, h) } else { cell(0, 1) };
    super::letter_button(ui, mute, "M", !mx::audible(s, n), MUTE, Action::Mix(MHit::Led(n)), "Mute; right-click solo; Alt-click solo with inputs");
    if n != 0 {
        super::letter_button(ui, cell(1, 1), "S", mx::soloed(s, n), SOLO, Action::Mix(MHit::Solo(n)), "Solo; Alt-click solo with inputs");
    }
}

fn route_hit_rect(x: f32, y: f32, strip_width: f32) -> Rect {
    let width = 28.0_f32.min(strip_width);
    Rect::new(x - width / 2.0, y - 10.0, width, 22.0)
}

fn hardware_finish(ui: &Ui, s: &State) -> bool {
    ui.mixer_finish == Finish::Original && mx::view(s) == mx::WIDE && !ui.c.graphite && !s.vintage_2005
}

/// The lit face of a console switch and the ink on it. The old enamel finish has its own face for each switch; the
/// featured looks keep their blue.
fn switch_colors(ui: &Ui, enamel: u32) -> (Color, Color) {
    let dark = Color::rgb(0x161a1d);
    if ui.mixer_finish == Finish::Original { (Color::rgb(enamel), dark) }
    else if flat::on(ui) { (Color::rgb(0x2096f3), dark) }
    else { (ui.t.main(), ui.t.on_main()) }
}

fn routing_ink(ui: &Ui, s: &State) -> Color {
    // Use the reference wiring color with the stock palette; retain customized accent colors.
    if hardware_finish(ui, s) && ui.t.accent == Color::rgb(0xa8e44a) {
        Color::rgb(0x219ede)
    } else if !s.studio && !ui.t.style.neon_3036 && !ui.t.style.vintage_2005 && !ui.t.style.graphite {
        ui.t.main()
    } else {
        ui.t.accent
    }
}

fn down_arrow(ui: &mut Ui, s: &State, kx: f32, ay: f32) {
    let a = [(kx - 3.0, ay - 6.0), (kx + 3.0, ay - 6.0), (kx + 3.0, ay - 1.0), (kx + 7.0, ay - 1.0), (kx, ay + 6.0), (kx - 7.0, ay - 1.0), (kx - 3.0, ay - 1.0)];
    ui.c.fill_polygon(&a, routing_ink(ui, s));
}

/// The arc of a send that is taken before the fader.
const PRE: Color = Color::rgb(0xffb35c);

/// The send knob from the current track into track `n`, with its level arc (none at zero).
fn send_knob(ui: &mut Ui, s: &State, n: u16, kx: f32, ky: f32, level: f64) {
    let id = KnobId::Send(s.selected_mixer, n);
    let pre = mx::pre_send(s, s.selected_mixer, n);
    // The pointer and arc must follow the same audible (or held) level.
    let target = os_model::target::Target::MixerSend(s.selected_mixer, n);
    let value = s.params.playback.get(&target).copied().unwrap_or(level).clamp(0., 1.) as f32;
    let q = if mx::view(s) == mx::WIDE { mx::full_size(s).2 } else { 1. };
    if smooth::active(s) {
        let bounds = Rect::new(kx - 13. * q, ky - 13. * q, 26. * q, 26. * q);
        let hover = ui.knob_highlight(id, ui.hovering(bounds));
        // The socket hides the cable endpoint and forms the unbroken track behind the level arc.
        ui.c.fill_circle(kx, ky, 13. * q, ui.t.knob_track);
        os_ui::kit::styled_knob(ui.c, ui.t, kx, ky, 10. * q, value, false, hover,
            os_theme::appearance::Knob::Dial);
        if value > 0. {
            ui.c.arc(kx, ky, 12. * q, 0.75 * PI, value * 1.5 * PI, 2. * q, if pre { PRE } else { ui.t.accent });
        }
        return;
    }
    if mx::view(s)==mx::WIDE||mx::view(s)==crate::rack_mixer::VIEW {console_knob(ui,id,kx,ky,10.*q,value,Color::rgb(0x9cae84),ui.hovering(Rect::new(kx-13.*q,ky-13.*q,26.*q,26.*q)));}else{mixer_knob(ui, id, kx, ky, 10.0, 13.0, value, None);}
    if value > 0.0 && (!matches!(mx::view(s),mx::WIDE|crate::rack_mixer::VIEW) || ui.mixer_finish == Finish::Original) {
        // From the knob's zero to its pointer (the arc takes a sweep, not an end angle).
        let sweep = value * 1.5 * PI;
        ui.c.arc(kx, ky, 12.5*q, 0.75 * PI, sweep, 2.0, if pre { PRE } else { routing_ink(ui, s) });
    }
}

/// The dark round mixer knob: a shaded ball inside a darker halo.
/// `arc`: Some(true) draws the red value arc from the top (pan style), Some(false) from the start.
fn mixer_knob(ui: &mut Ui, id: KnobId, cx: f32, cy: f32, r: f32, halo: f32, value: f32, arc: Option<bool>) {
    let hov = ui.knob_highlight(id, ui.hovering(Rect::new(cx - halo, cy - halo, 2.0 * halo, 2.0 * halo)));
    let look = os_ui::kit::KnobLook::Mixer { halo, arc: arc.is_some() };
    os_ui::kit::knob(ui.c, ui.t, cx, cy, r, value, arc.unwrap_or(false), look, os_ui::kit::State::hover(hov));
}

/// Gain marks beside a fader track (spec: ui/mixer.md §5, measured from FL): 6 px ticks on both sides at 0, −6, −12 and
/// −18 dB (2 px clear of the track), and faint 4 px rails between consecutive ticks (1 px clear of each tick). They
/// belong to the track: the handle covers them as it moves.
fn fader_marks(ui: &mut Ui, mx: f32, track_y1: f32, ly: &Ly) {
    let ys: Vec<f32> = [0.0, -6.0, -12.0, -18.0]
        .iter()
        .map(|&db| ly.y(HANDLE_0DB + (0.8 - fader_value(db)) * 274.0).floor())
        .filter(|&y| y < track_y1 - 1.0)
        .collect();
    let (tick, rail) = (ui.t.s(0x181a1c), ui.t.s(0x202324));
    for w in ys.windows(2) {
        let (a, b) = (w[0] + 2.0, w[1] - 1.0);
        if b > a {
            ui.c.fill_rect(Rect::new(mx - 7.5, a, 4.0, b - a), rail);
            ui.c.fill_rect(Rect::new(mx + 3.5, a, 4.0, b - a), rail);
        }
    }
    for y in ys {
        ui.c.fill_rect(Rect::new(mx - 9.5, y, 6.0, 1.0), tick);
        ui.c.fill_rect(Rect::new(mx + 3.5, y, 6.0, 1.0), tick);
    }
}

/// Fader value (0..1, 0.8 = 0 dB) of a gain in dB: the inverse of `laws::fader_gain`.
fn fader_value(db: f32) -> f32 {
    0.8 * (10.0 * 10f32.powf(db / 20.0) + 1.0).ln() / 11f32.ln()
}

/// Fader handle centred on (cx, cy): 14 × 23.
fn fader_handle(ui: &mut Ui, cx: f32, cy: f32, selected: bool, hov: bool) {
    os_ui::kit::fader_handle(ui.c, ui.t, cx, cy, selected, os_ui::kit::State::hover(hov));
}

/// The Full Mixer typeface and empty-slot styling are shared by the modern slot lists.
fn paint_slot_label(
    ui: &mut Ui, text: Rect, plugin: Option<&str>, number: usize, size: u16, classic_inset: f32, on_face: Option<Color>,
) {
    let font = Font::light(if (7..=10).contains(&size) { size + 1 } else { size }, 0).natural();
    let enamel_fx = ui.mixer_finish == console_skin::Finish::Original && !super::lemon(ui);
    let (font, ink) = if ui.c.fl_aero && plugin.is_some() {
        (Font::new(size).bold(), ui.t.text)
    } else if plugin.is_none() && ui.t.style.graphite {
        (font, ui.t.slot_text)
    } else if plugin.is_some() {
        (font, if enamel_fx { Color::rgb(0xe1ddd1) } else { ui.t.slot_text_used })
    } else {
        (if super::lemon(ui) { font } else { font.italic() }, if enamel_fx { Color::rgb(0xa8aba2) } else { ui.t.slot_text })
    };
    let ink = on_face.unwrap_or(ink);
    let placeholder;
    let name = match plugin {
        Some(name) => name,
        None => {
            placeholder = format!("{} {number}", crate::prefs::language::Language::current().text("Slot"));
            &placeholder
        }
    };
    // Centre the capitals with the chevron and controls using the metrics of the drawn face.
    let y = if ui.t.style.graphite {
        text.cy() - ui.c.line_height(font) / 2.0
    } else if super::lemon(ui) {
        (text.cy() + 0.36 * f32::from(font.size) - ui.c.ascent(font)).round()
    } else {
        text.y + classic_inset
    };
    let font = if ui.c.fl_aero && plugin.is_some() && text.h >= 24. {
        label_font(ui.c,font,name,text.w)
    } else { font };
    let y = if ui.c.fl_aero { text.cy()-ui.c.line_height(font)/2. } else { y };
    ui.c.text_clip(font, text.x, y, text.w, ink, name);
}

fn slot_label_rect(ui: &mut Ui, s: &State, track: u16, slot: u8, mut text: Rect) -> Rect {
    let color = mx::slot_color(s, track, slot).map(super::rgb);
    if let Some(icon) = mx::slot_icon(s, track, slot) {
        let size = (text.h - 2.0).clamp(4.0, 13.0).min(text.w);
        if size >= 4.0 {
            let rect = Rect::new(text.x, text.cy() - size / 2.0, size, size);
            crate::icons::draw(ui.c, icon, rect, color.unwrap_or(ui.t.slot_text_used));
            text.x += size + 3.0;
            text.w = (text.w - size - 3.0).max(0.0);
        }
    } else if let Some(color) = color && text.w >= 8.0 {
        let height = (text.h * 0.66).max(1.0);
        ui.c.fill_rrect(Rect::new(text.x, text.cy() - height / 2.0, 3.0, height), 1.0, color);
        text.x += 7.0;
        text.w -= 7.0;
    }
    text
}

const CONSOLE_LAMP_GUTTER: f32 = 14.0;

fn show_console_lights(s: &State, track: &os_model::MixerTrack) -> bool {
    (s.project.analog_console.enabled || track.console_capture.is_some()) && !track.clip_fx
        && crate::workspace_visibility::shown(mx::CONSOLE_ACTIVITY_VISIBILITY)
        && crate::workspace_visibility::shown("visible_mixer-meters")
}

/// Align the same three stacked LEDs with the upper left edge of the strip's meter.
fn console_lights(ui: &mut Ui, s: &State, track: &os_model::MixerTrack, meter: Rect) -> Rect {
    let n = track.index;
    let active = console_activity_enabled(s, track);
    let brightness = s.mixer.meters.get(usize::from(n)).map_or(0, |meter| meter.console_brightness);
    let scale = ui.c.scale;
    let snap = |value: f32| (value * scale).round() / scale;
    let w = snap(9.0);
    let h = snap(3.0);
    let step = h + snap(2.0);
    let bounds = Rect::new(snap(meter.x - 3.0) - w, snap(meter.y + 3.0), w, h + 2.0 * step);
    let bezel = bounds.outset(1.0 / scale);
    ui.c.fill_rrect_matched(bezel, 2.0, ui.t.sunken.shade(-0.15));
    use mx::meter_appearance::{Style, Surface};
    let (style, color) = Surface::Traditional.look();
    match style {
        Style::Original => {
            let unlit = ui.t.sunken.mix(color, 0.11);
            for segment in 0..3 {
                let amount = if active { (f32::from(brightness) / 10.0 - segment as f32).clamp(0.0, 1.0) } else { 0.0 };
                let idle = if active && segment == 0 { 0.50 } else { 0.0 };
                let ink = unlit.mix(color, idle + (1.0 - idle) * amount * 0.95);
                let led = Rect::new(bounds.x, bounds.y + segment as f32 * step, w, h);
                ui.c.fill_rrect_matched(led, 1.0, ink);
            }
        }
        _ => paint_console_activity(ui, bounds, Surface::Traditional, style, color, active, brightness),
    }
    ui.live(Live::ConsoleActivity(n), bezel);
    console_activity_hit(ui, n, bezel);
    bezel
}

fn console_activity_hit(ui: &mut Ui, n: u16, bounds: Rect) {
    let (action, hint) = if crate::workspace_visibility::shown(crate::analog_console::VISIBILITY) {
        (MHit::ConsoleChannel(n), if n == 0 { "Summing activity · choose summing color" } else { "Console activity · choose color and preamp" })
    } else {
        (MHit::Strip(n), if n == 0 { "Master summing activity" } else { "Channel console drive activity" })
    };
    ui.hit(bounds, Action::Mix(action), hint);
}

fn console_activity_enabled(s: &State, track: &os_model::MixerTrack) -> bool {
    let console = s.project.analog_console;
    s.project.console_capture_for(track).is_some_and(|_| track.console_capture.is_some() || console.mix_for(track) > 0)
        || (s.project.console_desk.is_none() && console.active_on(track) && console.mix_for(track) > 0)
}

fn console_slit(ui: &mut Ui, s: &State, track: &os_model::MixerTrack, meter: Rect) {
    let n = track.index;
    let active = console_activity_enabled(s, track);
    let brightness = s.mixer.meters.get(n as usize).map_or(0, |m| m.console_brightness);
    use mx::meter_appearance::{Style, Surface};
    let (style, color) = Surface::Full.look();
    let height = if style == Style::Original { 2.0 } else { 3.0 };
    let bounds = Rect::new(meter.cx() - 10.0, meter.bottom() + 1.0, 20.0, height);
    if style == Style::Original {
        let amount = f32::from(brightness) / 30.0;
        let ink = ui.t.sunken.mix(color, if active { 0.48 + 0.5 * amount } else { 0.12 });
        ui.c.fill_rrect_matched(bounds, 1.0, ink);
    } else {
        paint_console_activity(ui, bounds, Surface::Full, style, color, active, brightness);
    }
    ui.live(Live::ConsoleActivity(n), bounds.outset(1.0));
    console_activity_hit(ui, n, Rect::new(bounds.x - 3.0, bounds.y, bounds.w + 6.0, 4.0));
}

fn paint_console_activity(
    ui: &mut Ui, bounds: Rect, surface: mx::meter_appearance::Surface,
    style: mx::meter_appearance::Style, color: Color, active: bool, brightness: u8,
) {
    use mx::meter_appearance::{Style, Surface};
    let amount = if active { (f32::from(brightness) / 30.0).clamp(0.0, 1.0) } else { 0.0 };
    let horizontal = surface == Surface::Full;
    let idle = ui.t.sunken.mix(color, 0.12);
    match style {
        Style::MiniMeter => {
            ui.c.fill_rrect_matched(bounds, 1.0, idle);
            if active {
                let length = |l: f32| (l * amount).max(1.0).min(l);
                let lit = if horizontal {
                    Rect { w: length(bounds.w), ..bounds }
                } else {
                    let h = length(bounds.h);
                    Rect::new(bounds.x, bounds.bottom() - h, bounds.w, h)
                };
                ui.c.fill_rrect_matched(lit, 1.0, idle.mix(color, 0.65 + 0.35 * amount));
            }
        }
        Style::DotLeds => {
            for segment in 0..3 {
                let step = (segment as f32 + 0.5) / 3.0;
                let (x, y) = if horizontal {
                    (bounds.x + bounds.w * step, bounds.cy())
                } else {
                    (bounds.cx(), bounds.y + bounds.h * step)
                };
                let lit = (amount * 3.0 - segment as f32).clamp(0.0, 1.0);
                let lit = if active && segment == 0 { lit.max(0.42) } else { lit };
                ui.c.fill_circle(x, y, 1.5, idle.mix(color, lit));
            }
        }
        Style::Original => unreachable!("original lights use their layout's renderer"),
    }
}

/// Allocate both bars in whole device pixels so subpixel strip positions cannot favor one side.
fn stereo_lanes(meter: Rect, scale: f32) -> [Rect; 2] {
    let left = (meter.x * scale).round();
    let width = (meter.right() * scale).round() - left;
    let gap = scale.round().max(1.);
    let bar = ((width - gap) * 0.5).floor().max(1.);
    let start = left + ((width - 2. * bar - gap) * 0.5).floor();
    [start, start + bar + gap].map(|x| Rect::new(x / scale, meter.y, bar / scale, meter.h))
}

#[cfg(test)]
#[test]
fn short_studio_mixer_has_no_overlapping_controls() {
    use crate::app::App;
    use os_theme::appearance::Mixer;
    use os_theme::design::Design;
    use os_ui::Canvas;
    crate::transport::headless();
    let mut app = App::new(None);
    crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
    app.set_design(Design::Lemon, false);
    app.theme.colors.appearance.mixer = Some(Mixer::CleanModern);
    *app.state.project = crate::app::test_project();
    app.state.project.mixer[1].name = Some("Simple Bass P Line".into());
    app.state.project.mixer[1].channel_layout = 1;
    app.state.mixer.meters.resize(12, Default::default());
    app.state.mixer.layout = mx::WIDE;
    app.state.startup_layout_pending = false;
    app.state.cables.borrow_mut().animate(false);
    let shot_dir = std::env::var_os("AQUILA_SHOTS").map(std::path::PathBuf::from);
    if let Some(dir) = &shot_dir { let _ = std::fs::create_dir_all(dir); }
    for dpi in [1.0f32, 1.2, 1.5] {
        let w = 1280.0f32;
        let total_h = 800.0f32;
        app.state.screen = (w, total_h);
        let mut canvas = Canvas::new((w * dpi).round() as u32, (total_h * dpi).round() as u32, dpi).unwrap();
        app.paint(&mut canvas, None);
        if !crate::dock::active(&app.state) || !app.state.shown(Win::Mixer) {
            app.act(Action::ToggleWin(Win::Mixer));
            app.paint(&mut canvas, None);
        }
        assert!(crate::dock::active(&app.state), "Mixer must be docked at the bottom");
        for height in [240.0f32, 283.0, 340.0, 380.0, 400.0, 420.0, 460.0, 500.0, 560.0] {
            crate::dock::drag(&mut app.state, total_h - height);
            app.paint(&mut canvas, None);
            if let Some(dir) = &shot_dir {
                let path = dir.join(format!("mixer-h{height:.0}-s{:.0}.png", dpi * 100.0));
                let _ = canvas.pixmap.save_png(&path);
            }
            for track in [0u16, 1] {
                let controls: Vec<_> = app.hits.iter().filter(|h| matches!(
                    h.action,
                    Action::Knob(KnobId::MixPan(n) | KnobId::MixSep(n))
                        | Action::Mix(MHit::Polarity(n) | MHit::Swap(n) | MHit::Effects(n) | MHit::Disk(n) | MHit::Led(n) | MHit::Solo(n) | MHit::StripBypass(n) | MHit::TrackSlot(n, _))
                        | Action::Fader(n)
                        if n == track
                ) || (track == 0 && matches!(
                    h.action,
                    Action::Mix(MHit::AllEffects | MHit::Headphones | MHit::HeadphonesToggle | MHit::MasterAssistant | MHit::MasterAssistantToggle)
                ))).map(|h| (h.action.clone(), h.rect)).collect();
                let name_rect = app.live_rect(Live::MixerName(track));
                for i in 0..controls.len() {
                    for j in i + 1..controls.len() {
                        // A fader handle may sit beside polarity/swap/sep? No, check vertical overlap against switches strictly.
                        let inter = controls[i].1.intersect(&controls[j].1);
                        assert!(inter.w <= 0.5 || inter.h <= 0.5,
                            "dpi={dpi} h={height} track={track}: {:?} {:?} overlaps {:?} {:?}",
                            controls[i].0, controls[i].1, controls[j].0, controls[j].1);
                    }
                    if let Some(nr) = name_rect {
                        let inter = controls[i].1.intersect(&nr);
                        assert!(inter.w <= 0.5 || inter.h <= 0.5,
                            "dpi={dpi} h={height} track={track}: {:?} {:?} overlaps MixerName {:?}",
                            controls[i].0, controls[i].1, nr);
                    }
                }
            }
        }
    }
    crate::prefs::set_check(&crate::dock::ONE_WINDOW, false);
}

#[cfg(test)]
#[test]
fn full_mixer_controls_survive_meter_only_repaints() {
    use crate::app::App;
    use os_theme::appearance::Mixer;
    use os_ui::Canvas;
    crate::transport::headless();
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.project.mixer[1].channel_layout = 1;
    app.state.project.mixer[2].channel_layout = 2;
    app.state.project.mixer[3].channel_layout = 0;
    app.state.mixer.meters.resize(4, Default::default());
    app.state.z = vec![Win::Mixer];
    app.state.native_view = Some(Win::Mixer);
    app.state.native_detached = vec![Win::Mixer];
    app.state.startup_layout_pending = false;
    app.state.mixer.layout = mx::WIDE;
    app.state.cables.borrow_mut().animate(false);
    let knob = KnobId::Eq(1, 2, 0);
    let positions = |app: &App| [knob, KnobId::Strip(1, 1), KnobId::Strip(2, 8)].map(|id| {
        app.hits.iter().find(|h| h.action == Action::Knob(id)).expect("strip control").rect
    });
    for (finish, dpi) in [(Mixer::Original, 1.), (Mixer::Analog, 1.25), (Mixer::CleanModern, 1.5), (Mixer::Theme, 2.)] {
        app.theme.colors.appearance.mixer = Some(finish);
        let mut canvas = Canvas::new((1200. * dpi) as u32, (900. * dpi) as u32, dpi).unwrap();
        app.paint(&mut canvas, None);
        let before = positions(&app);
        let _ = app.take_damage();
        for value in [0.03f32, 0.6, 0.1] {
            for n in 1..=3 {
                let meter = &mut app.state.mixer.meters[n];
                meter.vu = [value, value * 0.8];
                meter.db = meter.vu.map(meters::to_db);
                app.damage_live(Live::Meter(n as u16));
            }
            let damage = app.take_damage().flatten().expect("meter-only damage");
            app.paint_region(&mut canvas, Some(&damage));
            assert_eq!(positions(&app), before);
            assert!(app.live_rect(Live::MixerStripControls(1)).is_some());
        }
        let mut reference = Canvas::new(canvas.pixmap.width(), canvas.pixmap.height(), dpi).unwrap();
        app.paint(&mut reference, None);
        if let Some(i) = canvas.pixmap.pixels().iter().zip(reference.pixmap.pixels()).position(|(a,b)| a != b) {
            let width = canvas.pixmap.width() as usize;
            panic!("full mixer at {dpi}x, first differing pixel at ({}, {})", i % width, i / width);
        }
    }
}

#[cfg(test)]
#[test]
fn traditional_strip_controls_survive_meter_only_repaints() {
    use crate::app::App;
    use os_ui::Canvas;
    crate::transport::headless();
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.mixer.meters.resize(4, Default::default());
    app.state.z = vec![Win::Mixer];
    app.state.native_view = Some(Win::Mixer);
    app.state.native_detached = vec![Win::Mixer];
    app.state.startup_layout_pending = false;
    app.state.mixer.layout = mx::TRADITIONAL + 3;
    app.state.mixer.vintage_layout = mx::TRADITIONAL;
    app.state.cables.borrow_mut().animate(false);
    let targets = |app: &App| {
        app.hits.iter().filter(|h| matches!(h.action,
            Action::Fader(1) | Action::Knob(KnobId::MixPan(1)) | Action::Mix(MHit::Input(1))
        )).map(|h| (h.action.clone(), h.rect)).collect::<Vec<_>>()
    };
    for (vintage, smooth, dpi) in [(false, false, 1.), (true, false, 1.25), (false, true, 1.5)] {
        app.state.vintage_2005 = vintage;
        app.state.ml_smooth = smooth;
        let mut canvas = Canvas::new((1280. * dpi) as u32, (900. * dpi) as u32, dpi).unwrap();
        app.paint(&mut canvas, None);
        let before = targets(&app);
        assert!(before.len() >= 2);
        let _ = app.take_damage();
        for value in [0.03f32, 0.6, 0.1] {
            let meter = &mut app.state.mixer.meters[1];
            meter.vu = [value, value * 0.8];
            meter.db = meter.vu.map(meters::to_db);
            app.damage_live(Live::Meter(1));
            let damage = app.take_damage().flatten().expect("meter-only damage");
            app.paint_region(&mut canvas, Some(&damage));
            assert_eq!(targets(&app), before);
            assert!(app.live_rect(Live::Meter(1)).is_some());
        }
        let mut reference = Canvas::new(canvas.pixmap.width(), canvas.pixmap.height(), dpi).unwrap();
        app.paint(&mut reference, None);
        if let Some(i) = canvas.pixmap.pixels().iter().zip(reference.pixmap.pixels()).position(|(a,b)| a != b) {
            let width = canvas.pixmap.width() as usize;
            panic!("traditional mixer at {dpi}x, first differing pixel at ({}, {})", i % width, i / width);
        }
    }
}

#[cfg(test)]
#[test]
fn stereo_meter_lanes_match_in_device_pixels() {
    for scale in [0.75, 1., 1.25, 1.5, 1.75, 2.] {
        for x in [9., 9.25, 9.5, 9.85] {
            for width in [7., 8.] {
                let lanes = stereo_lanes(Rect::new(x, 0., width, 110.), scale);
                let px = |x: f32| (x * scale).round() as i32;
                assert_eq!(px(lanes[0].right()) - px(lanes[0].x), px(lanes[1].right()) - px(lanes[1].x));
                assert!(px(lanes[1].x) > px(lanes[0].right()));
            }
        }
    }
}

fn strip_peak_meter(ui: &mut Ui, s: &State, n: u16, meter: Rect) {
    ui.live(Live::Meter(n), meter.outset(1.0));
    ui.c.fill_rrect(meter, 1.0, ui.t.sunken);
    let cfg = &s.mixer.meter_cfg;
    let Some(levels) = s.mixer.meters.get(n as usize) else { return };
    if ui.c.fl_aero {
        let scale = ui.c.scale;
        let ys=|db| meter.bottom()-meter.h*meters::frac(db,cfg.v[meters::k::FLOOR_DB],false);
        for (i,lane) in aero::lanes(meter,scale).into_iter().enumerate() {
            meter_bar(ui,lane.x,lane.w,lane.bottom(),levels.db[i],levels.hold[i],cfg,&ys);
        }
        return;
    }
    for (side, lane) in stereo_lanes(meter, ui.c.scale).into_iter().enumerate() {
        let fraction = |db| meters::frac(db, cfg.v[meters::k::FLOOR_DB], false);
        let y = meter.bottom() - meter.h * fraction(levels.db[side]);
        let hold = meter.bottom() - meter.h * fraction(levels.hold[side]);
        if y < meter.bottom() {
            ui.c.fill_rect_gradient(Rect::new(lane.x, y, lane.w, meter.bottom() - y), ui.t.meter_high, ui.t.meter_low, 0.0);
        }
        if hold < meter.bottom() && cfg.v[meters::k::HOLD_ON] >= 0.5 {
            ui.c.fill_cell(Rect::new(lane.x, hold, lane.w, 1.0 / ui.c.scale), ui.t.meter_high);
        }
    }
}

fn attached_button(ui:&mut Ui,r:Rect,label:&str,action:Action,on:bool) -> Rect {
    let effects = matches!(action, Action::Mix(MHit::Effects(_) | MHit::AllEffects));
    let primary = matches!(action, Action::Mix(MHit::AttachPlaylist | MHit::MixAssistant | MHit::AnalogConsole));
    let font = Font::new(11);
    let r = if primary {
        let scale = ui.c.scale;
        let snap = |v: f32| (v * scale).round() / scale;
        let x = snap(r.x);
        let y = snap(r.y);
        Rect::new(x, y, snap(r.right()) - x, snap(r.bottom()) - y)
    } else {
        r
    };
    let pressed = ui.down(r, &action);
    let glyph = match action {
        Action::Mix(hit) if primary && header_uses_icon(hit) => Some(hit),
        _ => None,
    };
    let hint = match action {
        Action::Mix(MHit::SoloSelection) => "Solo selected Mixer tracks",
        Action::Mix(MHit::AttachPlaylist) if on => "Detach from Arranger",
        Action::Mix(MHit::AttachPlaylist) => "Attach to Arranger",
        Action::Mix(MHit::MixAssistant) => "Mix Assistant",
        Action::Mix(MHit::AnalogConsole) => "Analog Console",
        _ => label,
    };
    let hover=ui.hit(r,action,hint.to_owned());
    if ui.t.style.neon_3036 && effects {
        neon_fx_button(ui, r, label, font, on, hover || pressed);
        return r;
    }
    if ui.t.style.neon_3036 {
        let t=ui.t;
        let ink=if primary {t.accent} else {t.note_top};
        let face=t.mixer_panel.mix(ink, if pressed {0.21} else if hover {0.15} else {0.08});
        ui.c.fill_rrect(r,3.,face);
        ui.c.stroke_rrect(r.inset(0.5),3.,1.,t.mixer_panel.mix(ink,0.44));
        let ink = os_ui::kit::button_ink_on(face, ink);
        if let Some(hit) = glyph { header_action_icon(ui.c, r, hit, on, ink, face); }
        else { ui.c.text_center(font, r, ink, label); }
        return r;
    }
    if ui.c.fl_aero {
        let face = if pressed || on { ui.t.accent } else if hover { ui.t.button_hi } else { ui.t.button };
        os_ui::aero::glass(ui.c,r,face,4.);
        if let Some(hit) = glyph { header_action_icon(ui.c, r, hit, on, ui.t.text, face); }
        else { ui.c.text_center(font, r, ui.t.text, label); }
        return r;
    }
    if primary && ui.t.style.graphite {
        let t = ui.t;
        let face = if pressed || on { t.button_hi } else if hover { t.mixer_action_hover } else { t.mixer_action_face };
        os_ui::kit::bordered(ui.c, r, 0., t.button_border, face);
        if on { ui.c.fill_cell(Rect::new(r.x, r.bottom() - 2., r.w, 2.), t.accent); }
        if let Some(hit) = glyph { header_action_icon(ui.c, r, hit, on, t.text, face); }
        else { ui.c.text_center(font, r, t.text, label); }
        return r;
    }
    if primary {
        let t = ui.t;
        let rest = if super::lemon(ui) && !on { t.button } else { t.main() };
        let base = Chrome::MixerAction.or(t, Chrome::ActiveButton.or(t, rest));
        let face = if pressed {
            Chrome::MixerActionPressed.or(t, base.shade(-0.12))
        } else if hover {
            Chrome::MixerActionHover.or(t, base.shade(0.12))
        } else {
            base
        };
        if t.style.studio() {
            lk::raised_face(ui.c, r, 4.0_f32.min(r.h / 3.0), face);
        } else {
            let rim = (ui.c.scale.round().max(1.0)) / ui.c.scale;
            ui.c.fill_rrect(r, 3.0, Chrome::MixerActionEdge.or(t, base.shade(-0.25)));
            ui.c.fill_rrect(r.inset(rim), 3.0 - rim, face);
        }
        let ink = Chrome::MixerActionInk.or(t, Chrome::ActiveInk.or(t, os_theme::design::ink_on(base)));
        let ink = os_ui::kit::button_ink_on(face, ink);
        if let Some(hit) = glyph { header_action_icon(ui.c, r, hit, on, ink, face); }
        else { ui.c.text_center(font, r, ink, label); }
        return r;
    }
    ui.c.fill_rrect(r,3.,if on{ui.t.accent}else if hover{ui.t.button_hi}else{ui.t.button});
    ui.c.text_center(font,r,if on{ui.t.s(0x171b1e)}else{ui.t.text},label);
    r
}

use crate::attached_mixer::{self as attached, EFFECT_ROW_HEIGHT, LIST_HEADER_HEIGHT, SEND_ROW_HEIGHT, Section as InspectorSection};

const INSPECTOR_GRIP: f32 = 8.;
const FULL_INSPECTOR_STRIP_MIN: f32 = 275.;
const INSPECTOR_TOOLS_H: f32 = 25.0;

#[derive(Clone, Copy)]
struct InspectorPart {
    section: InspectorSection,
    height: u16,
    open: bool,
}

impl InspectorPart {
    fn span(self) -> f32 {
        if self.height == 0 { 0. } else { f32::from(self.height) + if self.open { INSPECTOR_GRIP } else { 2. } }
    }
}

/// Keep saved preferences when the window shrinks. Only the visible allocation changes.
fn fit_inspector_sections(parts: &mut [InspectorPart; 3], budget: f32) -> f32 {
    use InspectorSection::*;
    let mut used: f32 = parts.iter().map(|part| part.span()).sum();
    for section in [Sends, Effects, Eq] {
        let part = parts.iter_mut().find(|part| part.section == section).unwrap();
        if used <= budget || !part.open || part.height == 0 { continue; }
        let before = part.span();
        let limit = (f32::from(part.height) - (used-budget)).floor() as u16;
        part.height = section.constrain(f32::from(limit), limit);
        used += part.span() - before;
    }
    for section in [Eq, Sends, Effects] {
        if used <= budget { break; }
        let part = parts.iter_mut().find(|part| part.section == section).unwrap();
        if part.height == 0 || !part.open { continue; }
        let before = part.span();
        part.height = if section == Eq { 0 } else { LIST_HEADER_HEIGHT };
        part.open = false;
        used += part.span() - before;
    }
    for part in parts.iter_mut().rev() {
        if used <= budget { break; }
        used -= part.span();
        part.height = 0;
    }
    (budget-used).max(0.)
}

pub(crate) fn attached_inspector(ui: &mut Ui, s: &State, outer: Rect, active: Option<KnobId>) {
    use crate::workspace_visibility::shown;
    let full = attached::full_strip(s);
    let layout = s.playlist.inspector_layouts.get(full);
    let input = shown(attached::INPUT_VISIBILITY) && outer.h >= 375.;
    let detail = if ui.c.ml_smooth && outer.h>=300. {32.} else {0.};
    let header_height = if input { 75. } else { 48. } + detail;
    let strip = shown(attached::FADER_VISIBILITY);
    let available = (outer.h - header_height - 4.).max(0.);
    let minimum_strip = if !strip {
        0.
    } else if full && available >= FULL_INSPECTOR_STRIP_MIN + 99. {
        FULL_INSPECTOR_STRIP_MIN
    } else {
        (available-99.).clamp(108., FULL_INSPECTOR_STRIP_MIN).min(available)
            .min(if full { FULL_INSPECTOR_STRIP_MIN } else { 146. })
    };
    let mut parts = layout.order().map(|section| {
        let open = match section {
            InspectorSection::Eq => true,
            InspectorSection::Effects => !layout.effects_collapsed,
            InspectorSection::Sends => !layout.sends_collapsed,
        };
        let height = if !section.shown() { 0 } else if open { layout.height(section, full) } else { LIST_HEADER_HEIGHT };
        InspectorPart { section, height, open }
    });
    let spare = fit_inspector_sections(&mut parts, available-minimum_strip);
    ui.c.push_clip(outer);
    ui.clip_live_controls(outer, |ui| attached_inspector_body(ui, s, outer, active, parts, spare, input, strip, header_height));
    ui.c.pop_clip();
}

fn inspector_grip(ui: &mut Ui, rect: Rect, section: InspectorSection, height: u16, limit: u16) {
    let hot = ui.hit(rect, Action::InspectorResize(section, height, limit), "Drag to resize this inspector section");
    let color = if hot { ui.t.accent } else { ui.t.inspector_grip.with_alpha(190) };
    for y in [rect.cy()-1., rect.cy()+2.] {
        ui.c.line(rect.cx()-10., y, rect.cx()+10., y, 1., color);
    }
}

fn inspector_disclosure(ui: &mut Ui, rect: Rect, section: InspectorSection, label: &str, open: bool) {
    let language = crate::prefs::language::Language::current();
    let label = language.text(label);
    let hint = format!("{} {label}", language.text(if open { "Collapse" } else { "Expand" }));
    let hot = ui.hit(rect, Action::InspectorCollapse(section), hint);
    let color = if hot { ui.t.text } else { ui.t.text_dim };
    let x = rect.x+7.;
    let y = rect.cy();
    if open {
        ui.c.fill_polygon(&[(x-3.,y-2.), (x+3.,y-2.), (x,y+2.)], color);
    } else {
        chevron(ui, x, y, true, color);
    }
    if ui.t.style.ml_smooth {
        let font = Font::new(11).bold();
        let top = rect.cy() - ui.c.line_height(font) / 2.;
        ui.c.text_clip(font, rect.x + 15., top, (rect.w - 18.).max(0.), color, label);
    } else {
        ui.c.text(Font::new(10).bold(), rect.x+15., rect.y+5., color, label);
    }
}

fn attached_effects(ui: &mut Ui, s: &State, r: Rect, open: bool) {
    use crate::app::Scroll;
    let n = s.selected_mixer;
    let t = ui.t;
    let count = mx::slot_count(s, n);
    let row_height = f32::from(EFFECT_ROW_HEIGHT);
    let header_height = f32::from(LIST_HEADER_HEIGHT);
    let visible = (((r.h-header_height)/row_height) as usize).max(1);
    let header = Rect::new(r.x, r.y, r.w-23., header_height);
    inspector_disclosure(ui, header, InspectorSection::Effects, if ui.c.ml_smooth { "Audio FX" } else { "INSERT EFFECTS" }, open);
    let plus = Rect::new(r.right()-21., r.y+2., 19., 18.);
    if count < mx::user_slot_capacity(s,n) && crate::workspace_visibility::shown(attached::ADD_SLOT_VISIBILITY) {
        let hot = ui.hit(plus, Action::Mix(MHit::AttachedAddSlot(visible)), "Add effect slot");
        if hot { ui.c.fill_rrect(plus, 3., t.button_hi); }
        let color = if hot { t.text } else { t.text_dim };
        ui.c.line(plus.cx()-4., plus.cy(), plus.cx()+4., plus.cy(), 1., color);
        ui.c.line(plus.cx(), plus.cy()-4., plus.cx(), plus.cy()+4., 1., color);
    }
    if !open { return; }
    let first = s.mixer.slot_scroll.get(&n).copied().unwrap_or(0).min(count.saturating_sub(visible));
    let list = Rect::new(r.x, r.y + header_height, r.w - 10., row_height * visible as f32);
    ui.hit(list, Action::Mix(MHit::AttachedSlotScroll(visible)), "Scroll insert effects");
    for v in 0..visible.min(count) {
        let k = mx::visible_user_slot(s, n, first + v);
        let row = Rect::new(list.x, list.y + row_height * v as f32, list.w, row_height);
        let name = Rect::new(row.x + 16., row.y, row.w - 36., row.h);
        let hover = ui.hit(name, Action::Mix(MHit::AttachedSlot(k, visible)), "Open effect or choose a plugin");
        let hover = if ui.c.ml_clear {
            ui.live(Live::MixerSlot(k), row);
            ui.hovering_effect_slot(k, row)
        } else { hover };
        let plugin = mx::slot_name(s, n, k);
        if s.fl_aero {
            let fill=if hover { t.accent_dim } else if plugin.is_some() { t.browser_title } else { t.button };
            os_ui::aero::glass(ui.c,row,fill,5.);
        } else if ui.c.ml_smooth {
            flat::smooth_slot(ui, row, plugin.is_some(), s.displayed_slot_on(n, k), hover);
        } else {
            ui.c.fill_rect(row, if hover { t.button_hi } else { t.slot });
            ui.c.line(row.x, row.bottom()-0.5, row.right(), row.bottom()-0.5, 1., t.text_dim.with_alpha(36));
        }
        ui.hit(Rect::new(row.x, row.y, 16., row.h), Action::Mix(MHit::SlotArrow(k)), "Insert effect options");
        chevron(ui, row.x + 7., row.cy(), true, t.text_dim);
        let text = slot_label_rect(ui, s, n, k, name);
        paint_slot_label(ui, text, plugin.as_deref(), first+v+1, 11, 2., None);
        ui.hit(Rect::new(row.right()-20., row.y, 20., row.h), Action::Mix(MHit::SlotLed(k)), "Enable / bypass effect");
        led(ui, row.right()-10., row.cy(), s.displayed_slot_on(n,k));
    }
    super::scrollbar(ui, Rect::new(list.right()+2., list.y, 8., list.h), true, first as f32, visible as f32, count as f32, Scroll::AttachedEffects);
}

fn attached_sends(ui: &mut Ui, s: &State, r: Rect, open: bool) {
    use crate::app::Scroll;
    let n = s.selected_mixer;
    let t = ui.t;
    let header_height = f32::from(LIST_HEADER_HEIGHT);
    let row_height = f32::from(SEND_ROW_HEIGHT);
    let show_routing = crate::workspace_visibility::shown(attached::ROUTING_VISIBILITY);
    let language = crate::prefs::language::Language::current();
    let header = Rect::new(r.x, r.y, r.w-if show_routing {61.}else{0.}, header_height);
    inspector_disclosure(ui, header, InspectorSection::Sends, if ui.c.ml_smooth { "Sends" } else { "SENDS" }, open);
    if show_routing {
        let routing = Rect::new(r.right()-61., r.y, 61., header_height);
        let hover = ui.hit(routing, Action::Mix(MHit::AttachedRouting), language.text("Edit sends and routing"));
        let label = language.text("Routing");
        let font = ui.c.fit_font(Font::new(10), label, routing.w - 6.0);
        ui.c.text_center(font, routing, if hover { t.text } else { t.text_dim }, label);
    }
    if !open { return; }
    let visible = ((r.h-header_height)/row_height) as usize;
    let routes = mx::track(s,n).map_or(&[][..], |m| m.routes.as_slice());
    let offset = s.playlist.attached.as_ref().map_or(0, |a| a.sends_scroll.get()).min(routes.len().saturating_sub(visible));
    if let Some(attached) = &s.playlist.attached { attached.sends_scroll.set(offset); }
    let list = Rect::new(r.x, header.bottom(), r.w-10., r.h-header_height);
    if routes.is_empty() {
        ui.c.text(Font::new(11), list.x+7., list.y+4., t.text_dim, language.text("No sends"));
    }
    for (v, &dst) in routes.iter().skip(offset).take(visible).enumerate() {
        let row = Rect::new(list.x, list.y + row_height * v as f32, list.w, row_height);
        let name = mx::name(s,dst);
        let color = mx::track(s,dst).and_then(|m|m.color).map(super::rgb).unwrap_or(t.text);
        let label = Rect::new(row.x+22., row.y, row.w-49., row.h);
        let hot = ui.hit(label, Action::Mix(MHit::AttachedSendLabel(dst)), format!("Send to {name}"));
        if hot { ui.c.fill_rect(row, t.button_hi); }
        ui.c.line(row.x, row.bottom()-0.5, row.right(), row.bottom()-0.5, 1., t.text_dim.with_alpha(40));
        ui.c.text_clip(Font::new(11), label.x, row.y+4., label.w, color, &name);
        let nav = Rect::new(row.x, row.y, 20., row.h);
        let hot = ui.hit(nav, Action::Mix(MHit::AttachedSelect(dst)), format!("Inspect {name}"));
        let ink = if hot { t.text } else { t.text_dim };
        let (x,y) = (nav.cx(), nav.cy());
        ui.c.polyline(&[(x-4.,y-2.),(x-4.,y+4.),(x+2.,y+4.),(x+2.,y+1.)], 1., ink);
        ui.c.line(x-1.,y+1.,x+4.,y-4.,1.,ink);
        ui.c.polyline(&[(x,y-4.),(x+4.,y-4.),(x+4.,y)], 1., ink);

        let id = KnobId::Send(n,dst);
        let knob = Rect::new(row.right()-23., row.y, 23., row.h);
        ui.hit(knob, Action::Knob(id), s.knob_hint(id));
        mixer_knob(ui, id, knob.cx(), knob.cy(), 7., 9., s.knob(id), Some(false));
        if mx::pre_send(s, n, dst) { ui.c.fill_circle(knob.x - 3., knob.cy(), 2.5, PRE); }
    }
    if list.h > 0. {
        super::scrollbar(ui, Rect::new(list.right()+2., list.y, 8., list.h), true, offset as f32, visible as f32, routes.len() as f32, Scroll::AttachedSends);
    }
}

fn attached_inspector_body(
    ui: &mut Ui, s: &State, outer: Rect, active: Option<KnobId>, parts: [InspectorPart; 3],
    spare: f32, input: bool, strip: bool, header_height: f32,
) {
    let n = s.selected_mixer;
    let language = crate::prefs::language::Language::current();
    let t = ui.t;
    ui.hit(outer, Action::Swallow, "");
    ui.live(Live::AttachedInspector, outer);

    let inset = outer.inset(6.);
    let tools = Rect::new(outer.x, outer.y, outer.w, INSPECTOR_TOOLS_H);
    let pixel = 1.0 / ui.c.scale;
    let surface = if ui.c.ml_smooth { t.inspector_panel } else { t.track_header };
    ui.c.fill_cell(tools, surface.mix(t.window_title, 0.48));
    ui.c.fill_cell(Rect::new(tools.x, tools.bottom() - pixel, tools.w, pixel), surface.mix(t.text_dim, 0.20));
    primary_header_actions(ui, s, Rect::new(inset.x, tools.y, inset.w, tools.h), true, true);
    let detail = ui.c.ml_smooth && outer.h >= 300.;
    if detail {
        smooth::region_header(ui, s, Rect::new(inset.x, tools.bottom(), inset.w, 30.));
    }
    let track_y = tools.bottom() + if detail { 32. } else { 0. };
    let name = Rect::new(inset.x, track_y + 3.0, inset.w, 18.0);
    let hot = ui.hit(name, Action::Mix(MHit::AttachedChannels), "Choose a mixer channel, including Master");
    let label_face = if hot { t.button_hi } else { surface.mix(t.text_dim, 0.07) };
    ui.c.fill_rrect(name, 2.0, label_face);
    let accent = mx::track(s, n).and_then(|track| track.color).map(super::rgb).unwrap_or(t.accent);
    ui.c.fill_cell(Rect::new(inset.x + 2.0, name.y + 3.0, 2.0, 12.0), accent);
    let label = attached::lane_name(s, n).map(str::to_owned).unwrap_or_else(|| mx::name(s, n));
    let ink = crate::theme_library::track_label_ink(accent, ui.c.presented_flat_surface(label_face));
    if ui.c.ml_smooth {
        ui.c.text(Font::new(10), name.x + 8., name.y + 4., t.text_dim, language.text("Track"));
        let text=crate::channel_icons::label(ui.c,s,n,Rect::new(name.x+40.,name.y+2.,name.w-54.,16.),t.text);
        ui.c.text_clip(Font::new(12).bold(),text.x,text.y,text.w,t.text,&label);
    } else {
        let text=crate::channel_icons::label(ui.c,s,n,Rect::new(inset.x+10.,name.y+1.,inset.w-26.,16.),ink);
        ui.c.text_clip(Font::new(12).bold(),text.x,text.y,text.w,ink,&label);
    }
    chevron(ui, name.right()-9., name.cy(), true, t.text_dim);
    if input {
        let pickup=crate::workspace_visibility::shown(crate::recording_pickup::VISIBILITY);
        let gap=if pickup {29.}else{0.};
        crate::recording_pickup::button(ui,s,n,Rect::new(inset.x,track_y+24.,25.,19.));
        let label = s.mixer.recording.inputs.get(&n).map(|i|i.label()).unwrap_or_else(||crate::prefs::language::Language::current().text("Choose input").into());
        if !attached::projection(s).buses.contains(&n) {
            attached_button(ui, Rect::new(inset.x+gap, track_y+24., inset.w-gap, 19.), &label, Action::Mix(MHit::Input(n)), false);
        } else {
            ui.c.text(Font::new(10), inset.x+gap+3., track_y+27., t.text_dim, language.text("BUS / OUTPUT"));
        }
    }
    let mut y = outer.y + header_height;
    for part in parts {
        if part.height == 0 { continue; }
        let area = Rect::new(inset.x, y, inset.w, f32::from(part.height));
        if ui.c.ml_smooth && part.section != InspectorSection::Eq {
            let band = Rect::new(area.x, area.y, area.w, f32::from(LIST_HEADER_HEIGHT));
            ui.c.fill_cell(band, t.track_header);
            ui.c.fill_cell(Rect::new(band.x, band.bottom() - pixel, band.w, pixel), t.splitter);
        } else if part.section != InspectorSection::Eq {
            ui.c.fill_cell(Rect::new(area.x, area.y, area.w, pixel), surface.mix(t.text_dim, 0.16));
        }
        match part.section {
            InspectorSection::Eq => crate::mini_eq::draw_attached(ui, s, area),
            InspectorSection::Effects => attached_effects(ui, s, area, part.open),
            InspectorSection::Sends => attached_sends(ui, s, area, part.open),
        }
        if part.open {
            inspector_grip(ui, Rect::new(area.x, area.bottom(), area.w, INSPECTOR_GRIP),
                part.section, part.height, part.height.saturating_add(spare.floor() as u16));
        }
        y += part.span();
    }
    let height = outer.bottom()-4.-y;
    if strip && height >= 80. {
        attached_fader_section(ui, s, Rect::new(inset.x, y, inset.w, height), active);
    }
}

fn attached_fader_section(ui: &mut Ui, s: &State, strip: Rect, active: Option<KnobId>) {
    if ui.c.ml_smooth && strip.h>=100. {return smooth::inspector(ui,s,strip);}
    let n = s.selected_mixer;
    let language = crate::prefs::language::Language::current();
    let track = mx::track(s,n);
    let full = crate::attached_mixer::full_strip(s);
    if full && strip.h >= FULL_INSPECTOR_STRIP_MIN {
        // Use the actual Full Mixer renderer and current skin. Only its redundant
        // header and routing deck are cropped; its DSP controls are shared.
        let area=Rect::new(strip.cx()-58.,strip.y+22.,116.,strip.h-22.);
        if n>0{
            let label=match track.map(|m|m.channel_layout){
                Some(1)=>language.text("CUSTOM STRIP").to_owned(),
                Some(2)=>language.text("VOX STRIP").to_owned(),
                _=>language.text("Standard").to_uppercase(),
            };
            attached_button(ui,Rect::new(strip.x+5.,strip.y,strip.w-49.,18.),&label,Action::Mix(MHit::AttachedLayout),false);
        }
        if crate::workspace_visibility::shown(attached::FX_VISIBILITY) {
            attached_button(ui, Rect::new(strip.right()-38., strip.y, 33., 18.), "FX",
                Action::Mix(MHit::Effects(n)), track.is_none_or(|m| m.slots_enabled) && !s.mixer.all_fx_bypassed);
            if n == 0 {
                attached_button(ui, Rect::new(strip.x+5., strip.y, 60., 18.), language.text("All FX"),
                    Action::Mix(MHit::AllEffects), !s.mixer.all_fx_bypassed);
            }
        }
        let virtual_rect=Rect::new(area.x,area.y-47.,area.w,area.h+107.);
        let mut ly=Ly::new(virtual_rect);
        ly.compression=STRIP_FADER_COMPRESSION;
        ui.c.push_clip(area);
        ui.clip_live_controls(area,|ui|strip_body(ui,s,n,area.x,virtual_rect.bottom(),active,&ly,Some(area.w),false,&Shortcuts::new()));
        ui.c.pop_clip();
    } else {
        attached_traditional(ui, s, n, strip);
    }
}

/// The attached Traditional strip has its own deck, with the same volume law and
/// peak data as the Mixer. The scale stays aligned with the handle across sizes.
fn attached_traditional(ui: &mut Ui, s: &State, n: u16, strip: Rect) {
    let language = crate::prefs::language::Language::current();
    let t = ui.t;
    let track = mx::track(s,n);
    ui.c.line(strip.x, strip.y, strip.right(), strip.y, 1., t.text_dim.with_alpha(75));
    attached_button(ui, Rect::new(strip.x+4., strip.y+8., 32., 19.), language.text("On"), Action::Mix(MHit::Led(n)), mx::audible(s, n));
    if crate::workspace_visibility::shown(attached::FX_VISIBILITY) {
        attached_button(ui, Rect::new(strip.x+42., strip.y+8., 32., 19.), "FX", Action::Mix(MHit::Effects(n)), track.is_some_and(|m|m.slots_enabled) && !s.mixer.all_fx_bypassed);
    }
    let pan = KnobId::MixPan(n);
    let knob = Rect::new(strip.right()-35., strip.y+4., 30., 28.);
    ui.c.text(Font::new(11), knob.x-27., strip.y+11., t.text_dim, language.text("Pan"));
    ui.hit(knob, Action::Knob(pan), s.knob_hint(pan));
    mixer_knob(ui, pan, knob.cx(), knob.cy(), 10., 13., s.knob(pan), Some(true));

    let fader = Rect::new(strip.x+47., strip.y+43., 24., strip.h-73.);
    let value = s.displayed_volume(n);
    let hot = ui.hit(fader.outset(5.), Action::Fader(n), mx::level_text("Volume",value));
    ui.live(Live::AttachedFader(n), fader);
    let rail = Rect::new(fader.cx()-3., fader.y-3., 6., fader.h+6.);
    ui.c.fill_rrect(rail, 3., t.sunken);
    ui.c.stroke_rrect(rail, 3., 1., t.text_dim.with_alpha(110));
    let mut previous = f32::NEG_INFINITY;
    for db in [6., 0., -6., -12., -18., -24., -30., -36., f32::NEG_INFINITY] {
        let y = fader.y + fader.h * (1. - fader_value(db).min(1.));
        if y < previous+11. || (db.is_finite() && y > fader.bottom()-10.) { continue; }
        previous = y;
        let label = if db.is_finite() { format!("{db:.0}") } else { "-inf".into() };
        let ink = if db == 0. { t.text } else { t.text_dim };
        ui.c.text_center(Font::new(11), Rect::new(fader.x-36.,y-7.,24.,14.), ink, &label);
        ui.c.line(fader.x-10.,y,fader.x-4.,y,1.,ink);
    }
    let cap = Rect::new(fader.cx()-10., fader.y+fader.h*(1.-value as f32)-10., 20., 20.);
    if ui.c.ml_smooth {
        flat::smooth_fader(ui, cap.cx(), cap.cy(), hot);
    } else {
        let light = t.inspector_fader.shade(if hot {0.17}else{0.06});
        ui.c.fill_rect_gradient(cap, light, t.inspector_fader.shade(-0.31), 2.);
        ui.c.stroke_rrect(cap, 2., 1., Color::rgb(0x151719));
        ui.c.line(cap.x+2.,cap.cy(),cap.right()-2.,cap.cy(),1.,Color::rgb(0x363b40));
    }
    let readout = Rect::new(fader.cx()-32., strip.bottom()-20., 64., 17.);
    ui.live(Live::MixerGainReadout(n), readout.outset(1.));
    ui.c.fill_rrect(readout, 3., t.sunken);
    ui.c.text_center(Font::new(11).bold(), readout, t.text, &fader_db_text(value));

    if crate::workspace_visibility::shown("visible_mixer-meters") {
        let console_lamp = track.filter(|track| show_console_lights(s, track));
        let inset = if console_lamp.is_some() { CONSOLE_LAMP_GUTTER } else { 0.0 };
        let scale = ui.c.scale;
        let meter = snap_rect_edges(Rect::new(strip.right() - 65.0 + inset, fader.y - 4.0, 40.0, fader.h + 8.0), scale);
        ui.live(Live::Meter(n),meter);
        ui.hit(meter,Action::Swallow,"Stereo output level");
        if let Some(track) = console_lamp {
            console_lights(ui, s, track, meter);
        }
        let levels = s.mixer.meters.get(n as usize);
        let db = levels.map_or([-100.;2], |m|m.db);
        let hold = levels.map_or([-100.;2], |m|m.hold);
        let face = Color::rgb(0x171a1b);
        let radius = if t.style.graphite { 0.0 } else { 4.0 };
        rack_well(ui, meter, radius, face.mix(t.text_dim, 155.0 / 255.0), face);
        let segments = 16;
        let step = (meter.h-12.) / segments as f32;
        let padding = (5.0 * scale).round() / scale;
        let width = (14.0 * scale).round() / scale;
        let columns = [meter.x + padding, meter.right() - padding - width];
        for (side, (x, level)) in columns.into_iter().zip(db).enumerate() {
            let held = ((hold[side]+60.)/4.).floor().min(15.) as i32;
            for segment in 0..segments {
                let threshold = -60. + 4. * segment as f32;
                let color = if segment == 15 { t.meter_clip } else if segment >= 13 { t.meter_high } else { t.meter_low };
                let block = Rect::new(x, meter.bottom()-6.-step*(segment+1) as f32, width, (step-2.).max(0.5));
                ui.c.fill_rrect(block, 1., if level >= threshold { color } else { color.mix(Color::rgb(0x1a1d1b),0.87) });
                if segment == held { ui.c.fill_rect(Rect::new(x, block.y, width, 1.0), color); }
            }
        }
    }
    channel_lock(ui,s,n,Rect::new(strip.right()-21.,strip.bottom()-21.,16.,16.));
}

fn mixer_title_rule(ui: &mut Ui, frame: Rect, client_top: f32) {
    let scale = ui.c.scale;
    let y = ((client_top * scale).round() - 1.0) / scale;
    ui.c.fill_cell(Rect::new(frame.x, y, frame.w, 1.0 / scale), ui.t.splitter_dark);
}

fn snap_rect_edges(rect: Rect, scale: f32) -> Rect {
    let snap = |value: f32| (value * scale).round() / scale;
    let x = snap(rect.x);
    let y = snap(rect.y);
    Rect::new(x, y, snap(rect.right()) - x, snap(rect.bottom()) - y)
}

fn rack_well(ui: &mut Ui, rect: Rect, radius: f32, border: Color, fill: Color) {
    // Both sides use the same physical inset, even when the box lands between pixels.
    let edge = 1.0 / ui.c.scale;
    let rect = snap_rect_edges(rect, ui.c.scale);
    ui.c.fill_rrect_matched(rect, radius, border);
    ui.c.fill_rrect_matched(rect.inset(edge), (radius - edge).max(0.0), fill);
}

fn slot_panel(ui: &mut Ui, s: &State, r: Rect, title_right: f32) {
    let t = ui.t;
    if s.vintage_2005 {
        let title = format!("{} - {}", crate::prefs::language::Language::current().text("Mixer"), mx::name(s, s.selected_mixer));
        let caption = Rect::new(r.x, r.y, r.w, 23.0);
        crate::vintage::window_caption(ui.c, caption);
        let width = (title_right.min(r.right() - 4.0) - r.x - 4.0).max(0.0);
        ui.c.text_clip(Font::vintage(12), r.x + 4.0, r.y + 4.0, width, t.text, &title);
        ui.hit(caption, Action::WinDrag(Win::Mixer), "Drag to move");
        if r.h >= 2.0 * TITLE_H {
            vintage_compact::inspector(ui, s, r);
        }
        return;
    }
    let n = s.selected_mixer;
    let name = mx::name(s, n);
    let caption = crate::prefs::language::Language::current().text(if s.fl_aero && !mx::inspector_left(s) {"Effects"} else {"Mixer"});
    let x = r.x + 7.0;
    let right = title_right.min(r.right() - 7.0);
    let title = Rect::new(x, r.y, (right - x).max(0.0), TITLE_H);
    let edge = 1.0 / ui.c.scale;
    if s.studio {
        // The track's name says it all.
        let font = label_font(ui.c, os_ui::kit::title_font(t, console_font(ui, s, 17)), &name, title.w);
        let y = title.cy() - ui.c.line_height(font) / 2.0;
        ui.c.text_clip(font, title.x, y, title.w, t.text, &name);
    } else {
    let label = if ui.c.fl_aero { Font::new(14).bold() } else if ui.c.graphite { Font::new(12) } else { os_ui::kit::title_font(t, console_font(ui, s, 13)) };
    let track_font = if ui.c.graphite { Font::new(12) } else { os_ui::kit::title_font(t, console_font(ui, s, 15)) };
    let label = super::standard::title(t, label);
    let track_font = super::standard::title(t, track_font);
    let divider = title.x + ui.c.text_width(label, caption) + 7.0;
    let label_y = title.cy() - ui.c.line_height(label) / 2.0;
    ui.c.text_clip(label, title.x, label_y, title.w, t.text_dim, caption);
    if divider + 9.0 < right {
        ui.c.fill_cell(Rect::new(divider, title.y + 6.0, edge, 11.0), t.text_dim.with_alpha(85));
        let track = Rect::new(divider + 7.0, title.y, right - divider - 7.0, title.h);
        let font = label_font(ui.c, track_font, &name, track.w);
        let track_y = track.cy() - ui.c.line_height(font) / 2.0;
        ui.c.text_clip(font, track.x, track_y, track.w, t.text, &name);
    }
    }
    ui.hit(title, Action::WinDrag(Win::Mixer), format!("{caption} - {name}"));
    if r.h < 2.0 * TITLE_H {
        return;
    }
    let themed = ui.mixer_finish == Finish::Theme;
    let client = Rect::new(r.x, r.y + TITLE_H, r.w, r.h - TITLE_H);
    let face = if themed { t.mixer_panel } else { t.s(0x2e3133) };
    ui.hit(client, Action::Swallow, "");
    if s.fl_aero && mx::view(s)==mx::WIDE {
        aero::full::backdrop(ui,client);
        let opacity = if aero::active(s, r.h) { 165 } else { 207 };
        os_ui::aero::panel(ui.c,client,t.mixer_panel.with_alpha(opacity),8.);
    } else if s.fl_aero { os_ui::aero::panel(ui.c,client,t.mixer_panel,6.); }
    else {ui.c.fill_cell(client, face);}
    let divider_x = if mx::inspector_left(s) {
        ((client.right() * ui.c.scale).round() - 1.0) / ui.c.scale
    } else {
        client.x
    };
    ui.c.fill_rect(Rect::new(divider_x, client.y, edge, client.h), t.splitter_dark);

    // Squish: the slot rows and the equalizer graph shrink with the height (the knob rows under
    // the graph are dropped when they no longer fit); the top and bottom rows keep their size.
    let output_visible = r.h >= 114.0 && crate::workspace_visibility::shown(mx::HARDWARE_OUTPUT_VISIBILITY);
    let output_h = if output_visible { 35.0 } else { 0.0 };
    let panel_bottom = r.bottom() - output_h;
    let room = r.h - 125.0;
    let slot_limit = ((panel_bottom - r.y - 66.0) / 330.0).clamp(0.04, 1.0);
    let kp = if aero::active(s, r.h) {
        ((panel_bottom - r.y - 115.) / 330.).clamp(0.3, 1.)
    } else { ((room - 15.0) / 503.0).clamp(0.3, 1.0).min(slot_limit) };
    let q = kp.max(0.55);
    // Recording input selector above the effects.
    if r.h < 59.0 { return; }
    crate::recording_pickup::button(ui,s,n,Rect::new(r.x+6.,r.y+29.,25.,24.));
    let combo=Rect::new(r.x+35.,r.y+29.,(r.w-41.).max(24.),24.);
    let label=s.mixer.recording.inputs.get(&n).map(|i|format!("{} - {}",i.label(),i.device)).unwrap_or_else(||crate::prefs::language::Language::current().text("(none)").into());
    let hov=ui.hit(combo,Action::Mix(MHit::Input(n)),format!("Audio input: {label}. Selecting an input arms audio recording"));
    if s.fl_aero { os_ui::aero::glass(ui.c,combo,if hov { t.button_hi } else {t.button},5.); }
    else { rack_well(ui, combo, 3.0, t.window_border, if hov { t.button } else { t.sunken }); }
    let font = console_font(ui,s,13);
    let font = label_font(ui.c, font, &label, combo.w - 20.);
    ui.c.text_clip(font,combo.x+4.,combo.y+3.,combo.w-20.,t.text,&label);
    chevron(ui,combo.right()-8.,combo.cy(),true,t.text);
    if panel_bottom - r.y < 79.0 { return; }
    let count=mx::slot_count(s,n);
    // Spend the same vertical budget on comfortably sized glass inserts.
    // The existing input, EQ, output and Details controls keep their space.
    let compact = aero::active(s,r.h);
    // A row needs 28 px of button height plus a 4 px gap.
    let list_h = if compact { 330.*kp - 33. } else { 300.*kp };
    let rows = if compact { ((list_h / 32.).floor() as usize).clamp(3,10) } else { 10 };
    let scroll = compact && count > rows;
    let first=s.mixer.slot_scroll.get(&n).copied().unwrap_or(0).min(count.saturating_sub(rows));
    let scroll_action = if scroll { MHit::AttachedSlotScroll(rows) } else { MHit::SlotScroll };
    ui.hit(Rect::new(r.x,r.y+61.,r.w,330.*kp),Action::Mix(scroll_action),"Scroll effect slots");
    if scroll {
        super::scrollbar(ui, Rect::new(r.right()-13., r.y+61., 10., list_h), true,
            first as f32, rows as f32, count as f32, crate::app::Scroll::MixerEffects);
    }
    let always_show_fx_controls = polish_full(s) || (mx::traditional(s) && crate::clean_preview::design(s).is_some());
    for visible in 0..rows {
        let i=first+visible;
        let pitch = if compact { list_h / rows as f32 } else { 30.0 * kp };
        let row = Rect::new(r.x + 6.0, r.y + 61.0 + pitch * visible as f32,
            r.w - if scroll { 21. } else { 12. }, if compact { pitch - 4. } else { 28.0 * kp });
        // Share the snapped boundary with the next row, even at fractional scale.
        let row = if ui.c.ml_clear {
            let bottom = r.y + 61.0 + pitch * (visible + 1) as f32;
            snap_rect_edges(Rect::new(row.x, row.y, row.w, bottom - row.y), ui.c.scale)
        } else { row };
        let k = mx::visible_user_slot(s,n,i);
        let plugin = mx::slot_name(s, n, k);
        let font_size = if s.fl_aero { (row.h - 2.).clamp(8., 14.) as u16 } else { (12.0 * kp.max(0.62)).round() as u16 };
        let hint = format!("FX slot {} options", i + 1);
        // The Aero insert list keeps the mix knob beside the options gear.
        // Move the hit regions with their artwork, including on empty slots.
        let power_left = s.fl_aero && row.h >= 14.;
        let pad = if compact { 30. } else { 19. };
        let gear = if compact { 25. } else { 18. };
        let left = Rect::new(row.x, row.y, pad, row.h);
        let right = Rect::new(row.right()-gear, row.y, gear, row.h);
        let (options, enable) = if power_left { (right, left) } else { (left, right) };
        let ha = ui.hit(options, Action::Mix(MHit::SlotArrow(k)), hint.clone());
        let name_w = row.w - if compact { pad + gear + 25. } else if ui.c.ml_clear { 65.0 } else { 64.0 };
        let hint = if scroll { format!("{hint} · Scroll the list · Alt+wheel to move the effect") } else { hint };
        let hn = ui.hit(Rect::new(row.x + pad, row.y, name_w, row.h), Action::Mix(MHit::SlotName(k)), hint);
        let hov = if ui.c.ml_clear { ui.hovering_effect_slot(k, row) } else { ha || hn };
        ui.live(Live::MixerSlot(k), row);
        // The Traditional views keep a knob on every slot, as their themes colour them.
        let logic = channel_strip_look(ui, s) && mx::view(s) == mx::WIDE;
        let face_ink = logic.then(|| clean::insert(ui, row, plugin.is_some(), s.displayed_slot_on(n, k), hov));
        if logic {
            // Drawn above.
        } else if s.fl_aero {
            let fill=if hov && compact { Color::rgb(0x35c9ff) }
                else if hov { t.accent_dim } else if compact && plugin.is_some() { Color::rgb(0xc0e2f1) }
                else if plugin.is_some() { t.browser_title } else { t.button };
            os_ui::aero::glass(ui.c,row,fill,if compact {8.} else {5.});
        } else if ui.c.ml_smooth {
            flat::smooth_slot(ui, row, plugin.is_some(), s.displayed_slot_on(n, k), hov);
        } else if ui.c.graphite {
            let fill = if hov && ui.c.ml_clear { t.slot.mix(t.insert_knob_ring, 0.24) } else if hov { t.button } else if plugin.is_some() { t.slot } else { face };
            ui.c.fill_cell(row, fill);
            ui.c.fill_cell(Rect::new(row.x, row.bottom() - edge, row.w, edge), t.mixer_separator);
        } else if themed {
            let fill = if hov { t.slot.mix(t.text, 0.10) } else { t.slot };
            rack_well(ui, row, t.style.radius_small.min(row.h * 0.5), t.window_border, fill);
        } else if ui.mixer_finish == Finish::CleanModern && mx::view(s)==mx::WIDE {
            ui.c.fill_rect(row.inset(1.), if t.style.neon_3036 { if hov { t.button } else { t.slot } } else { Color::rgb(if hov {0x383838} else {0x2c2c2c}) });
        } else if super::lemon(ui) {
            let face = if hov { ui.t.s(0x2f3335) } else { ui.t.s(0x2a2d2f) };
            rack_well(ui, row, lk::r_btn(t).min(row.h / 2.0), t.splitter_dark, face);
        } else {
            let face = if hov { t.s(0x2f3335) } else { t.s(0x2a2d2f) };
            rack_well(ui, row, 0.0, t.splitter_dark, face);
        }
        if power_left {
            let size = (row.h - 2.).min(if compact {18.} else {15.});
            crate::icons::draw(ui.c, crate::icons::Icon::Gear,
                Rect::new(options.cx()-size/2., options.cy()-size/2., size, size),
                if ha { os_ui::aero::WHITE } else { t.text });
        } else if ui.c.graphite && plugin.is_none() {
            ui.c.text_center(Font::new(10), Rect::new(row.x, row.y, 19.0, row.h), t.text_dim, "+");
        } else if !logic || plugin.is_some() || hov {
            let ink = face_ink.unwrap_or(ui.t.tx(0xc4ccd0));
            chevron(ui, row.x + 10.0, row.cy(), true, if ha && !logic { ui.t.tx(0xffffff) } else { ink });
        }
        let text = if compact { Rect::new(row.x+pad, row.y, name_w-1., row.h) }
            else { Rect::new(row.x + 19.0, row.y, row.w - 66.0, row.h) };
        if logic && plugin.is_none() {
            // Nothing to mix or switch in an empty slot.
            paint_slot_label(ui, text, None, i + 1, font_size, 4.0 * kp, face_ink);
            continue;
        }
        let text = slot_label_rect(ui, s, n, k, text);
        paint_slot_label(ui, text, plugin.as_deref(), i + 1, font_size, 4.0 * kp, face_ink);
        let mix = KnobId::SlotMix(n, k);
        let mix_rect = if compact { Rect::new(right.x-25.,row.y,25.,row.h) }
            else { Rect::new(row.right() - 46.0, row.y, if ui.c.ml_clear { 28.0 } else { 26.0 }, row.h) };
        let mix_hot = ui.hit(mix_rect, Action::Knob(mix), s.knob_hint(mix));
        let power_hover = ui.hit(enable, Action::Mix(MHit::SlotLed(k)), "Mute / solo  (ctrl)0..9");
        if power_left {
            if plugin.is_some() {
                let on = s.displayed_slot_on(n,k);
                let radius = (enable.h * 0.46).min(if compact {11.} else {8.});
                let color = if on { os_ui::aero::lime(ui.c) } else { os_ui::aero::ICE };
                os_ui::aero::orb(ui.c, enable.cx(), enable.cy(), radius,
                    if power_hover { color.shade(0.20) } else { color });
                let d = radius * 0.78;
                crate::icons::draw(ui.c, crate::icons::Icon::Power,
                    Rect::new(enable.cx()-d, enable.cy()-d, 2.*d, 2.*d), t.text);
            } else {
                let color = if s.displayed_slot_on(n,k) { os_ui::aero::ICE } else { t.text_dim };
                os_ui::aero::orb(ui.c,enable.cx(),enable.cy(),4.,color);
            }
        }
        if compact {
            let hot = ui.knob_highlight(mix, mix_hot);
            if plugin.is_some() || hot {
                os_ui::aero::dial(ui.c,mix_rect.cx(),mix_rect.cy(),9.,s.knob(mix),hot,false);
            }
            continue;
        }
        if ui.c.graphite && !always_show_fx_controls && plugin.is_none() && !ui.knob_highlight(mix, ui.hovering(row)) { continue; }
        let full_q = (q * mx::full_size(s).2).min((row.h - 2.0) / 23.6).min(1.05);
        if mx::view(s) == mx::WIDE && !always_show_fx_controls {
            console_skin::full_insert_knob(ui, mix, row.right() - 33.0, row.cy(), full_q, s.knob(mix));
        } else {
            let appearance = ui.t.appearance;
            let knob_scale = if appearance.insert_full_knob && !appearance.insert_decorations_custom
                && !appearance.insert_face_custom
            {
                full_q
            } else if appearance.insert_custom {
                kp.min((row.h - 2.0) / 28.0).min(26.0 / 28.0)
            } else {
                q
            };
            insert_knob(ui, mix, row.right() - 33.0, row.cy(), knob_scale, s.knob(mix), always_show_fx_controls || traditional::refined(s));
        }
        if power_left { continue; }
        let on = s.displayed_slot_on(n, k);
        let x = row.right() - 10.0;
        if always_show_fx_controls {
            preview_enable_square(ui, x, row.cy(), on);
        } else if let Some(ink) = face_ink.filter(|_| on) {
            ui.c.fill_circle(x, row.cy(), 3.5, ink);
        } else {
            led(ui, x, row.cy(), on);
        }
    }
    let mut add=Rect::new(r.x+6.,r.y+61.+list_h,r.w-12.,if compact {29.} else {28.*kp});
    if crate::workspace_visibility::shown(mx::DELETE_EXTRA_SLOT_VISIBILITY) && mx::has_extra_slot(s, n) {
        add.w -= 25.0;
        let delete = Rect::new(add.right() + 2.0, add.y, 23.0, add.h);
        let hover = ui.hit(delete, Action::Mix(MHit::DeleteExtraSlot), mx::DELETE_EXTRA_SLOT_HINT);
        ui.c.fill_rrect_matched(delete, 3.0, if hover { t.button_hi } else { t.button });
        ui.c.text_center(console_font(ui, s, 12), delete, t.text, "−");
    }
    let add_action = if scroll { MHit::AttachedAddSlot(rows) } else { MHit::AddSlot };
    let hover=ui.hit(add,Action::Mix(add_action),"Add another effect slot (up to 63)");
    if s.fl_aero {os_ui::aero::button(ui.c,add,os_ui::kit::State::hover(hover));}
    else {ui.c.fill_rrect_matched(add, 3.0, if hover { t.button_hi } else { t.button });}
    let font = if s.fl_aero {Font::new((add.h-3.).clamp(8.,13.) as u16).bold()} else {console_font(ui, s, (12.0 * kp.max(0.70)).round() as u16)};
    let range = format!("{}–{} / {}", first + 1, (first + rows).min(count), count);
    let range_width = ui.c.text_width(font, &range);
    let text_y = add.cy() - ui.c.line_height(font) / 2.0;
    ui.c.text_clip(font, add.x + 6.0, text_y, add.w - range_width - 18.0, t.text, crate::prefs::language::Language::current().text("+ Add slot"));
    ui.c.text_clip(font, add.right() - range_width - 6.0, text_y, range_width + 1.0, t.text_dim, &range);
    let sep = r.y + 61.0 + 330.0 * kp;
    ui.c.fill_cell(Rect::new(r.x + 6.0, sep, r.w - 12.0, edge), t.splitter_dark);

    let eq_h = panel_bottom - 5.0 - (sep + 6.0);
    if eq_h >= 30.0 && crate::workspace_visibility::shown("visible_mixer-eq") {
        let space = Rect::new(r.x + 6.0, sep + 6.0, r.w - 12.0, eq_h);
        if traditional::refined(s) || ui.c.graphite {
            crate::mini_eq::draw_traditional(ui, s, space);
        } else {
            crate::mini_eq::draw(ui, s, space);
        }
    }
    if output_visible {
        ui.c.fill_cell(Rect::new(r.x + 6.0, panel_bottom, r.w - 12.0, edge), t.splitter_dark);
        let row = Rect::new(r.x + 6., panel_bottom + 5., r.w - 12., 24.);
        let language = crate::prefs::language::Language::current();
        let output = language.text("Hardware out");
        let label = mx::track(s, n).and_then(|track| track.hardware_output.as_ref()).map_or_else(
            || format!("{output}: {}", language.text("Off")),
            |out| format!("{output}: {} / {}", u32::from(out.first) + 1, u32::from(out.first) + 2),
        );
        let hover = ui.hit(row, Action::Mix(MHit::HardwareOutput(n)), "Send this channel to an additional pair on your audio interface");
        let font = label_font(ui.c, console_font(ui, s, 13), &label, row.w - 24.);
        os_ui::kit::combo(ui.c, ui.t, row, &label, font, os_ui::kit::State::hover(hover));
    }
}

/// Small solid chevron centred on (x, y), pointing right or left.
pub fn chevron(ui: &mut Ui, x: f32, y: f32, right: bool, c: Color) {
    let d = if right { 1.0 } else { -1.0 };
    let mut g = Glyph::new();
    g.polygon(&[(x - 2.5 * d, y - 4.5), (x + 2.5 * d, y), (x - 2.5 * d, y + 4.5)]);
    ui.c.glyph(c, &g);
}

fn peak_columns(ui: &mut Ui, face: Rect, db: [f32; 2], ink: Color) {
    let gap = 19.0;
    let width = ((face.w - gap - 12.0) / 2.0).min(11.0);
    let labels_y = face.bottom() - 10.0;
    let top = face.y + 6.0;
    let height = labels_y - top - 2.0;
    let y_at = |db: f32| top + height * (-db / 60.0).clamp(0.0, 1.0);
    let low = ui.t.meter_low;
    let high = ui.t.meter_high;
    let hot = ui.t.meter_clip;
    for (side, label) in ["L", "R"].into_iter().enumerate() {
        let x = if side == 0 { face.cx() - gap / 2.0 - width } else { face.cx() + gap / 2.0 };
        let rail = Rect::new(x, top, width, height);
        ui.c.fill_rrect(rail.outset(1.0), 2.0, ink.with_alpha(90));
        ui.c.fill_rrect(rail, 1.5, Color::rgb(0x222825));
        ui.c.push_clip(rail.inset(0.75));
        let level = y_at(db[side]);
        for (upper, lower, color) in [(-8., -60., low), (0., -8., high)] {
            let y = level.max(y_at(upper));
            let end = y_at(lower);
            if db[side] >= lower && end > y {
                ui.c.fill_rect(Rect::new(x, y, width, end - y), color);
            }
        }
        if db[side] >= 0.0 {
            ui.c.fill_rect(Rect::new(x, top, width, 3.0), hot);
        }
        ui.c.pop_clip();
        ui.c.text_center(Font::new(8).bold(), Rect::new(x, labels_y, width, 9.), ink, label);
    }
    for (db, label) in [(0., "0"), (-30., "-30"), (-60., "-60")] {
        if db == -30. && height < 25.0 { continue; }
        let rect = Rect::new(face.cx() - gap / 2.0, y_at(db) - 4.0, gap, 8.0);
        ui.c.text_center(Font::new(7), rect, ink, label);
    }
}

fn peak_window(ui:&mut Ui,r:Rect,m:Option<&meters::Meter>,clipped:bool) {
    if ui.t.style.vintage_2005 {
        let levels = m.map_or([0.0; 2], |meter| {
            meter.db.map(|db| (((db + 60.0) / 4.0).floor() + 1.0).clamp(0.0, 16.0) / 16.0)
        });
        themed::vintage_meter(ui, r, levels, clipped, "PEAK");
        return;
    }
    ui.c.fill_rrect(r,4.0,Color::rgb(0x171e1a));
    ui.c.stroke_rrect(r,4.0,1.0,Color::rgb(0x8b8573));
    for (side,tag) in ["L","R"].iter().enumerate() {
        let db=m.map_or(-100.0,|m|m.db[side]);
        let x=r.x+12.0+side as f32*(r.w-25.0)*0.5;
        let w=(r.w-32.0)*0.5;let h=r.h-20.0;
        for i in 0..16 {let lit=db>=-60.0+i as f32*4.0;
            let c=if i>=15{0xe9654c}else if i>=13{0xe8c65c}else{0x8fba71};
            ui.c.fill_rect(Rect::new(x,r.bottom()-12.0-(i+1) as f32*h/16.0,w,(h/16.0-1.0).max(1.0)),if lit{Color::rgb(c)}else{Color::rgb(0x2a352c)});
        }
        ui.c.text_center(Font::new(8),Rect::new(x,r.bottom()-11.0,w,10.0),Color::rgb(0xddd9c2),tag);
    }
    ui.c.text(Font::new(8),r.x+3.0,r.y+2.0,Color::rgb(0xddd9c2),"0");
    ui.c.fill_circle(r.right()-5.0,r.y+5.0,2.0,if clipped{Color::rgb(0xf05c43)}else{Color::rgb(0x4d4936)});
    ui.c.fill_rect(Rect::new(r.x+3.0,r.y+3.0,r.w-6.0,1.0),Color::rgb(0x69736a));
}

// One continuous geometry for every EQ strip. Value visibility never changes knob size.
fn eq_knob_layout(row:f32)->(f32,f32,f32) {
    let scale=(row/50.).min(1.);
    (scale,24.*scale,11.*scale)
}

#[cfg(test)]
mod eq_label_tests {
    #[test]
    fn compact_mixer_gives_fader_space_to_knobs() {
        use super::*;
        for height in [435.,650.,800.,997.] {
            let r=Rect::new(0.,83.,900.,height);
            let ly=Ly::new(r);
            let k=scale(r);
            assert!(((ly.y(981.)-ly.y(692.))/(289.*k)-0.88).abs()<0.00001);
            assert!(ly.y(620.) > 130.+490.*k);
            assert!((ly.y(981.)-(130.+779.*k+72.)).abs()<0.001,"bottom remains fixed");
            let gap=ly.y(PAN_Y)-ly.y(LED_Y);
            assert!(gap>=21. && gap<29.5,"mute and pan targets remain separate");
            let travel=ly.y(750.8+27.4)-ly.y(750.8);
            assert!((travel-27.4*fader_scale(r)).abs()<0.001,"drag scale follows rendered fader");
        }
    }

    #[test]
    fn eq_scaling_is_continuous_and_never_hides_knobs() {
        let mut previous=0.;
        // Includes the former 22, 34 and 50 px transitions and the smallest vocal rows.
        for step in 100..=570 {
            let row=step as f32/10.;
            let (scale,cy,radius)=super::eq_knob_layout(row);
            assert!(radius>0. && radius>=previous,"knob shrank while row grew at {row}");
            if step>100 {assert!(radius-previous<0.023,"size jump at {row}");}
            assert!(8.*scale < cy-radius-0.5*scale,"label overlaps knob");
            assert!(cy+radius+2.5*scale < row,"knob leaves row");
            if row>=50. {assert!(cy+radius+2.5*scale <= row-12.,"knob overlaps value");}
            previous=radius;
        }
    }
}

fn console_font(_ui:&Ui,s:&State,size:u16)->Font {if s.vintage_2005 {return Font::vintage(size.min(12)).bold();} if mx::view(s)==mx::WIDE {Font::light(if size>=7 && size<=10 {size+1}else{size},0).natural()}else{Font::new(size)}}

pub(crate) fn label_font(canvas: &mut os_ui::Canvas, font: Font, label: &str, width: f32) -> Font {
    if canvas.fl_aero {
        let mut f=font;
        while f.size>10 && canvas.text_width(f,label)>width {f.size-=1;}
        return f;
    }
    if canvas.graphite { return font; }
    let mut fitted = font;
    while fitted.size > 5 && canvas.text_width(fitted, label) > width {
        fitted.size -= 1;
        if font.width != 0 {
            fitted.width = (font.width * fitted.size / font.size).max(1);
        }
    }
    canvas.fit_font(fitted, label, width)
}

fn fitted_center(canvas: &mut os_ui::Canvas, font: Font, area: Rect, ink: Color, label: &str) {
    if canvas.graphite {
        let mut font = font;
        while font.size > 8 && canvas.text_width(font, label) > area.w + 4.0 { font.size -= 1; }
        canvas.text_center(font, area, ink, label);
        return;
    }
    let font = label_font(canvas, font, label, area.w);
    canvas.push_clip(area);
    if canvas.text_width(font, label) <= area.w {
        canvas.text_center(font, area, ink, label);
    } else {
        let height = canvas.line_height(font);
        canvas.text(font, area.x, area.cy() - height / 2., ink, label);
    }
    canvas.pop_clip();
}

fn mic_pre_header(ui: &mut Ui, s: &State, n: u16, menu: Rect, capture: Option<&os_model::ConsoleCapture>, ink: Color, hover_ink: Color) {
    let title = Rect::new(menu.x, menu.y, (menu.w - 6.).max(1.), menu.h);
    let font = console_font(ui, s, 9);
    let language = crate::prefs::language::Language::current();
    let label = if ui.c.graphite && ui.c.text_width(font, language.text("MIC PRE")) > title.w { language.text("PRE") } else { language.text("MIC PRE") };
    fitted_center(ui.c, font, title, ink, label);
    let model = capture.map_or("Standard", crate::analog_console::capture_label);
    let over = ui.hit(menu, Action::Mix(MHit::MicPre(n)), format!("Mic Pre: {model} · select model"));
    let x = menu.right() - 3.;
    ui.c.fill_polygon(&[(x-2.,menu.cy()-2.),(x+2.,menu.cy()-2.),(x,menu.cy()+1.)], if over { hover_ink } else { ink });
}

fn compact_mic_pre(ui: &mut Ui, s: &State, track: &os_model::MixerTrack, area: Rect) {
    let header = Rect::new(area.x, area.y, area.w, 10.);
    let dial = Rect::new(area.x, header.bottom(), area.w, area.h - header.h);
    let id = crate::analog_console::mic_pre_knob(track);
    let ink = if ui.c.graphite { ui.t.text } else if channel_strip_look(ui, s) { ui.t.text_dim } else { Color::rgb(0xd1a77e) };
    mic_pre_header(ui, s, track.index, header, crate::analog_console::mic_pre(track), ink, ui.t.accent);
    let hot = ui.hit(dial, Action::Knob(id), s.knob_hint(id));
    ui.live(Live::MixerStripControls(track.index), area.outset(2.));
    let radius = (dial.h * 0.39).min(10.).min(dial.w * 0.40);
    console_knob(ui, id, dial.cx(), dial.cy(), radius, s.knob(id), ink, hot);
}

fn channel_controls_style(ui:&mut Ui,s:&State,n:u16,active:Option<KnobId>,r:Rect,full:bool,compact:bool) {
    let language = crate::prefs::language::Language::current();
    let mut readout = None;
    if n==0 || r.h<80.0 || mx::track(s,n).is_some_and(|m|m.channel_layout==0) {return;}
    let vintage = s.vintage_2005 && full;
    let logic = full && channel_strip_look(ui, s);
    let vocal=mx::track(s,n).is_some_and(|t|t.is_vocal());
    let row=(r.h/if vocal {8.0}else{6.0}).min(if logic {54.0}else if full {74.0}else{57.0});
    let fixed_values = row >= 50.0;
    // On short strips the last readout can extend into the space below the controls.
    let damage = Rect::new(r.x, r.y, r.w, r.h + if fixed_values { 0.0 } else { 22.0 });
    ui.live(Live::MixerStripControls(n), damage.outset(4.0));
    let control_scale = if full { mx::full_size(s).2 } else { 1. };
    let radius=if compact{((row-10.)*0.5).clamp(3.,10.)}else{(row*0.22).min((row-13.0)*0.5).clamp(3.0,11.0)};
    let inline_preamp = full && mx::track(s, n).is_some_and(|m| !m.clip_fx) && crate::analog_console::preamp_visible();
    let capture = mx::track(s, n).and_then(crate::analog_console::mic_pre);
    let controls=[("LOW CUT",None,0xc8c2ad),("DRIVE",None,0xd1a77e),("HIGH",Some(2),0xc98b73),("MID",Some(1),0x89b593),("LOW",Some(0),0x84a7c1),("COMP",None,0xcbb578),("DS",None,0x91b9c9),("TUNE",None,0xb9a0d1)];
    let order:&[usize]=if vocal {&[7,0,1,2,3,4,5,6]}else{&[0,1,2,3,4,5]};
    for (position,&i) in order.iter().enumerate() {
        let (label,band,color)=&controls[i];
        let label_ink = if s.fl_aero {ui.t.text} else if ui.c.graphite || logic { ui.t.text_dim } else { Color::rgb(*color) };
        let hover_ink = if ui.c.graphite || logic { ui.t.accent } else { Color::rgb(0xffecc8) };
        let y=r.y+position as f32*row;
        if s.fl_aero && full && row>=28. {
            aero::full::processor(ui,Rect::new(r.x,y,r.w,row));
        } else if full {ui.c.line(r.x+3.,y+row-1.,r.right()-3.,y+row-1.,0.5,if logic {ui.t.mixer_strip_dark}else{Color::rgb(0x363b3f)});}else{ui.c.fill_rrect(Rect::new(r.x,y,r.w,row-2.0),3.0,ui.t.s(0x292d2d));}
        if i==0 || i==5 {
            let left=Rect::new(r.x,y,r.w*0.54,10.0);
            let left_label=if i==5 {language.text("Comp").to_uppercase()}else if ui.c.graphite && r.w < 70. {"HPF".to_owned()}else{language.text(*label).to_owned()};
            fitted_center(ui.c, console_font(ui,s,9),left,label_ink,&left_label);
            let right = Rect::new(left.right(), y, r.w * 0.46, 10.);
            let tame_menu = i == 5 && crate::workspace_visibility::shown("visible_mixer-tame-mode");
            let label_rect = if tame_menu { Rect::new(right.x, y, (right.w - 6.).max(1.), right.h) } else { right };
            fitted_center(ui.c, console_font(ui,s,9),label_rect,label_ink,language.text(if i==0 {"GATE"}else{"TAME"}));
            if tame_menu {
                let hard = mx::track(s, n).is_some_and(|track| track.tame_hard);
                let mode = if hard { "Hard" } else { "Soft" };
                let hovered = ui.hit(right, Action::Mix(MHit::TameMode(n)), format!("Tame mode: {mode}"));
                let caret = if hovered { hover_ink } else { label_ink };
                ui.c.fill_polygon(&[(right.right()-5.,y+3.),(right.right()-1.,y+3.),(right.right()-3.,y+6.)],caret);
            }
            if i==5 {ui.c.fill_polygon(&[(left.right()-5.0,y+3.0),(left.right()-1.0,y+3.0),(left.right()-3.0,y+6.0)],label_ink);}
            if i==5 {let profile=mx::track(s,n).map(|t|t.strip[5]).unwrap_or(0).min(5) as usize;ui.hit(left,Action::Mix(MHit::CompProfile(n)),format!("Compressor profile: {}",os_dsp::channel_strip::PROFILES[profile].name));}
        } else if i == 1 && full && inline_preamp {
            let left = Rect::new(r.x, y, r.w * 0.54, 10.0);
            let ink = label_ink;
            fitted_center(ui.c, console_font(ui,s,9), Rect::new(left.x, y, left.w - 6.0, 10.0), ink, language.text("DRIVE"));
            let kind = mx::track(s, n).map_or(0, |track| track.strip[6].min(3) as usize);
            // The dropdown arrow sits between the Drive knob and the right half, aligned with the knob row.
            let cy = y + 10.0 + (row - 12.0) * 0.45;
            let bh = (row - 16.0).clamp(10.0, 20.0);
            let arrow_left = (r.x + r.w * 0.27 + radius + 3.0 * control_scale + 0.5).min(left.right() - 4.0);
            let hit = Rect::new(arrow_left, cy - bh * 0.5, (left.right() - arrow_left).max(4.0), bh);
            let hover = ui.hit(hit, Action::Mix(MHit::DriveType(n)), format!("Drive type: {}", os_dsp::channel_strip::DRIVE_TYPES[kind]));
            ui.c.fill_polygon(&[(left.right()-5.0,y+3.0),(left.right()-1.0,y+3.0),(left.right()-3.0,y+6.0)], if hover { hover_ink } else { ink });
            let right = Rect::new(left.right(), y, r.w * 0.46, 10.0);
            mic_pre_header(ui, s, n, right, capture, ink, hover_ink);
        } else if i == 1 && full {
            let left = Rect::new(r.x, y, r.w * 0.54, 10.0);
            let ink = label_ink;
            fitted_center(ui.c, console_font(ui,s,9), Rect::new(left.x, y, left.w - 6.0, 10.0), ink, language.text("DRIVE"));
        }else{
            let scale=if band.is_some()&&!compact&&!full{eq_knob_layout(row).0}else{1.};
            ui.c.text_center(console_font(ui,s,(8.*scale).round().max(2.) as u16),Rect::new(r.x,y,if i==7 {r.w*0.35}else if i==1 {r.w*0.54}else{r.w},10.*scale),label_ink,language.text(*label));
        }
        if i == 5 && full && crate::workspace_visibility::shown("visible_mixer-meters") {
            let meter = Rect::new(r.x + r.w * 0.56, y + row - 4.0, r.w * 0.40, 2.);
            ui.live(Live::TameReduction(n), meter.outset(1.));
            let db = s.mixer.meters.get(n as usize).map_or(0.0, |level| level.tame_reduction);
            if db >= 0.05 {
                ui.c.fill_rect(meter, Color::rgb(0x151b20));
                let width = meter.w * (db / 18.).clamp(0., 1.);
                ui.c.fill_rect(Rect::new(meter.x, meter.y, width, meter.h), Color::rgb(0xf0af6e));
            }
        }
        let cy=y+10.0+(row-12.0)*0.45;
        if i==1 && (!full || !inline_preamp) {
            let kind=mx::track(s,n).map(|t|t.strip[6]).unwrap_or(0).min(3) as usize;
            let bh=(row-16.0).clamp(10.0,20.0);
            let b=Rect::new(r.x+r.w*0.54,cy-bh*0.5,r.w*0.46-1.0,bh);
            let hover=ui.hit(b,Action::Mix(MHit::DriveType(n)),format!("Drive type: {}",os_dsp::channel_strip::DRIVE_TYPES[kind]));
    if !(full) {
            ui.c.fill_rrect(b,3.0,if hover{ui.t.button_hi}else{ui.t.s(0x202729)});
            ui.c.stroke_rrect(b,3.0,1.0,ui.t.s(0x59636a));
    }
    if full {console_skin::button(ui,b,false,hover,label_ink);}
            fitted_center(ui.c, console_font(ui,s,9),Rect::new(b.x,b.y,b.w-6.0,b.h),label_ink,language.text(os_dsp::channel_strip::DRIVE_TYPES[kind]));
            ui.c.fill_polygon(&[(b.right()-6.0,b.cy()-1.0),(b.right()-2.0,b.cy()-1.0),(b.right()-4.0,b.cy()+2.0)],label_ink);
        }
        if i==7 {
            let m=mx::track(s,n).unwrap();
            let power=Rect::new(r.x+r.w*0.37,y+1.,11.,7.);
            let hot = ui.hit(power.outset(1.),Action::Mix(MHit::TunePower(n)),if m.tune_enabled {"Tune ON: click to bypass without changing settings"}else{"Tune OFF: no tuning delay. Click to enable"});
            if s.vintage_2005 {
                crate::vintage::recess(ui.c, power, Color::rgb(if hot {0x53676d} else {0x303d42}));
                let lamp = Rect::new(power.cx() - 2.0, power.cy() - 1.0, 4.0, 2.0);
                ui.c.fill_rect(lamp, Color::rgb(if m.tune_enabled {0xb7d573} else {0x566448}));
            } else {
                ui.c.fill_rrect(power,3.,if m.tune_enabled {Color::rgb(0x94be79)}else{Color::rgb(0x51585c)});
                ui.c.fill_circle(if m.tune_enabled{power.right()-3.5}else{power.x+3.5},power.cy(),2.3,Color::rgb(0xe1e5dc));
            }
            let label=if m.tune_learn!=0 {language.text("Listening").to_owned()}else if m.tune[2]==0 {language.text("Learn").to_owned()}else{
                let scale=match m.tune[2] {1=>"maj",2=>"min",3=>"h.min",4=>"m.min",5=>"M.pent",6=>"m.pent",7=>"blues",8=>"dor",9=>"phr",10=>"lyd",11=>"mix",_=>"loc"};
                format!("{} {}",os_dsp::snaptune::KEYS[m.tune[1].min(11) as usize].split(" /").next().unwrap(),scale)
            };
            let b=Rect::new(r.x+r.w*0.49,cy-7.,r.w*0.50,14.);
            let hover=ui.hit(b,Action::Mix(MHit::TuneLearn(n)),if m.tune_learn!=0 {"Listening to this vocal: play a varied phrase (6 seconds of voiced notes). Click to cancel.".into()}else{format!("Suggested/manual key: {} {}. Click to learn; right-click to set key / scale.",os_dsp::snaptune::KEYS[m.tune[1].min(11) as usize],os_dsp::snaptune::SCALES[m.tune[2].min(12) as usize])});
    if !(full) {
            ui.c.fill_rrect(b,3.,if hover{ui.t.button_hi}else{ui.t.s(0x202729)});
            ui.c.stroke_rrect(b,3.,1.,ui.t.s(0x59636a));
    }
    if full {console_skin::button(ui,b,m.tune_learn!=0,hover,label_ink);}
            if s.vintage_2005 {
                fitted_center(ui.c, console_font(ui,s,8), b.inset(2.0), Color::rgb(0xc0ccd0), &label);
            } else {
                fitted_center(ui.c, console_font(ui,s,8),b,label_ink,&label);
            }
        }
        let (first, second) = if let Some(b) = band {
            (KnobId::Eq(n, *b, 0), Some(KnobId::Eq(n, *b, 1)))
        } else {
            match i {
                7 => (KnobId::Strip(n, 8), None),
                6 => (KnobId::Strip(n, 7), None),
                1 if inline_preamp => (KnobId::Strip(n, 2), Some(if capture.is_some() {KnobId::ConsolePreamp(n)} else {KnobId::StandardPreamp(n)})),
                1 => (KnobId::Strip(n, 2), None),
                0 => (KnobId::Strip(n, 0), Some(KnobId::Strip(n, 3))),
                _ => (KnobId::Strip(n, 1), Some(KnobId::Strip(n, 4))),
            }
        };
        for (k, id) in std::iter::once(first).chain(second).enumerate() {
            let cx=if i==6{r.cx()}else{r.x+r.w*(if k==0{0.27}else{0.73})};
            let (cy,radius,scale)=if full {
                let top=10.;
                let bottom = row - 2.0 - (row - 36.0).clamp(0.0, 12.0);
                // Include the molded cap's shadow in the vertical clearance.
                let radius=(13.*control_scale).min(((bottom-top)/2.5).max(2.5));
                (y+(top+bottom)*0.5,radius,1.)
            } else if band.is_some() {
                let (scale,cy,radius)=if compact{(1.,10.+(row-12.)*0.45,radius)}else{eq_knob_layout(row)};
                if !full {ui.c.text_center(console_font(ui,s,(7.*scale).round().max(2.) as u16),Rect::new(cx-10.0,y,20.0,8.*scale),ui.t.text_dim,if k==0 {"dB"}else{"Hz"});}
                (y+cy,radius,scale)
            }else{(y+10.0+(row-12.0)*0.45,radius,1.)};
            let hit = if vintage {
                let top = if i == 1 && inline_preamp { 10.0 } else { 0.0 };
                Rect::new(cx - radius - 2.0, cy - radius - 2.0, 2.0 * radius + 4.0, 2.0 * radius + 4.0)
                    .intersect(&Rect::new(r.x, y + top, r.w, row - top))
            } else {
                Rect::new(cx-radius-3.*scale,y+10.*scale,radius*2.+6.*scale,(row-12.*scale).max(1.))
            };
            let hovered = ui.hit(hit,Action::Knob(id),s.knob_hint(id));
            // A vertical drag travels over adjacent bands. Keep the drag highlight on its owner.
            let lit = active.map_or(hovered, |dragged| dragged == id);
            let cap=label_ink;
            let v=s.knob(id);
            if full && s.fl_aero && radius>=8. && !ui.mixer_skin.uses(crate::mixer_skin::Part::Knob) {
                let hot=ui.knob_highlight(id,lit);
                ui.c.fill_circle(cx,cy+1.5,radius+1.,Color::rgb(0x075485).with_alpha(80));
                ui.c.stroke_circle(cx,cy,radius+0.7,1.,os_ui::aero::WHITE);
                os_ui::aero::dial(ui.c,cx,cy,radius,v,hot,false);
            } else if full {console_skin::knob(ui,id,cx,cy,radius,v,cap,lit);}else{
            ui.c.fill_circle(cx,cy+scale,radius+1.5*scale,Color::rgb(0x141718));
            ui.c.fill_circle(cx,cy,radius+0.5*scale,mix(cap,Color::rgb(0x202627),0.35));
            ui.c.fill_circle(cx,cy-0.7*scale,radius-1.2*scale,mix(cap,Color::rgb(0x515550),0.24));
            let angle=(-225.0+270.0*v)*PI/180.0;
            let tip=(cx+angle.cos()*(radius-1.4*scale),cy+angle.sin()*(radius-1.4*scale));
            ui.c.polyline(&[(cx+angle.cos()*radius*0.25,cy+angle.sin()*radius*0.25),tip],(1.8*scale).max(0.5),Color::rgb(0xf3edd9));
            }
            if !fixed_values && active != Some(id) {continue;}
            let db = match id {
                KnobId::Eq(_, _, 0) => Some((v * 2.0 - 1.0) * 18.0),
                KnobId::ConsolePreamp(_) | KnobId::StandardPreamp(_) => Some((v - 0.5) * 48.0),
                _ => None,
            };
            let unit_gap = if ui.c.graphite { " " } else { "" };
            let text=if let Some(db) = db {
                if ui.c.graphite && db.abs() < 0.05 { "0.0 dB".into() }
                else if ui.c.graphite { format!("{db:+.1} dB") }
                else { format!("{db:+.0}dB") }
            } else { match id {
                KnobId::Eq(..)=>{let hz=os_dsp::mixer::eq_frequency((v*65536.0).round() as i32);if hz>=1000.0 {format!("{:.1}{unit_gap}kHz",hz/1000.0)}else{format!("{hz:.0}{unit_gap}Hz")}},
                KnobId::Strip(_,0)=>if v==0.0{"\u{2013}".into()}else{format!("{:.0}{unit_gap}Hz",os_dsp::channel_strip::cut_hz(v))},
                _=>if v==0.0{"\u{2013}".into()}else{format!("{:.0}%",v*100.0)},
            }};
            if fixed_values {
                if i == 1 && inline_preamp && k == 0 && !logic {
                    let area = Rect::new(r.x + 2.0, y + row - 12.0, r.w * 0.54 - 4.0, 9.0);
                    fitted_center(ui.c, console_font(ui,s,8), area, cap, &text);
                    continue;
                }
                let value_box = Rect::new(cx-19.,y+row-13.,38.,11.);
                let value_box = if matches!(id, KnobId::ConsolePreamp(_) | KnobId::StandardPreamp(_)) {
                    value_box.intersect(&Rect::new(r.x + r.w * 0.54 + 1.0, y, r.w * 0.46 - 2.0, row))
                } else { value_box };
                if logic {
                    // A control that is out shows nothing; the others their value, brighter once moved.
                    let value_box = Rect::new(value_box.x, value_box.y - 3., value_box.w, value_box.h);
                    let resting = v == 0.0 || (v - id.default_value() as f32).abs() < 0.0001;
                    let text = if db.is_some() && text == "+0dB" { "0dB" } else { text.as_str() };
                    if v != 0.0 || db.is_some() { fitted_center(ui.c, console_font(ui,s,9), value_box, if resting { ui.t.text_faint } else { ui.t.text }, text); }
                    continue;
                }
                if full && !ui.c.graphite {ui.c.fill_rrect(value_box,2.,Color::rgb(0x14191c));}
                if full && ui.c.graphite { fitted_center(ui.c, Font::new(9), value_box, ui.t.text, &text); }
                else if full {ui.c.text_center(console_font(ui,s,9).bold(),value_box,Color::rgb(0xf1eee5),&text);}
                else {fitted_center(ui.c, console_font(ui,s,9),Rect::new(cx-18.,y+row-12.,36.,9.),ui.t.tx(0xd7d4c6),&text);}
            } else if active == Some(id) {
                let label = db.map_or(text, |db| format!("{db:+.1} dB"));
                let font = console_font(ui, s, 10).bold();
                let width = (ui.c.text_width(font, &label) + 8.0).ceil().max(22.0).min(r.w);
                // Include the outer ring and molded shadow in every skin.
                let bottom = cy + (radius * 1.30).max(radius + 3.0 * scale);
                let badge = Rect::new((cx - width / 2.0).clamp(r.x, r.right() - width), bottom + 2.0, width, 16.0);
                readout = Some((id, badge, label, font));
            }
        }
    }
    // Draw after all rows so the temporary value stays readable over tight row spacing.
    // No hit target: the readout never steals the ongoing drag or changes knob geometry.
    if let Some((id, box_r, label, font)) = readout {
        ui.live(Live::MixerKnobReadout(id), box_r);
        let value_ink = if vintage {
            crate::vintage::metal(ui.c, box_r, Color::rgb(0x68777c));
            ui.c.fill_rect(box_r.inset(2.0), Color::rgb(0x26383c));
            Color::rgb(0xc4d9cf)
        } else {
            ui.c.fill_rrect(box_r,3.,ui.t.main());
            ui.t.on_main()
        };
        fitted_center(ui.c, font, box_r.inset(1.0), value_ink, &label);
    }
}

fn knobs_switch(ui:&mut Ui,s:&State,n:u16,r:Rect){
 let language=crate::prefs::language::Language::current();
 let bypass=mx::track(s,n).is_some_and(|m|m.strip_bypassed);
 let hover=ui.hit(r,Action::Mix(MHit::StripBypass(n)),if bypass {"STRIP bypassed (down) — click to restore the channel knobs. Plugin slots and parametric EQ are separate."}else{"STRIP active (up) — click to bypass the channel knobs, keeping their settings. Plugin slots and parametric EQ are separate."});
 if ui.c.graphite {
     let button = Rect::new(r.x, r.cy() - 7., r.w, 14.);
     fitted_center(ui.c, Font::new(8), Rect::new(r.x - 4., r.cy() - 24., r.w + 8., 10.), ui.t.text_dim, language.text("STRIP"));
     let face = if hover { ui.t.button_hi } else { ui.t.mixer_strip };
     if s.fl_aero {
         let tint = if bypass { face } else { os_ui::aero::lime(ui.c) };
         os_ui::aero::glass(ui.c, button, tint, 4.);
     } else { os_ui::kit::bordered(ui.c, button, 0., ui.t.splitter_dark, face); }
     ui.c.text_center(Font::new(8), button, ui.t.text, language.text(if bypass { "OFF" } else { "ON" }));
     if !bypass {
         let px = 1. / ui.c.scale;
         ui.c.fill_cell(Rect::new(button.x + px, button.bottom() - 2. * px, button.w - 2. * px, px), ui.t.accent);
     }
     return;
 }
 let ink=if bypass {ui.t.h(0xe4b583)}else{ui.t.h(0xa7d994)};
 fitted_center(ui.c, console_font(ui,s,if r.w<20. {7}else{8}).bold(),Rect::new(r.x-2.,r.y,r.w+4.,10.),ui.t.text,language.text("STRIP"));
 // A two-ended rocker in a small faceplate, rather than a sliding thumb.
 let plate=Rect::new(r.x+1.,r.y+12.,r.w-2.,23.);
 if ui.t.style.vintage_2005 {
     console_skin::button(ui, plate, !bypass, hover, ink);
     console_skin::lamp(ui, plate.cx(), plate.cy(), !bypass, ink, 3.0);
     ui.c.text_center(Font::vintage(7).bold(), Rect::new(r.x-2.,r.y+36.,r.w+4.,8.), ink, language.text(if bypass { "BYP" } else { "ON" }));
     return;
 }
 if mx::view(s)!=mx::WIDE {
 ui.c.fill_rrect(plate.outset(1.),2.,ui.t.s(0x10181a));
 ui.c.fill_rrect(plate,2.,if hover {ui.t.tx(0xb0b9b5)}else{ui.t.s(0x798682)});
 let rocker=Rect::new(plate.x+2.,plate.y+2.,plate.w-4.,plate.h-4.);
 ui.c.fill_rect(rocker,ui.t.tx(0xa7b1ac));
 let middle=rocker.cy();
 let (raised_y,pressed_y)=if bypass {(rocker.y,middle)}else{(middle,rocker.y)};
 ui.c.fill_rect(Rect::new(rocker.x,pressed_y,rocker.w,rocker.h/2.),ui.t.tx(0x8d9a93));
 ui.c.fill_rect(Rect::new(rocker.x,raised_y,rocker.w,rocker.h/2.),ui.t.tx(0xe3e6da));
 ui.c.line(rocker.x,middle,rocker.right(),middle,1.,ui.t.s(0x65766d));
 // The raised end casts a shallow edge; opposite end sits inside the frame.
 let edge=if bypass {rocker.y}else{rocker.bottom()-2.};
 ui.c.fill_rect(Rect::new(rocker.x,edge,rocker.w,2.),ui.t.tx(0xbac3b6));
 ui.c.fill_rect(Rect::new(rocker.cx()-1.,if bypass {rocker.bottom()-5.}else{rocker.y+3.},2.,2.),ink);
 }
 if mx::view(s)==mx::WIDE {console_skin::rocker(ui,plate,!bypass,hover);}
 ui.c.text_center(console_font(ui,s,7).bold(),Rect::new(r.x-2.,r.y+36.,r.w+4.,8.),ink,language.text(if bypass{"BYP"}else{"ON"}));
}


fn headphones_controls(ui:&mut Ui,s:&State,r:Rect,compact:bool){
 let language=crate::prefs::language::Language::current();
 let on=s.headphones.on;
 if ui.c.graphite && !compact && mx::view(s) == mx::WIDE {
     let gap = 4.;
     let width = (r.w - gap) * 0.5;
     let label = Rect::new(r.x, r.y, r.w, 12.);
     ui.c.text_center(Font::new(8), label, ui.t.text_dim, language.text("MONITORING"));
     let icon = Rect::new(r.x, label.bottom() + 4., width, 18.);
     let toggle = Rect::new(icon.right() + gap, icon.y, width, icon.h);
     let hover = ui.hit(icon, Action::Mix(MHit::Headphones), "Choose a headphone correction profile");
     console_skin::button(ui, icon, false, hover, ui.t.accent);
     let (x, y) = (icon.cx(), icon.cy());
     ui.c.arc(x, y, 5., PI, PI, 1.4, ui.t.glyph);
     for side in [-1., 1.] { ui.c.fill_cell(Rect::new(x + side * 4.5 - 1., y, 2., 4.), ui.t.glyph); }
     let hover = ui.hit(toggle, Action::Mix(MHit::HeadphonesToggle), "Enable or bypass headphone correction");
     let ink = console_skin::button(ui, toggle, on, hover, ui.t.accent);
     ui.c.text_center(Font::new(9), toggle, ink, language.text(if on { "ON" } else { "OFF" }));
     ui.c.text_center(Font::new(8), Rect::new(r.x, icon.bottom() + 4., r.w, 12.), ui.t.text_dim, language.text("Monitor only"));
     return;
 }
 let icon=Rect::new(r.x, r.y,if compact{19.}else{38.},if compact{24.}else{34.});
 let hint=if s.headphones.name.is_empty(){language.text("Choose headphones — searchable correction profiles for monitoring only").into()}else{format!("{} | {} | {}",s.headphones.name,language.text(if on{"ON"}else{"OFF"}),language.text("Click to choose headphones. Monitoring only; never exported."))};
 let hover=ui.hit(icon,Action::Mix(MHit::Headphones),hint);
    if !(mx::view(s)==mx::WIDE) {
 ui.c.fill_rrect(icon,4.,if hover{ui.t.button_hi}else{ui.t.s(0x263237)});
    }
    if mx::view(s)==mx::WIDE {console_skin::button(ui,icon,on,hover,Color::rgb(0x9fb986));}
 let enamel = mx::view(s)==mx::WIDE && ui.mixer_finish == console_skin::Finish::Original;
 let (ink_main, ink_dim) = if enamel { (Color::rgb(0xe1ddd1), Color::rgb(0xa8aba2)) } else { (ui.t.text, ui.t.text_dim) };
 let cx=icon.cx();let cy=icon.cy()-1.;let k=if compact{0.65}else{1.};let c=if on{ui.t.accent}else{ink_main};
 // Draw a familiar headband with two ear cups using vector primitives.
 let pts:Vec<_>=(0..=16).map(|i|{let a=std::f32::consts::PI+i as f32*std::f32::consts::PI/16.;(cx+a.cos()*10.*k,cy+a.sin()*10.*k)}).collect();
 for p in pts.windows(2){ui.c.line(p[0].0,p[0].1,p[1].0,p[1].1,2.*k,c);}
 for side in [-1.,1.]{ui.c.fill_rrect(Rect::new(cx+side*9.*k-2.5*k,cy-2.*k,5.*k,10.*k),2.*k,c);}
 let sw=Rect::new(r.right()-if compact{13.}else{22.},r.y+1.,if compact{12.}else{20.},if compact{22.}else{31.});
 let hover=ui.hit(sw,Action::Mix(MHit::HeadphonesToggle),if on{"Headphone correction ON (up) — click to bypass"}else{"Headphone correction OFF (down) — click to enable"});
    if !(mx::view(s)==mx::WIDE) {
 ui.c.fill_rrect(sw,2.,if hover{ui.t.tx(0xb0b9b5)}else{ui.t.s(0x798682)});
 let inner=sw.inset(2.);let half=inner.h/2.;
 ui.c.fill_rect(Rect::new(inner.x,inner.y,inner.w,half),ui.t.tx(if on{0x8d9a93}else{0xe3e6da}));
 ui.c.fill_rect(Rect::new(inner.x,inner.y+half,inner.w,half),ui.t.tx(if on{0xe3e6da}else{0x8d9a93}));
 ui.c.fill_rect(Rect::new(inner.cx()-1.,if on{inner.y+3.}else{inner.bottom()-5.},2.,2.),if on{ui.t.accent}else{ui.t.s(0x3f4943)});
    }
    if mx::view(s)==mx::WIDE {console_skin::rocker(ui,sw,on,hover);}
 if !compact {
  ui.c.text_center(console_font(ui,s,8).bold(),Rect::new(r.x,r.y+39.,r.w,12.),ink_main,language.text(if on{"PHONES ON"}else{"PHONES OFF"}));
  if !s.studio {
      let monitor=language.text("Monitor only");
      let monitor=if ui.c.graphite { monitor.to_owned() } else { monitor.to_uppercase() };
      ui.c.text_center(console_font(ui,s,8),Rect::new(r.x,r.y+54.,r.w,12.),ink_dim,&monitor);
  }
 }
}

fn master_assistant_controls(ui:&mut Ui,s:&State,r:Rect,compact:bool) {
    let language=crate::prefs::language::Language::current();
    let enamel = mx::view(s)==mx::WIDE && ui.mixer_finish == console_skin::Finish::Original;
    let (ink_main, ink_dim) = if enamel { (Color::rgb(0xe1ddd1), Color::rgb(0xa8aba2)) } else { (ui.t.text, ui.t.text_dim) };
    let on=crate::master_assistant::enabled(s);
    let font = console_font(ui, s, if compact { 7 } else { 8 }).bold();
    let full = language.text("MASTER ASSIST").to_owned();
    let title = if (compact || ui.c.text_width(font, &full) > r.w - 2.0) && !ui.c.graphite {
        language.text("Master").to_uppercase()
    } else { full };
    ui.c.text_center(font, Rect::new(r.x, r.y, r.w, 11.), ink_main, &title);
    let clean = ui.c.graphite && !compact;
    let power = Rect::new(r.x, r.y+14., if clean { (r.w-3.)/2. } else if compact {14.} else {23.}, if clean {18.} else {23.});
    let open=Rect::new(power.right()+3.,power.y,r.right()-power.right()-3.,power.h);
    let hover=ui.hit(power,Action::Mix(MHit::MasterAssistantToggle),if on {"Master Assistant ON — click to bypass in playback and export"}else{"Master Assistant OFF — click to enable in playback and export"});
    if !(mx::view(s)==mx::WIDE) {
    ui.c.fill_rrect(power,3.,if hover {ui.t.button_hi}else if on {ui.t.a(0x50694a)}else{ui.t.s(0x303b33)});
    }
    if mx::view(s)==mx::WIDE {console_skin::button(ui,power,on,hover,Color::rgb(0x9fb986));}
    ui.c.text_center(console_font(ui,s,if compact {7}else{8}).bold(),power,if on {ui.t.accent}else{ink_dim},if compact {if on {"I"}else{"O"}}else{language.text(if on {"ON"}else{"OFF"})});
    let hover=ui.hit(open,Action::Mix(MHit::MasterAssistant),"Open Master Assistant controls — oXygen engine; normal song exports include it when enabled");
    if !(mx::view(s)==mx::WIDE) {
    ui.c.fill_rrect(open,3.,if hover {ui.t.button_hi}else{ui.t.s(0x34443a)});
    ui.c.stroke_rrect(open,3.,1.,ui.t.s(0x65765d));
    }
    if mx::view(s)==mx::WIDE {console_skin::button(ui,open,false,hover,Color::rgb(0x9fb986));}
    ui.c.text_center(console_font(ui,s,if compact {7}else{9}).bold(),open,ink_main,if compact {"..."}else{language.text("OPEN")});
}

fn vertical_rect(left:f32,width:f32,ly:&Ly)->Rect {
    Rect::new(left+3.,ly.y(PANEL_Y0)+3.,width-6.,(ly.y(LED_Y)-46.-ly.y(PANEL_Y0)-3.).max(0.))
}
/// Same inspector, fixed master, frame and scrolling origin as the ordinary Full mixer.
pub(crate) fn vertical_panes(s:&State,outer:Rect)->Vec<crate::rack_mixer::Pane>{
    let r=super::frame_rects(s,Win::Mixer,outer).0;if r.h<2.*TITLE_H{return vec![];}
    let width = channel_width(s, 0);
    let left = s.vintage_2005 || mx::inspector_left(s);
    let panel_w=mx::effects_panel_width();
    let x = r.x + if left { panel_w } else { 0.0 };
    let bank = InsertBank::new(s);
    let start = pixel_grid(s, x) + width + bank.master_gap;
    let area = Rect::new(start, r.y + TITLE_H, x + r.w - panel_w - 7.0 - start, r.h - TITLE_H);
    let ly = Ly::for_state(r, s);
    let scroll = bank.scroll(s, area.w, width);
    let origin = bank.origin(s, area, width);
    bank.visible(scroll, area.w).filter(|(_, slot)| slot.width > 0.0).filter_map(|(n, slot)| {
        let rect = vertical_rect(origin + slot.left(), slot.width, &ly);
        let clip = rect.intersect(&area);
        (!clip.is_empty()).then_some(crate::rack_mixer::Pane { track: n, rect, clip })
    }).collect()
}

pub(crate) fn vertical_pane_height(outer:Rect)->f32{{let mut ly=Ly::new(outer);ly.compression=STRIP_FADER_COMPRESSION;vertical_rect(0.,128.,&ly).h}}

pub(crate) fn mixer_height_for_editor(height:f32)->f32{FIXED_H+(height+23.)*(REF_H-FIXED_H)/(490.+289.*(1.-STRIP_FADER_COMPRESSION))}

// Native channel-strip and full-mixer controls share the selected finish.
fn console_knob(ui: &mut Ui, id: KnobId, x:f32, y:f32, r:f32, value:f32, color:Color, hover:bool) {
    console_skin::knob(ui,id,x,y,r,value,color,hover);
}

#[cfg(test)]
mod short_docked_tests {
    use super::*;
    use crate::app::App;

    fn luma(p: tiny_skia::PremultipliedColorU8) -> i32 {
        (i32::from(p.red()) + i32::from(p.green()) + i32::from(p.blue())) / 3
    }

    #[test]
    fn studio_mixer_pan_and_power_clear_readout_at_all_heights() {
        let mut app = App::new(None);
        app.set_design(os_theme::Design::Lemon, false);
        app.state.startup_layout_pending = false;
        app.state.project.mixer[1].channel_layout = 1;
        app.state.project.mixer[1].volume = Some(0.8);
        app.state.project.mixer[0].volume = Some(0.8);
        if !app.state.shown(Win::Mixer) {
            app.act(Action::ToggleWin(Win::Mixer));
        }
        app.state.native_view = Some(Win::Mixer);
        let shots = std::env::var_os("AQUILA_SHOTS").map(std::path::PathBuf::from);
        if let Some(dir) = &shots {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut failures = Vec::new();
        for scale in [1.0_f32, 1.2, 1.5] {
            for mixer_h in [240.0_f32, 283.0, 340.0, 420.0, 560.0, 680.0, 760.0, 860.0, 960.0] {
                let mut c = os_ui::Canvas::new((1100.0 * scale) as u32, (mixer_h * scale) as u32, scale).unwrap();
                app.paint(&mut c, None);
                if let Some(dir) = &shots {
                    if scale == 1.0 || (scale == 1.2 && matches!(mixer_h as u32, 340 | 560 | 680 | 860)) {
                        let name = format!("mixer-h{}-s{}.png", mixer_h as u32, (scale * 100.0).round() as u32);
                        let _ = c.pixmap.save_png(dir.join(name));
                    }
                }
                if crate::master_assistant::AVAILABLE && mixer_h >= 680.0 {
                    if !app.hits.iter().any(|h| h.action == Action::Mix(MHit::MasterAssistant)) {
                        failures.push(format!("scale={scale} h={mixer_h}: Master Assistant button missing"));
                    }
                }
                let Some(pan_hit) = app.hits.iter().rev().find(|h| h.action == Action::Knob(KnobId::MixPan(1))).map(|h| h.rect) else {
                    continue;
                };
                let Some(fader_hit) = app.hits.iter().rev().find(|h| h.action == Action::Fader(1)).map(|h| h.rect) else {
                    continue;
                };
                let Some(power_hit) = app.hits.iter().rev().find(|h| h.action == Action::Mix(MHit::StripBypass(1))).map(|h| h.rect) else {
                    failures.push(format!("scale={scale} h={mixer_h}: StripBypass(1) hit missing while pan is shown"));
                    continue;
                };
                // Measure the actual top row of the dark "0.0" readout box directly below the pan knob
                // at x left of the knob disc (so it is never occluded by the knob itself).
                let probe_x = ((pan_hit.cx() - 18.0) * scale).round() as u32;
                let y_start = (pan_hit.cy() * scale).round() as u32;
                let y_end = (fader_hit.y * scale).round().max(y_start as f32) as u32;
                let box_top = (y_start..y_end).find(|&y| {
                    let p = c.pixmap.pixel(probe_x, y).unwrap();
                    p.red() < 28 && p.green() < 28 && p.blue() < 32
                });
                let Some(box_top) = box_top else {
                    continue;
                };
                // Find the pan knob's actual top pixel (outer arc/pointer rim) along its vertical centerline.
                let cx = (pan_hit.cx() * scale).round() as u32;
                let scan_top = ((pan_hit.y - 6.0).max(0.0) * scale).round() as u32;
                let panel_bg = luma(c.pixmap.pixel(probe_x, box_top.saturating_sub(2)).unwrap());
                // Find the vertical center of the pan disc from the bottom-most bright pointer/arc gap or top rim.
                // Find the vertical center of the pan disc from the centered white needle (search +/-1 px for fractional HiDPI rounding).
                let needle_ys: Vec<u32> = (scan_top..box_top)
                    .filter(|&y| {
                        (cx.saturating_sub(1)..=(cx + 1).min(c.pixmap.width() - 1)).any(|x| {
                            let p = c.pixmap.pixel(x, y).unwrap();
                            p.red() > 150 && p.green() > 150 && p.blue() > 150
                        })
                    })
                    .collect();
                let (Some(&needle_top), Some(&needle_bot)) = (needle_ys.first(), needle_ys.last()) else {
                    failures.push(format!("scale={scale} h={mixer_h}: could not locate pan needle (panel_bg={panel_bg})"));
                    continue;
                };
                // track::pan: disc = r - width - 1, needle from 0.35*disc to disc - 1.
                let knob_r = 13.0 * mx::full_size(&app.state).2.min(1.15);
                let width_px = (knob_r * 0.2).clamp(1.6, 2.8);
                let disc = knob_r - width_px - 1.0;
                let p0 = disc * 0.35;
                let p1 = (disc - 1.0).max(1.0);
                let needle_mid_logical = (needle_top + needle_bot) as f32 / (2.0 * scale);
                let pan_cy = needle_mid_logical + (p0 + p1) / 2.0;
                let pan_bottom = pan_cy + knob_r;
                let box_top_logical = box_top as f32 / scale;
                // Check: the pan knob's outer ring must not be clipped by or touch the "0.0" box.
                if pan_bottom > box_top_logical {
                    failures.push(format!(
                        "scale={scale} h={mixer_h}: pan knob overlaps \"0.0\" box (pan_cy={pan_cy:.2}, pan_bottom={pan_bottom:.2} > box_top={box_top_logical:.2}, diff={:.2} px)",
                        pan_bottom - box_top_logical
                    ));
                }
                // Check: Track 1's power button center aligns with the pan knob center (within 1.0 px).
                let power_cy = power_hit.cy();
                if (power_cy - pan_cy).abs() > 1.0 {
                    failures.push(format!(
                        "scale={scale} h={mixer_h}: power button misaligned with pan knob (power_cy={power_cy:.2}, pan_cy={pan_cy:.2}, diff={:+.2} px)",
                        power_cy - pan_cy
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn short_docked_mixer_fader_clears_readout_box() {
        let mut app = App::new(None);
        app.set_design(os_theme::Design::Lemon, false);
        app.state.startup_layout_pending = false;
        if !app.state.shown(Win::Mixer) {
            app.act(Action::ToggleWin(Win::Mixer));
        }
        // Paint the Studio Mixer directly at the exact heights from risultati/mixer-14/.
        app.state.native_view = Some(Win::Mixer);
        for scale in [1.0_f32, 1.2, 1.5] {
            for mixer_h in [240.0_f32, 283.0, 340.0, 420.0, 560.0] {
                let mut c = os_ui::Canvas::new((1100.0 * scale) as u32, (mixer_h * scale) as u32, scale).unwrap();
                for vol in [0.8_f64, 1.0, 0.0] {
                    app.state.project.mixer[1].volume = Some(vol);
                    app.paint(&mut c, None);
                    let Some(fader_hit) = app.hits.iter().rev().find(|hit| hit.action == Action::Fader(1)).map(|hit| hit.rect) else {
                        continue;
                    };
                    let gap_y = (fader_hit.y * scale).round() as u32;
                    let x0 = ((fader_hit.cx() - 8.0) * scale).round() as u32;
                    let x1 = ((fader_hit.cx() + 8.0) * scale).round() as u32;
                    let bright = (x0..x1).filter(|&x| {
                        let p = c.pixmap.pixel(x, gap_y).unwrap();
                        p.red() > 150 && p.green() > 150 && p.blue() > 150
                    }).count();
                    assert_eq!(bright, 0, "scale={scale} mixer_h={mixer_h} vol={vol}: fader cap touches/overlaps the \"0.0\" box (bright={bright} px at y={gap_y}, hit={fader_hit:?})");
                    if vol == 0.0 {
                        let below_y = ((fader_hit.bottom() + 2.0) * scale).round() as u32;
                        let bright_lo = (x0..x1).filter(|&x| {
                            let p = c.pixmap.pixel(x, below_y).unwrap();
                            p.red() > 150 && p.green() > 150 && p.blue() > 150
                        }).count();
                        assert_eq!(bright_lo, 0, "scale={scale} mixer_h={mixer_h} vol=0.0: fader cap intrudes below track (bright_lo={bright_lo} px at y={below_y}, hit={fader_hit:?})");
                    }
                }
            }
        }
    }
}
