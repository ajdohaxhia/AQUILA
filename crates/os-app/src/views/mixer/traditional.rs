// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// Copyright (C) 2026 ItsAlphaNeon
//! Traditional stock mixer geometry, sharing the current mixer actions and audio state.
use super::*;

mod alt;

pub(super) fn alt_active(s: &State) -> bool {
    mx::traditional(s) && matches!(layout_index(s), mx::ALT_1_LAYOUT | mx::ALT_2_LAYOUT)
}

pub(super) fn alt_fader_per_px(s: &State, r: Rect) -> f64 {
    1.0 / f64::from(alt::Geometry::new(s, r.y + TITLE_H, r.bottom()).travel())
}

pub(super) fn refined(s: &State) -> bool {
    mx::traditional(s) && !s.vintage_2005 && !s.neon_3036
}

fn layout_index(s: &State) -> u8 {
    if s.vintage_2005 { 0 } else { s.mixer.traditional_layout }
}
pub fn width(s: &State) -> f32 {
    if s.vintage_2005 { return 30.0; }
    if layout_index(s) == mx::ULTRA_COMPACT_LAYOUT { return 26.0; }
    if layout_index(s) == mx::ALT_1_LAYOUT { return 132.; }
    if layout_index(s) == mx::ALT_2_LAYOUT { return 96.; }
    if s.ml_clear { return [60., 68., 58., 72., 82., 90., 64., 132.][layout_index(s).min(7) as usize]; }
    if s.ml_smooth { return [56., 63., 58., 64., 72., 82., 66., 108.][layout_index(s).min(7) as usize]; }
    let stock = [40., 48., 40., 44., 64., 80., 56., 132.][layout_index(s).min(7) as usize];
    crate::clean_preview::design(s).and_then(|d| d.mixer_strip_width).unwrap_or(stock)
}
// Vertical layout at the default 1080p window (spec §7): absolute y for a window top of 83;
// bottom-anchored values are offsets from the window bottom.
const CARD_BOTTOM_INSET: f32 = 3.0;
const CARD_GAP: u32 = 0x131517;

fn card_bottom(s: &State, bottom: f32) -> f32 {
    let inset = if crate::clean_preview::design(s).is_some() { super::super::CLEAN_MIXER_FOOTER } else { CARD_BOTTOM_INSET };
    pixel_grid(s, bottom - inset)
}

fn header_font(s: &State) -> Font {
    if s.graphite {
        Font::new(crate::clean_preview::design(s).and_then(|d| d.mixer_header_font).unwrap_or(12))
    } else {
        Font::new(17)
    }
}
const HEAD_Y0: f32 = 107.0; // header numbers row
const HEAD_Y1: f32 = 127.0;
const METER_Y0: f32 = 130.0;
const METER_Y1: f32 = 453.0;
const PANEL_Y0: f32 = 128.0; // dark head panel behind meter, name, LED, pan
const PANEL_Y1: f32 = 508.0;
const LED_Y: f32 = 467.0;
const PAN_Y: f32 = 496.5;
const SEP_Y: f32 = 527.0;
const SWAP_Y: f32 = 545.0;
const RING_Y: f32 = 563.0;
const TRACK_Y0: f32 = 525.0;
const HANDLE_0DB: f32 = 618.0; // handle centre at 0 dB (value 0.8)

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

/// How much the mixer's stretchy parts (meter, level scale, fader) are scaled at window `r`:
/// 1 at the measured height; the rest of the strip keeps its size.
pub fn scale(r: Rect) -> f32 {
    ((r.h - FIXED_H) / (REF_H - FIXED_H)).max(0.2)
}

pub fn vintage_fader_per_px(s: &State, r: Rect) -> f64 {
    let (top, bottom) = if super::vintage_compact::supported(r) {
        super::vintage_compact::travel(s, r)
    } else {
        (Ly::new(r, true, s.mixer.meter_fader_balance).y(TRACK_Y0), r.bottom() - 99.0)
    };
    1.0 / f64::from((bottom - top).max(1.0))
}

/// Maps the measured (absolute, window top 83) y values to the window `r`: the meter (130-453) and
/// the fader (525-981) scale, the controls between them and below them keep their size.
struct Ly {
    top: f32,
    height: f32,
    k: f32,
    vintage: bool,
    balance: mx::MeterFaderBalance,
}

impl Ly {
    fn new(r: Rect, vintage: bool, value: f32) -> Ly {
        let k = scale(r);
        let fader = (981.0 - TRACK_Y0) * k;
        let meter = (METER_Y1 - METER_Y0) * k + if vintage { fader * 0.15 } else { 0.0 };
        let fader = if vintage { fader * 0.85 } else { fader };
        let balance = mx::MeterFaderBalance::new(value, r.h, -(meter - 48.0).max(0.0), (fader - 82.0).max(0.0));
        Ly { top: r.y, height: r.h, k, vintage, balance }
    }

    fn fader_scale(&self) -> f32 {
        self.k - self.balance.offset / (981.0 - TRACK_Y0)
    }

    fn header_top(&self) -> f32 {
        if self.vintage { self.y(HEAD_Y0) } else { self.top + TITLE_H }
    }

    fn y(&self, abs: f32) -> f32 {
        let (m0, m1, f0, f1) = (130.0 - REF_TOP, 453.0 - REF_TOP, 525.0 - REF_TOP, 981.0 - REF_TOP);
        let ry = abs - REF_TOP;
        let k = self.k;
        if self.vintage {
            let fader_k = k * 0.85 - self.balance.offset / (f1 - f0);
            let meter_k = k + (k - fader_k) * (f1 - f0) / (m1 - m0);
            let y = if ry < m0 { ry }
                else if ry < m1 { m0 + (ry-m0)*meter_k }
                else if ry < f0 { m0 + (m1-m0)*meter_k + ry-m1 }
                else { m0 + (m1-m0)*meter_k + f0-m1 + (ry-f0)*fader_k };
            return self.top + y;
        }
        let meter = (m1 - m0) * k + self.balance.offset;
        let y = if ry < m0 {
            ry
        } else if ry < m1 {
            m0 + (ry - m0) / (m1 - m0) * meter
        } else if ry < f0 {
            m0 + meter + (ry - m1)
        } else if ry < f1 {
            m0 + meter + (f0 - m1) + (ry - f0) * self.fader_scale()
        } else {
            m0 + (m1 - m0) * k + (f0 - m1) + (f1 - f0) * k + (ry - f1)
        };
        self.top + y
    }
}

fn channel_inspector_width(s: &State, r: Rect) -> f32 {
    if !s.vintage_2005 && r.w >= 600. && r.h >= 220.
        && crate::workspace_visibility::shown(mx::CONSOLE_INSPECTOR) { 108. } else { 0. }
}

pub(super) struct DockedBanks {
    pub(super) fixed: Vec<(u16, Rect)>,
    pub(super) dividers: Vec<(u16, SectionDivider, Rect)>,
    pub(super) center: Rect,
    claimed: Vec<u16>,
}

impl DockedBanks {
    fn empty(area: Rect) -> Self {
        Self { fixed: Vec::new(), dividers: Vec::new(), center: area, claimed: Vec::new() }
    }

    pub(super) fn new(s: &State, area: Rect, bank: &InsertBank) -> Self {
        let mut layout = Self::empty(area);
        if !mx::supports_docking(s) || area.w <= 0. { return layout; }
        let mut left = Vec::new();
        let mut right = Vec::new();
        // Always leave room for a scrollable strip. Pins that don't fit return
        // to the center until the window grows again.
        let mut space = (area.w - channel_width(s, 0).max(36.)).max(0.);
        for track in s.project.mixer.iter().filter(|track| track.index > 0 && track.index <= mx::inserts(s)) {
            let Some(side) = track.dock else { continue };
            let w = channel_width(s, track.index);
            if w > space { continue; }
            space -= w;
            match side {
                os_model::MixerDock::Left => left.push((track.index, w)),
                os_model::MixerDock::Right => right.push((track.index, w)),
            }
        }
        layout.place(s, bank, &left, &mut space, false);
        layout.place(s, bank, &right, &mut space, true);
        layout
    }

    fn place(&mut self, s: &State, bank: &InsertBank, side: &[(u16, f32)], space: &mut f32, right: bool) {
        let mut columns = Vec::new();
        let mut folding = None;
        for (i, &(track, mut width)) in side.iter().enumerate() {
            self.claimed.push(track);
            if let Some(slot) = bank.get(track)
                && let Some(section) = slot.section.filter(|section| section.count > 0)
                && let Some(members) = side.get(i..i + usize::from(section.count))
                && members.iter().zip(track..track + section.count).all(|(&(n, _), expected)| n == expected)
                && slot.gutter <= *space
            {
                // Only move the divider when this entire section is in the same fixed bank.
                *space -= slot.gutter;
                columns.push((track, slot.gutter, Some(section)));
                let full: f32 = members.iter().map(|&(_, width)| width).sum();
                folding = Some((track + section.count, pixel_grid(s, full * section.openness)));
            }
            if let Some((end, remaining)) = &mut folding && track < *end {
                width = width.min(*remaining);
                *remaining = (*remaining - width).max(0.0);
            }
            if width > 0.0 {
                columns.push((track, width, None));
            }
        }
        if right { columns.reverse(); }
        for (track, width, section) in columns {
            self.center.w -= width;
            let x = if right { self.center.right() } else { self.center.x };
            let bounds = Rect::new(x, self.center.y, width, self.center.h);
            if let Some(section) = section {
                self.dividers.push((track, section, bounds));
            } else {
                self.fixed.push((track, bounds));
            }
            if !right { self.center.x += width; }
        }
    }

    pub(super) fn contains(&self, n: u16) -> bool {
        self.claimed.contains(&n)
    }

    pub(super) fn has_divider(&self, n: u16) -> bool {
        self.dividers.iter().any(|&(track, _, _)| track == n)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.claimed.is_empty()
    }

    pub(super) fn track(&self, n: u16) -> Option<Rect> {
        self.fixed.iter().find(|(track, _)| *track == n).map(|(_, rect)| *rect)
    }
}

pub(super) fn docks_for_window(s: &State) -> DockedBanks {
    if !mx::supports_docking(s) || !s.project.mixer.iter().any(|track| track.dock.is_some()) {
        return DockedBanks::empty(Rect::new(0., 0., 0., 0.));
    }
    let (r, client) = crate::views::frame_rects(s, Win::Mixer, s.win_rect(Win::Mixer));
    let bank = InsertBank::new(s);
    if !mx::traditional(s) {
        return DockedBanks::new(s, super::full_insert_area(s, r, client, bank.master_gap), &bank);
    }
    let panel = mx::effects_panel_width() + channel_inspector_width(s, r);
    DockedBanks::new(s, insert_area(s, r, client, panel, bank.master_gap), &bank)
}

fn insert_area(s: &State, frame: Rect, client: Rect, panel: f32, gap: f32) -> Rect {
    let start = if s.vintage_2005 || mx::inspector_left(s) { frame.x + panel } else { frame.x };
    let end = start + (frame.w - panel - 7.0);
    let insert_x = pixel_grid(s, start + 44.0) + channel_width(s, 0) + gap;
    Rect::new(insert_x, client.y, end - insert_x, client.h)
}

/// Exercise the Full Mixer through its track menu in packaged release checks.
pub(crate) fn verify_full_docking() {
    use crate::app::{App, Scroll};
    use os_model::{MixerDock, MixerTrack};

    let mut app = App::new(None);
    app.state.project.mixer = (0..32).map(MixerTrack::new).collect();
    app.state.startup_layout_pending = false;
    app.state.vintage_2005 = false;
    app.state.show_browser = false;
    app.state.z = vec![Win::Mixer];
    let window = Win::Mixer.slot().unwrap();
    app.state.wins[window].maxed = false;
    app.state.wins[window].mini = false;
    app.state.wins[window].rect = Rect::new(60., 60., 1000., 700.);
    mx::set_regular_layout(&mut app.state, mx::WIDE);
    let mut canvas = os_ui::Canvas::new(1280, 900, 1.).unwrap();
    app.paint(&mut canvas, None);

    let choose = |app: &mut App, track, index: usize| {
        assert!(mx::right(app, MHit::Strip(track)));
        let popup = app.state.playlist.popup.take().expect("Mixer track menu");
        let dock = popup.items.iter().find(|item| item.label == "Dock to").expect("Full Mixer docking menu");
        crate::playlist::run(app, dock.children[index].cmd.clone());
    };
    choose(&mut app, 2, 0);
    choose(&mut app, 3, 1);
    app.paint(&mut canvas, None);
    let hit = |app: &App, track| {
        app.hits.iter().find(|hit| hit.action == Action::Mix(MHit::Strip(track)))
            .expect("Visible Mixer insert").rect
    };
    let left = hit(&app, 2);
    let right = hit(&app, 3);
    let center = hit(&app, 1);
    assert!(left.right() <= center.x && center.right() <= right.x);
    assert_eq!(app.state.project.mixer[2].dock, Some(MixerDock::Left));
    assert_eq!(app.state.project.mixer[3].dock, Some(MixerDock::Right));

    let maximum = app.bar(Scroll::MixerX).expect("Mixer scrollbar").max;
    assert!(maximum > 0.);
    app.scroll_set(Scroll::MixerX, maximum);
    app.paint(&mut canvas, None);
    assert_eq!(hit(&app, 2), left);
    assert_eq!(hit(&app, 3), right);
    assert!(app.hits.iter().all(|hit| hit.action != Action::Mix(MHit::Strip(1))));

    choose(&mut app, 3, 2);
    assert!(app.state.project.mixer[3].dock.is_none());
    crate::history::undo(&mut app.state).expect("Undo Undocked");
    app.paint(&mut canvas, None);
    assert_eq!(hit(&app, 3), right);

    // Check both Traditional layouts using the packaged layout menu, with both docks active.
    mx::select(&mut app.state, 0, false);
    mx::set_regular_layout(&mut app.state, mx::TRADITIONAL);
    let mut previous_width = f32::INFINITY;
    for (name, index) in [("Alt 1", mx::ALT_1_LAYOUT), ("Alt 2", mx::ALT_2_LAYOUT)] {
        mx::hit(&mut app, MHit::Layout);
        let popup = app.state.playlist.popup.take().expect("Traditional layout menu");
        let choice = popup.items.iter().find(|item| item.label == name).expect("Traditional Alt layout");
        crate::playlist::run(&mut app, choice.cmd.clone());
        assert_eq!(mx::view(&app.state), mx::TRADITIONAL + index);
        app.paint(&mut canvas, None);
        let strip = hit(&app, 2);
        assert!(strip.w < previous_width && strip.right() < hit(&app, 3).x);
        previous_width = strip.w;
        let fader = app.hits.iter().find(|h| h.action == Action::Fader(2)).unwrap().rect;
        assert!(app.live_rect(Live::Meter(2)).is_some_and(|meter| meter.h > 100. && meter.x > fader.right() && meter.right() <= strip.right()));
        assert!(app.hits.iter().any(|h| h.action == Action::Mix(MHit::TrackSlot(2, 0))));
    }
    println!("Traditional Alt 1 and Alt 2 verified");
}

#[test]
fn full_mixer_docking_packaged_smoke() {
    verify_full_docking();
}

#[cfg(test)]
#[test]
fn dock_selected_strips_from_context_menu_as_one_edit() {
    for layout in [mx::TRADITIONAL, mx::WIDE] {
        check_selected_docks(layout);
    }
}

#[cfg(test)]
fn check_selected_docks(layout: u8) {
    use crate::app::App;
    use os_model::MixerDock::{Left, Right};
    let mut app = App::new(None);
    app.state.project = crate::app::test_project();
    app.state.vintage_2005 = false;
    mx::set_regular_layout(&mut app.state, layout);
    let dock = |app: &mut App, n, index: usize| {
        mx::right(app, MHit::Strip(n));
        let popup = app.state.playlist.popup.take().unwrap();
        let menu = popup.items.iter().find(|item| item.label == "Dock to").unwrap();
        crate::playlist::run(app, menu.children[index].cmd.clone());
    };
    dock(&mut app, 2, 0);
    mx::select(&mut app.state, 2, false);
    mx::select(&mut app.state, 0, true);
    mx::select(&mut app.state, 5, true);
    mx::select(&mut app.state, 8, true);
    let selection = mx::selected(&app.state);
    let sides = |a: &App| [0, 2, 3, 5, 8].map(|n| a.state.project.mixer[n].dock);
    let before = sides(&app);
    dock(&mut app, 5, 1);
    let right = [None, Some(Right), None, Some(Right), Some(Right)];
    assert_eq!(sides(&app), right);
    assert_eq!(mx::selected(&app.state), selection);
    let banks = DockedBanks::new(&app.state, Rect::new(0., 0., 900., 540.), &InsertBank::new(&app.state));
    assert!(banks.track(2).unwrap().x < banks.track(5).unwrap().x);
    assert!(banks.track(5).unwrap().x < banks.track(8).unwrap().x);
    dock(&mut app, 5, 1);
    crate::history::undo(&mut app.state).unwrap();
    assert_eq!(sides(&app), before);
    crate::history::redo(&mut app.state).unwrap();
    assert_eq!(sides(&app), right);
    dock(&mut app, 2, 0);
    assert_eq!(sides(&app), [None, Some(Left), None, Some(Left), Some(Left)]);
    dock(&mut app, 8, 2);
    assert_eq!(sides(&app), [None; 5]);
    app.state.project.mixer[5].edit_locked = true;
    dock(&mut app, 2, 1);
    assert_eq!(sides(&app), [None; 5]);
    dock(&mut app, 3, 0);
    assert_eq!(sides(&app), [None, None, Some(Left), None, None]);
}

#[cfg(test)]
#[test]
fn mixer_docks_stay_fixed_through_scroll_save_reorder_and_undo() {
    for layout in [mx::TRADITIONAL, mx::WIDE] {
        check_dock_geometry_and_recall(layout);
    }
}

#[cfg(test)]
fn check_dock_geometry_and_recall(layout: u8) {
    use crate::app::{App, Scroll};
    use os_model::MixerDock;
    let mut app = App::new(None);
    app.state.project = crate::app::test_project();
    app.state.z = vec![Win::Mixer];
    app.state.vintage_2005 = false;
    app.state.show_browser = false;
    let window = Win::Mixer.slot().unwrap();
    app.state.wins[window].maxed = false;
    app.state.wins[window].rect = Rect::new(80., 60., 820., 660.);
    mx::set_regular_layout(&mut app.state, layout);
    let before = app.state.project.mixer.clone();
    let items = mx::default_track_menu(&app.state, 2, 0., 0.).items;
    let dock = items.iter().find(|item| item.label == "Dock to").unwrap();
    crate::playlist::run(&mut app, dock.children[0].cmd.clone());
    mx::run(&mut app, mx::MCmd::Dock(16, Some(MixerDock::Right)));
    let mut comparable = app.state.project.mixer.clone();
    comparable[2].dock = None;
    comparable[16].dock = None;
    assert_eq!(comparable, before);
    let mut canvas = os_ui::Canvas::new(1280, 900, 1.).unwrap();
    app.paint(&mut canvas, None);
    let hit = |app: &App, track| app.hits.iter().find(|h| h.action == Action::Mix(MHit::Strip(track))).unwrap().rect;
    let left = hit(&app, 2);
    let right = hit(&app, 16);
    let first = hit(&app, 1);
    assert!(left.right() <= first.x + 0.1);
    let maximum = app.bar(Scroll::MixerX).unwrap().max;
    assert!(maximum > 0.);
    app.scroll_set(Scroll::MixerX, maximum);
    app.paint(&mut canvas, None);
    assert_eq!(hit(&app, 2), left);
    assert_eq!(hit(&app, 16), right);
    assert!(app.hits.iter().all(|h| h.action != Action::Mix(MHit::Strip(1)) || h.rect != first));
    app.reveal_mixer_track(2);
    assert_eq!(app.state.mixer_scroll, maximum);

    let alternate = if layout == mx::WIDE { mx::TRADITIONAL } else { mx::WIDE };
    mx::set_regular_layout(&mut app.state, alternate);
    app.paint(&mut canvas, None);
    for track in [2, 16] {
        let bounds = docks_for_window(&app.state).track(track).unwrap();
        let strip = hit(&app, track);
        assert!(strip.x >= bounds.x - 0.1 && strip.right() <= bounds.right() + 0.1,
            "layout {alternate}, track {track}: hit {strip:?} outside dock {bounds:?}");
    }
    mx::set_regular_layout(&mut app.state, layout);

    crate::workspace_visibility::toggle(mx::MIXER_DOCK_VISIBILITY);
    assert!(mx::default_track_menu(&app.state, 2, 0., 0.).items.iter().all(|item| item.label != "Dock to"));
    app.paint(&mut canvas, None);
    assert_eq!(hit(&app, 2), left);
    crate::workspace_visibility::toggle(mx::MIXER_DOCK_VISIBILITY);
    let too_narrow = DockedBanks::new(&app.state, Rect::new(0., 0., 45., 550.), &InsertBank::new(&app.state));
    assert!(too_narrow.fixed.is_empty());
    assert_eq!(app.state.project.mixer[2].dock, Some(MixerDock::Left));

    let id = app.state.project.mixer[2].runtime_id;
    mx::reorder(&mut app.state, 2, 5, true);
    assert_eq!(app.state.project.mixer[5].runtime_id, id);
    assert_eq!(app.state.project.mixer[5].dock, Some(MixerDock::Left));
    crate::history::undo(&mut app.state).unwrap();
    assert_eq!(app.state.project.mixer[2].dock, Some(MixerDock::Left));
    crate::history::undo(&mut app.state).unwrap();
    assert_eq!(app.state.project.mixer[16].dock, None);
    crate::history::redo(&mut app.state).unwrap();
    let saved = tempfile::tempdir().unwrap();
    let path = saved.path().join("Docked buses.lmn");
    app.save_to(path.clone());
    let data = std::fs::read(path).unwrap();
    let reopened = os_flp::project::load(&os_flp::FlpFile::parse(&data).unwrap()).unwrap();
    assert_eq!(reopened.mixer[2].dock, Some(MixerDock::Left));
    assert_eq!(reopened.mixer[16].dock, Some(MixerDock::Right));
    assert_eq!(reopened.mixer[2].routes, before[2].routes);
}

pub fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    if s.vintage_2005 && super::vintage_compact::supported(crate::views::frame_rects(s,Win::Mixer,r).0) {
        return super::vintage_compact::paint(ui,s,r);
    }
    let width = channel_width(s, 0);
    window_body(ui, r);
    let outer = r;
    let inner = crate::views::float_frame(ui, s, Win::Mixer, r);
    let r = inner.unwrap_or(r);
    let full_title=r;
    let left=s.vintage_2005 || mx::inspector_left(s);
    let channel_w = channel_inspector_width(s, r);
    let slots_w=mx::effects_panel_width();
    let panel_w = slots_w + channel_w;
    let inspector = Rect::new(if left { r.x } else { r.right() - panel_w }, r.y, panel_w, r.h);
    let slots = Rect::new(if left { inspector.x } else { inspector.x + channel_w }, r.y, slots_w, r.h);
    let channel = Rect::new(if left { slots.right() } else { inspector.x }, r.y + TITLE_H,
        channel_w, r.h - TITLE_H);
    let caption_right = full_title.right() - 58.0 - crate::views::WINDOW_DETACH_OFFSET - 6.0;
    let r=if left {Rect::new(r.x+panel_w,r.y,r.w,r.h)} else {r};
    let frame = if s.vintage_2005 { Rect::new(r.x, r.y, r.w - panel_w, r.h) } else { full_title };
    let mut client = crate::views::window_frame_ex(ui, Win::Mixer, frame, "", 0.0, false, !s.vintage_2005 || inner.is_some());
    client.x = r.x;
    client.w = r.w - panel_w;
    let picker = if s.vintage_2005 {
        None
    } else {
        let end = if left { full_title.right() - 96.0 } else { inspector.x - 6.0 };
        let width = (end - r.x - 124.0).clamp(0.0, 112.0);
        (width >= 64.0).then(|| super::header_control(end - width, full_title.y, width, TITLE_H, ui.c.scale))
    };
    let clean = crate::clean_preview::design(s).is_some();
    let (_, header_width) = super::title_tools(ui, s, r, picker.map_or(r.right() - panel_w, |p| p.x - 8.0));
    let picker = picker.map(|p| {
        if !clean { return p; }
        let width = header_width.unwrap_or(p.w).min(p.w);
        super::super::centered_title_control(
            Rect::new(p.right() - width, full_title.y, width, TITLE_H),
            super::OUTLINED_HEADER_HEIGHT, ui.c.scale,
        )
    });
    if r.h < 2.0 * TITLE_H {
        // Collapsed to the title bar: only the slot panel's title with the window buttons.
        s.cables.borrow_mut().clear();
        if slots_w>0. {slot_panel(ui, s, inspector, caption_right);}
        if let Some(picker) = picker { layout_picker(ui, s, picker); }
        window_buttons(ui, Win::Mixer, full_title.right()-58.,full_title.y,ui.t.tx(0xd4dade),ui.t.tx(0xffffff));
        return;
    }
    let ly = Ly::new(r, s.vintage_2005, s.mixer.meter_fader_balance);
    let smooth_rows = if alt_active(s) { 0 } else { super::smooth::bank_rows(s) };

    let strips = Rect::new(r.x, client.y, r.w - panel_w - 7.0, client.h);
    let refined = refined(s);
    let desk_face = if ui.mixer_finish == Finish::Theme { ui.t.mixer_bg } else { ui.t.s(0x232527) };
    ui.c.fill_rect(Rect::new(r.x, client.y, r.w - panel_w, client.h), desk_face);
    ui.hit(strips, Action::MixerArea, "Mixer");
    let ordinary_bank = InsertBank::new(s);
    let master_gap = ordinary_bank.master_gap;
    let gap = Rect::new(pixel_grid(s, r.x + 44.) + width, client.y, master_gap, client.h);
    let docks = DockedBanks::new(s, insert_area(s, full_title, client, panel_w, master_gap), &ordinary_bank);
    let bank = if docks.is_empty() { ordinary_bank } else { InsertBank::scrolling(s, &docks) };
    let bottom = r.bottom();

    // Header row: "C" (scale) and "M" (master) on a lighter band.
    let master_x = pixel_grid(s, r.x + 44.0);
    let header = Chrome::MixerHeader.or(ui.t, ui.t.s(0x2b2e30));
    let header_top = if refined { pixel_grid(s, ly.header_top()) } else { ly.header_top() };
    let header_left = if s.vintage_2005 { r.x + 1.0 } else { r.x };
    let body_top = if refined { pixel_grid(s, ly.y(HEAD_Y1) + 1.0) } else { ly.y(HEAD_Y1) + 1.0 };
    let header_height = body_top - header_top;
    ui.c.fill_cell(Rect::new(header_left, header_top, master_x + width - header_left, header_height), header);
    if refined {
        let edge = 1.0 / ui.c.scale;
        let volume_column = snap_rect_edges(Rect::new(r.x, body_top, master_x - r.x, bottom - body_top), ui.c.scale);
        let scale_bottom = if crate::clean_preview::design(s).is_some() { bottom } else { card_bottom(s, bottom) };
        let face = Rect::new(volume_column.x, body_top, volume_column.w - edge, scale_bottom - body_top);
        ui.c.fill_cell(volume_column, ui.t.splitter_dark);
        ui.c.fill_cell(Rect::new(master_x - edge, header_top, edge, header_height), ui.t.splitter_dark);
        separator_face(ui.c, face, lk::r_panel(ui.t), desk_face);
    }
    let ink = channel_number_ink(ui.t, ui.t.s(0x6d7275), Some(header));
    let font = header_font(s);
    let scale_x = if crate::clean_preview::design(s).is_some() {
        let left = pixel_grid(s, r.x);
        let right = master_x - 1.0 / ui.c.scale;
        (left + right) * 0.5 - 14.0
    } else { r.x + 9.0 };
    ui.c.text_center(font, Rect::new(scale_x, header_top, 28.0, header_height), ink, "C");
    ui.c.text_center(font, Rect::new(master_x, header_top, width, header_height), ink, "M");

    // "C" column: the level scale with the current track's meter (spec: ui/mixer.md §9).
    let col = Rect::new(scale_x, ly.y(METER_Y0), 28.0, bottom - 156.0 - ly.y(METER_Y0));
    let cfg = &s.mixer.meter_cfg;
    let floor = cfg.v[meters::k::FLOOR_DB];
    // The column is the law's whole range (130-924 at the measured size) squeezed evenly into its height, so marks and
    // bars keep their proportions at any mixer height (the strips' fixed-size controls do not apply here).
    let law_h = meters::LAW_BOTTOM - meters::LAW_TOP;
    let cy = |abs: f32| col.y + (abs - meters::LAW_TOP) / law_h * col.h;
    let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
    let hint = if col.contains(ui.mouse.0, ui.mouse.1) {
        // The level at the mouse (the scale is not linear in y: invert it through the law).
        let db = meters::db_at((col.bottom() - ui.mouse.1) / col.h.max(1.0), floor, alt);
        format!("Current  {db:.2}dB  {:.2}", 10f32.powf(db / 20.0))
    } else {
        "Level scale".to_string()
    };
    ui.hit(col, Action::Mix(MHit::Scale), hint);
    let lemon = crate::views::lemon(ui);
    let paint = MeterPaint::traditional(ui.t);
    let palette = ui.t;
    let frame_color = if paint.vintage { palette.s(0x191d1e) } else { palette.trad_meter_frame };
    let scale_bg = if paint.vintage { palette.s(0x222527) } else { palette.trad_meter_scale_bg };
    let scale_text = if paint.vintage { palette.s(0x7f8a90) } else { palette.trad_meter_scale_text };
    let ticks = if paint.vintage { palette.s(0x111315) } else { palette.trad_meter_ticks };
    let radius = paint.style.radius.unwrap_or(if lemon { lk::r_btn(palette) } else { 3.0 });
    rack_well(ui, col, radius, frame_color, scale_bg);
    let rim = 1.0 / ui.c.scale;
    ui.live(Live::Meter(s.selected_mixer), col);
    let inner = col.inset(rim);
    let ys = |db: f32| cy(meters::law_y(db, floor, alt)).min(inner.bottom());
    let current = s.mixer.meters.get(usize::from(s.selected_mixer));
    let paint_bars = |canvas: &mut os_ui::Canvas| {
        if let Some(m) = current {
            stereo_meter(canvas, inner, m, cfg, &ys, &paint, crate::synthwave::active(s).then_some(s.neon_colors.inks[0]));
        }
    };
    // Aero paints inactive LEDs too. Place complete labels over the dark
    // rows, never through the gaps between lit segments or a held peak.
    let mut label_bottom = col.bottom();
    if s.fl_aero {
        paint_bars(ui.c);
        if let Some(m) = current {
            let peak = m.db[0].max(m.db[1]);
            label_bottom = ys(peak) - 3.;
        }
    }
    let clear_of_signal = |y: f32, half: f32| {
        if !s.fl_aero { return true; }
        if y - half < inner.y || y + half > label_bottom { return false; }
        let thickness = paint.style.hold_width.unwrap_or(1.);
        !paint.style.hold.unwrap_or(cfg.v[meters::k::HOLD_ON] >= 0.5) || thickness <= 0.
            || current.is_none_or(|m| m.hold.iter().all(|&db| {
                db <= meters::SILENT || (ys(db) - y).abs() > half + thickness
            }))
    };
    // Marks closer than a label height are skipped when the window is squished: "0" always shows, "+3" only with room
    // above it, the rest downward from "0". The alternate scale has no "+3".
    let scale = scale_marks(alt, floor);
    let (plus, below) = if alt { (None, &scale[..]) } else { (Some(scale[0]), &scale[1..]) };
    let zero = cy(below[0].1);
    let mut marks: Vec<(&str, f32)> = Vec::new();
    if let Some((m, y)) = plus.map(|(m, y)| (m, cy(y))).filter(|&(_, y)| zero - y >= 14.0) {
        marks.push((m, y));
    }
    marks.push((below[0].0, zero));
    let mut last = zero;
    for &(m, y) in &below[1..] {
        let y = cy(y);
        if y - last >= 14.0 {
            marks.push((m, y));
            last = y;
        }
    }
    for (m, y) in marks {
        if !clear_of_signal(y, 8.) { continue; }
        ui.c.text_center(Font::new(12), Rect::new(col.x, y - 8.0, col.w, 15.0), scale_text, m);
        if paint.style.ticks != Some(false) {
            ui.c.fill_rect(Rect::new(col.x + 4.0, y + 7.0, col.w - 8.0, rim), ticks);
        }
    }
    // Four unlabelled ticks below 45 (the alternate scale has none below its 30).
    for k in (0..4).filter(|_| !alt) {
        let y = cy(893.0 + 7.5 * k as f32);
        if paint.style.ticks != Some(false) && y - last >= 10.0 && clear_of_signal(y, 1.) {
            ui.c.fill_rect(Rect::new(col.x + 4.0, y, col.w - 8.0, rim), ticks);
        }
    }
    if !s.fl_aero {
        paint_bars(ui.c);
    }

    // Inserts scroll; the master strip and the scale stay put.
    let area = docks.center;
    let preview = crate::clean_preview::design(s).is_some();
    let separator_top = header_top;
    let ultra = mx::ultra_compact(s);
    let rounded_card = refined || lemon || ui.t.style.neon_3036;
    let separator_bottom = if ultra || rounded_card { card_bottom(s, bottom) } else { bottom };
    let gap_bottom = if ultra { separator_bottom } else { gap.bottom() };
    ui.c.fill_cell(Rect::new(gap.x, gap.y, gap.w, (gap_bottom - gap.y).max(0.0)), ui.t.s(0x1a1e20));
    let separator_radius = if !ultra && rounded_card && !s.graphite { lk::r_panel(ui.t) } else { 0.0 };
    let paint_divider = |ui: &mut Ui, n, section: Option<SectionDivider>, bounds: Rect, clip: Rect| {
        if !ultra && (refined || (lemon && !ui.t.style.neon_3036 && !s.vintage_2005))
            && (section.is_some() || n == 0)
        {
            let ink = if refined { ui.t.splitter_dark } else { ui.t.s(CARD_GAP) };
            let end = if preview { bounds.bottom() } else { bottom };
            ui.c.fill_cell(Rect::new(bounds.x, body_top, bounds.w, end - body_top), ink);
        }
        section_divider(ui, s, n, section, bounds, clip, separator_radius);
    };
    let master_section = bank.slots[0].section;
    if master_section.is_some() || !s.vintage_2005 {
        let master_bottom = if preview && !ultra { bottom } else { separator_bottom };
        let bounds = Rect::new(gap.x, separator_top, gap.w, master_bottom - separator_top);
        paint_divider(ui, 0, master_section, bounds, gap);
    }
    let (y, balance) = if alt_active(s) {
        let geometry = alt::Geometry::new(s, ly.header_top(), bottom);
        (geometry.fader_top, geometry.balance)
    } else if ultra {
        let split = UltraStrip::new(ly.header_top(), bottom, r.h, s.mixer.meter_fader_balance);
        (split.y(212.0) + split.balance.offset, split.balance)
    } else if super::smooth::active(s) {
        super::smooth::balance_grip(s, r, ly.header_top())
    } else {
        (ly.y(483.0), ly.balance)
    };
    meter_fader_grip(ui, gap, y, balance);
    ui.c.push_clip(area);
    let scroll = bank.scroll(s, area.w, width);
    let origin = bank.origin(s, area, width);
    for (n, slot) in bank.visible(scroll, area.w) {
        let x = origin + slot.offset;
        let left = origin + slot.left();
        let right_rule = (refined || ultra) && bank.get(n + 1).is_none_or(|next| next.gutter == 0.0);
        // Keep the hit targets of untouched strips, just like the Full Mixer.
        // Leave the section dividers outside so they can animate independently.
        let bounds = Rect::new(x, area.y, slot.gutter + slot.width, area.h);
        ui.part(crate::app::Seg::MixerStrip(n), bounds, |ui| {
            ui.clip_hit_rect(area, |ui| {
                super::paint_insert(ui, slot, left, area, |ui| strip(ui, s, n, left, bottom, f, &ly, right_rule, smooth_rows));
            });
        });
        let bounds = Rect::new(x, separator_top, slot.gutter, separator_bottom - separator_top);
        paint_divider(ui, n, slot.section, bounds, area);
    }
    for (n, slot) in bank.visible(scroll, area.w) {
        if bank.can_insert_before(n) {
            strip_insertion(ui, s, area, n, origin + slot.offset, slot, separator_top, bottom - ROUTING_DECK_H);
        }
    }
    // "+" after the last strip, at the fader handle's height (spec: ui/mixer.md §1).
    let px = origin + bank.end + 14.0;
    let pb = Rect::new(px - 9.0, ly.y(HANDLE_0DB) - 9.0, 18.0, 18.0);
    if px < area.right() + 10.0 {
        let hov = ui.hit(pb, Action::Mix(MHit::Add), "Add more tracks");
        if hov && lemon {
            ui.c.fill_rrect(pb, lk::r_btn(ui.t), ui.t.button_hi);
        } else if hov {
            ui.c.stroke_rrect(pb, 3.0, 1.0, ui.t.h(0xf09a28));
        }
        icons::draw(ui.c, Icon::Plus, pb.inset(3.0), if hov { ui.t.tx(0xffffff) } else { ui.t.tx(0x9aa1a5) });
    }
    ui.c.pop_clip();
    strip(ui, s, 0, master_x, bottom, f, &ly, false, smooth_rows);
    for &(track, section, bounds) in &docks.dividers {
        let divider = Rect::new(bounds.x, separator_top, bounds.w, separator_bottom - separator_top);
        paint_divider(ui, track, Some(section), divider, bounds);
    }
    for &(track, bounds) in &docks.fixed {
        ui.c.push_clip(bounds);
        ui.clip_hit_rect(bounds, |ui| strip(ui, s, track, bounds.x, bottom, f, &ly, refined || ultra, smooth_rows));
        if crate::workspace_visibility::shown(mx::MIXER_DOCK_VISIBILITY) {
            ui.c.fill_cell(Rect::new(bounds.x + 2., header_top, (bounds.w - 4.).max(0.), 2. / ui.c.scale), ui.t.accent);
        }
        ui.c.pop_clip();
    }

    cables(ui, s, strips, bottom, &bank, &docks);

    // Catch every footer click after strip and cable hits, including below the handle.
    let footer_y = if preview { card_bottom(s, bottom) } else { bottom - 26.0 };
    let footer = Rect::new(strips.x, footer_y, strips.w, bottom - footer_y);
    ui.hit(footer, Action::Swallow, "Mixer scroll area");
    let sb = Rect::new(area.x, footer.y, area.w, footer.h);
    ui.live(Live::MixerScroll, if docks.is_empty() { area.union(&sb) } else { strips.union(&sb) });
    if ultra {
        // A single footer joins both parts of the bank below the shared strip baseline.
        ui.c.fill_cell(Rect::new(strips.x, separator_bottom, strips.w, bottom - separator_bottom),
            ui.t.scrollbar);
    }
    if refined || ultra {
        let style = if preview && !ultra { crate::views::MixerFooter::Clean } else { crate::views::MixerFooter::Underline };
        crate::views::mixer_footer_scrollbar(ui, sb, scroll, area.w, bank.end + width, card_bottom(s, bottom), style);
    } else {
        crate::views::scrollbar(ui, sb, false, scroll, area.w, bank.end + width, crate::app::Scroll::MixerX);
    }

    if panel_w>0. {ui.part(crate::app::Seg::MixerInspector, inspector, |ui| {
        if slots_w>0. {slot_panel(ui, s, slots, caption_right);}
        if channel.w > 0. { channel_inspector(ui, s, channel, f.active_knob); }
    });}
    if !s.vintage_2005 {
        mixer_title_rule(ui, full_title, client.y);
    }
    if let Some(picker) = picker { layout_picker(ui, s, picker); }
    window_buttons(ui, Win::Mixer, full_title.right()-58.,full_title.y,ui.t.tx(0xd4dade),ui.t.tx(0xffffff));
    resize_zones(ui, s, Win::Mixer, outer);
}

/// The selected track uses the same controls and project edits as the Full Mixer.
fn channel_inspector(ui: &mut Ui, s: &State, r: Rect, active: Option<KnobId>) {
    let n = s.selected_mixer;
    let Some(track) = mx::track(s, n) else { return };
    ui.hit(r, Action::Swallow, "Selected channel inspector");
    ui.c.fill_cell(r, ui.t.mixer_panel);
    let body = r.inset(4.);
    let header = Rect::new(body.x, body.y, body.w, 23.);
    let label = if n == 0 { "Master" } else if track.channel_layout == 0 { "Standard" }
        else if track.is_vocal() { "Vox strip" } else { "Custom strip" };
    if n != 0 {
        attached_button(ui, header, label, Action::Mix(MHit::AttachedLayout), false);
    } else {
        ui.c.text_center(Font::new(12).bold(), header, ui.t.text, label);
    }
    let top = header.bottom() + 6.;
    let controls = Rect::new(body.x, top, body.w, (body.bottom() - top - 18.).max(0.));
    if n == 0 {
        headphones_controls(ui, s, Rect::new(body.x, top, body.w, 80.), false);
        if crate::master_assistant::AVAILABLE {
            master_assistant_controls(ui, s, Rect::new(body.x, top + 90., body.w, 44.), false);
        }
    } else if track.channel_layout == 0 {
        if !track.clip_fx && crate::analog_console::preamp_visible() {
            compact_mic_pre(ui, s, track, Rect::new(body.x, top, body.w, 38.));
        }
    } else {
        channel_controls_style(ui, s, n, active, controls, true, true);
    }
}

/// The routing cables (spec: ui/mixer.md §5): one from the current track's ⬇ into each of its send knobs, sagging
/// and swinging (crate::cable). Sockets on strips scrolled out of view still hold their cable's end.
fn cables(ui: &mut Ui, s: &State, strips: Rect, bottom: f32, bank: &InsertBank, docks: &DockedBanks) {
    let width = channel_width(s, 0);
    let area = docks.center;
    let origin = bank.origin(s, area, width);
    let socket_x = |n: u16| match n {
        0 => pixel_grid(s, strips.x + 44.0) + width / 2.0,
        n => docks.track(n).map_or_else(|| origin + bank.get(n).map_or(0.0, InsertSlot::center), |rect| rect.cx()),
    };
    let fixed = |n| n == 0 || docks.track(n).is_some();
    let shows = |n| fixed(n) || bank.shows_track(n);
    let clip = |n| if n == 0 { strips } else { docks.track(n).unwrap_or(area) };
    // Each cable is plugged in under the middle of its ⬇ and its knob, which are drawn again over the cables' ends.
    let (ay, ky) = (bottom - 38.0, bottom - 40.0);
    let cur = s.selected_mixer;
    if !shows(cur) {
        s.cables.borrow_mut().clear();
        return;
    }
    let from = (socket_x(cur), ay);
    let sends: Vec<(u16, f64)> = (0..=mx::inserts(s)).filter(|&n| n != cur && shows(n))
        .filter_map(|n| Some((n, mx::send(s, cur, n)?))).collect();
    if sends.iter().any(|&(n, _)| cur == 0 || n == 0) {
        super::master_cable_scroll_region(ui, s, strips, area, bottom);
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
    let mut cables = s.cables.borrow_mut();
    cables.begin(cur);
    for &(n, level) in &sends {
        // A send at zero is dimmed, as its knob.
        let col = if level <= 0.0 { ui.t.accent.mix(ui.t.s(0x26292b), 0.65) } else { ui.t.accent };
        cables.connect(n, from, (socket_x(n), ky), fixed(cur) || fixed(n), col);
    }
    cables.end();
    // Cables between inserts are clipped where the inserts scroll; those into the master are not.
    for (master, pts, col) in cables.each() {
        ui.c.push_clip(if master { strips } else { area });
        ui.c.polyline(pts, 2.0, col);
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

pub(super) fn fader_per_px(s: &State, r: Rect) -> f64 {
    1.0 / f64::from(440.0 * Ly::new(r, false, s.mixer.meter_fader_balance).fader_scale())
}

struct UltraStrip {
    top: f32,
    body_bottom: f32,
    scale: f32,
    balance: mx::MeterFaderBalance,
}

impl UltraStrip {
    const ROW_PITCH: f32 = 20.0;
    const ROW_HEIGHT: f32 = 18.0;

    fn new(top: f32, bottom: f32, height: f32, value: f32) -> Self {
        let body_bottom = (bottom - ROUTING_DECK_H).max(top);
        let scale = ((body_bottom - top) / 490.0).min(1.0);
        let mut strip = Self { top, body_bottom, scale, balance: mx::MeterFaderBalance::new(0.0, height, 0.0, 0.0) };
        let (start, end) = strip.fader_bounds();
        strip.balance = mx::MeterFaderBalance::new(value, height,
            -(56.0 * scale - 18.0).max(0.0), (end - start - 42.0).max(0.0));
        strip
    }

    fn y(&self, offset: f32) -> f32 {
        self.top + offset * self.scale
    }

    fn fader_bounds(&self) -> (f32, f32) {
        (self.y(246.0) + self.balance.offset, self.lower_control(5) - 25.0 * self.scale)
    }

    fn lower_control(&self, row_from_fx: u8) -> f32 {
        self.body_bottom - (11.0 + f32::from(row_from_fx) * Self::ROW_PITCH) * self.scale
    }
}

pub(super) fn ultra_fader_per_px(s: &State, window: Rect) -> f64 {
    let (top, bottom) = UltraStrip::new(window.y + TITLE_H, window.bottom(), window.h,
        s.mixer.meter_fader_balance).fader_bounds();
    1.0 / f64::from((bottom - top).max(1.0))
}

fn ultra_strip(ui: &mut Ui, s: &State, n: u16, left: f32, bottom: f32, top: f32, right_rule: bool) {
    let layout = UltraStrip::new(top, bottom, bottom - top + TITLE_H, s.mixer.meter_fader_balance);
    if layout.scale == 0.0 { return; }
    let width = channel_width(s, n);
    let scale = layout.scale;
    let x = left + width * 0.5;
    let name = mx::name(s, n);
    let track = mx::track(s, n);
    let selected = mx::is_selected(s, n) || s.selected_mixer == n;
    let t = ui.t;
    let tint = track.and_then(|m| m.color).map(crate::views::rgb);
    let base = tint.map_or(t.mixer_strip, |ink| t.mixer_strip.mix(ink, 0.18));
    let base = if selected { base.shade(0.10) } else { base };
    let seam = 1.0 / ui.c.scale;
    let body = Rect::new(left, top, width, layout.body_bottom - top);
    ui.hit(body, Action::Mix(MHit::Strip(n)), name.clone());

    let face_bottom = card_bottom(s, bottom);
    let face_width = if right_rule { width - seam } else { width };
    let face = snap_rect_edges(Rect::new(left, top, face_width, face_bottom - top), ui.c.scale);
    ui.c.fill_cell(Rect::new(left, face.y, width, face.h), t.splitter_dark);
    let radius = lk::r_panel(t).clamp(4.0, 6.0).min(face.w / 2.0);
    separator_face(ui.c, face, radius, base);

    let header = Rect::new(face.x, face.y, face.w, 23.0 * scale);
    let header_face = Chrome::MixerHeader.or(t, t.mixer_channel_header);
    let header_face = tint.map_or(header_face, |ink| header_face.mix(ink, 0.28));
    ui.live(Live::MixerNumber(n), header);
    ui.c.fill_cell(header, header_face);
    let number = if n == 0 { "M".into() } else { n.to_string() };
    let font = Font::new((14.0 * scale).clamp(7.0, 14.0) as u16);
    ui.c.push_clip(header);
    ui.c.text_center(font, header, channel_number_ink(t, t.text, Some(header_face)), &number);
    ui.c.pop_clip();
    let label = Rect::new(left + 2.0, layout.y(26.0), width - 4.0, 102.0 * scale);
    ui.live(Live::MixerName(n), label);
    let label=crate::channel_icons::vertical_label(ui.c,s,n,label,t.text);
    let font = label_font(ui.c, Font::new(13), &name, label.h);
    ui.c.push_clip(label);
    let text_left = x - ui.c.line_height(font) / 2.0;
    ui.c.text_vertical(font, text_left, label.bottom(), t.text, &name);
    ui.c.pop_clip();

    let meter = Rect::new(x - 7.5, layout.y(132.0), 15.0, 56.0 * scale + layout.balance.offset);
    if crate::workspace_visibility::shown("visible_mixer-meters") {
        let (outer, well) = meter_well(meter, ui.c.scale);
        let paint = MeterPaint::traditional(t);
        ui.c.fill_rrect_matched(outer, 2.0, t.trad_meter_frame);
        ui.c.fill_rrect_matched(well, 1.0, t.trad_meter_well);
        ui.live(Live::Meter(n), outer);
        if paint.style.ticks != Some(false) && well.h >= 8.0 {
            for at in [0.25, 0.5, 0.75] {
                ui.c.fill_cell(Rect::new(well.x, well.y + well.h * at, well.w, seam), t.trad_meter_ticks);
            }
        }
        if let Some(levels) = s.mixer.meters.get(usize::from(n)) {
            let cfg = &s.mixer.meter_cfg;
            let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
            let ys = |db| well.bottom() - well.h * meters::frac(db, cfg.v[meters::k::FLOOR_DB], alt);
            stereo_meter(ui.c, well, levels, cfg, &ys, &paint, None);
        }
    }

    let row_height = UltraStrip::ROW_HEIGHT * scale;
    let row = |cy: f32| Rect::new(left + 2.0, cy - row_height * 0.5, width - 4.0, row_height);
    let mute = row(layout.y(202.0) + layout.balance.offset);
    let mute_hot = ui.hit(mute, Action::Mix(MHit::Led(n)), "Mute; right-click solo; Alt-click solo with inputs");
    os_ui::kit::led(ui.c, t, x, mute.cy(), (6.0 * scale).max(2.0),
        os_ui::kit::State::hover(mute_hot).with_on(mx::audible(s, n)));
    let (start, end) = layout.fader_bounds();
    let value = s.displayed_volume(n);
    let position = |value: f32| end - value.clamp(0.0, 1.0) * (end - start);
    let y = position(value as f32);
    let hit = Rect::new(left + 2.0, start - 12.0 * scale, width - 4.0, end - start + 24.0 * scale);
    let hover = ui.hit(hit, Action::Fader(n), mx::level_text("Volume", value));
    ui.c.fill_rrect(Rect::new(x - 1.5, start, 3.0, end - start), 1.5, t.mixer_strip_dark);
    for db in [0.0, -6.0, -12.0, -18.0] {
        let y = position(fader_value(db));
        for offset in [-9.0, 4.0] {
            ui.c.fill_cell(Rect::new(x + offset, y, 5.0, seam), t.trad_meter_ticks);
        }
    }
    let cap = snap_rect_edges(Rect::new(x - 8.0, y - 12.0 * scale, 16.0, 24.0 * scale), ui.c.scale);
    ui.c.fill_rrect_matched(cap, 2.0, t.splitter_dark);
    let cap_color = t.fader_handle.shade(if hover { 0.18 } else { 0.08 });
    ui.c.fill_rect_gradient(cap.inset(seam), cap_color, cap_color.shade(-0.25), 2.0);
    ui.c.fill_cell(Rect::new(cap.x + 2.0, cap.cy(), cap.w - 4.0, seam),
        if selected { t.accent } else { t.glyph });

    for (id, cy) in [(KnobId::MixPan(n), mute.cy() + UltraStrip::ROW_PITCH * scale),
        (KnobId::MixSep(n), layout.lower_control(3))]
    {
        if id == KnobId::MixSep(n) && !crate::workspace_visibility::shown(STEREO_SEPARATION) { continue; }
        ui.hit(row(cy), Action::Knob(id), s.knob_text(id));
        mixer_knob(ui, id, x, cy, 7.0 * scale, 9.0 * scale, s.knob(id), Some(true));
    }

    let polarity = row(layout.lower_control(5));
    let polarity_on = track.is_some_and(|m| m.polarity);
    let hot = ui.hit(polarity, Action::Mix(MHit::Polarity(n)), "Reverse polarity");
    let ink = if polarity_on { t.accent } else if hot { t.text } else { t.text_dim };
    polarity_icon(ui, x, polarity.cy(), scale, ink);

    let swap = row(layout.lower_control(4));
    let hot = ui.hit(swap, Action::Mix(MHit::Swap(n)), "Swap left & right channels");
    let ink = if track.is_some_and(|m| m.swap) { t.accent } else if hot { t.text } else { t.text_dim };
    let y = swap.cy();
    for dir in [-1.0, 1.0] {
        ui.c.fill_polygon(&[(x + dir * 2.0, y - 5.0 * scale), (x + dir * 7.0, y),
            (x + dir * 2.0, y + 5.0 * scale)], ink);
    }

    if n != 0 {
        use crate::record_light::{self, Lamp, Surface};
        let rec = row(layout.lower_control(2));
        let hot = ui.hit(rec, Action::Mix(MHit::Disk(n)), "Arm / disarm disk recording");
        let lamp = if s.mixer.recording.armed.contains(&n) { Lamp::Armed } else { Lamp::Idle };
        ui.c.push_clip(rec);
        let light = Rect::new(rec.cx() - 8.0, rec.y + 2.0 * scale, 16.0, rec.h - 4.0 * scale);
        record_light::paint(ui.c, t, light, Surface::TraditionalMixer, lamp, hot);
        ui.c.pop_clip();
    }
    channel_lock(ui, s, n, row(layout.lower_control(1)));

    let fx = row(layout.lower_control(0));
    let font = Font::new((10.0 * scale).clamp(7.0, 10.0) as u16);
    effects_button(ui, s, n, fx, font);

    strip_routing(ui, s, n, x, bottom, width, 1.0);
    if selected {
        selection_outline(ui.c, face, radius, (1.5 * ui.c.scale).round() * seam, t.accent);
    }
}

fn effects_button(ui: &mut Ui, s: &State, n: u16, bounds: Rect, font: Font) {
    let t = ui.t;
    let on = !s.mixer.all_fx_bypassed && mx::track(s, n).is_none_or(|m| m.slots_enabled);
    let hot = ui.hit(bounds, Action::Mix(MHit::Effects(n)), "Enable / bypass track effects");
    ui.c.push_clip(bounds);
    if t.style.neon_3036 {
        neon_fx_button(ui, bounds, "FX", font, on, hot || ui.hovering(bounds));
    } else if t.style.vintage_2005 {
        os_ui::kit::styled_surface(ui.c, t, bounds, 0.0, t.window_border, t.button, t.button,
            os_theme::appearance::Finish::Beveled);
        ui.c.text_center(font, bounds, if on { t.accent } else { t.text_dim }, "FX");
    } else {
        ui.c.fill_rrect(bounds, 2.0, if on { t.accent } else { t.button_hi });
        ui.c.text_center(font, bounds, if on { Color::rgb(0x000000) } else { t.text }, "FX");
    }
    ui.c.pop_clip();
}

fn polarity_icon(ui: &mut Ui, x: f32, y: f32, scale: f32, ink: Color) {
    let point = |dx: f32, dy: f32| (x + dx * scale, y + dy * scale);
    let mut glyph = Glyph::new();
    for dir in [-1.0, 1.0] {
        glyph.polygon(&[point(-5.0, 1.5 * dir), point(0.0, 6.0 * dir), point(5.0, 1.5 * dir)]);
    }
    ui.c.glyph(ink, &glyph);
}

fn strip(ui: &mut Ui, s: &State, n: u16, left: f32, bottom: f32, f: &FrameInfo, ly: &Ly, right_rule: bool, smooth_rows: usize) {
    if alt_active(s) { return alt::paint(ui, s, n, left, ly.header_top(), bottom, right_rule); }
    if mx::ultra_compact(s) { return ultra_strip(ui, s, n, left, bottom, ly.header_top(), right_rule); }
    if super::smooth::active(s) { return super::smooth::bank_strip(ui, s, n, left, ly.header_top(), bottom, ly.height, smooth_rows); }
    let width = channel_width(s, n);
    let t = ui.t;
    let track = s.project.mixer.iter().find(|m| m.index == n);
    let selected = s.selected_mixer == n;
    let also = !selected && mx::is_selected(s, n);
    let cx = width / 2.;
    let offset = if s.vintage_2005 { 7.0 } else { 10.0 };
    let (mx, sx) = (left + cx + offset, left + cx - offset);
    let _ = f;

    // Body and the strip divider.
    // The current strip's body is a shade lighter (measured: 0x26292b vs 0x232527).
    let themed = ui.mixer_finish == Finish::Theme;
    let body = if themed {
        if selected { t.mixer_strip.shade(0.03) } else { t.mixer_strip }
    } else if selected { ui.t.s(0x26292b) } else { ui.t.s(0x232527) };
    let tint=track.and_then(|m|m.color).map(crate::views::rgb);
    let body = if (s.ml_clear || s.ml_smooth) && selected { t.mixer_strip.shade(0.065) } else if s.graphite { t.mixer_strip } else { tint.map_or(body, |c| body.mix(c, 0.22)) };
    let flat_body = t.appearance.assigned_colors.traditional_mixer.fill(t.mixer_strip, tint);
    let body = flat_body.unwrap_or(body);
    let lemon = crate::views::lemon(ui);
    let refined = refined(s);
    let header_top = if refined { pixel_grid(s, ly.header_top()) } else { ly.header_top() };
    let body_top = if refined { pixel_grid(s, ly.y(HEAD_Y1) + 1.0) } else { ly.y(HEAD_Y1) + 1.0 };
    let preview = crate::clean_preview::design(s);
    let card_end = card_bottom(s, bottom);
    let body_end = if preview.is_some() && n != 0 { card_end } else { bottom };
    let body_rect = Rect::new(left, body_top, width, body_end - body_top);
    let side = pixel_grid(s, 1.5);
    let seam = 1.0 / ui.c.scale;
    let face_top = if refined { body_top } else { body_rect.y + 1.0 };
    let (face_left, face_width) = if refined {
        (left, if right_rule { width - seam } else { width })
    } else {
        (left + side, width - 2.0 * side)
    };
    let face_end = if preview.is_some() && n == 0 { body_end } else { card_end };
    let card_face = Rect::new(face_left, face_top, face_width, face_end - face_top);
    let card_radius = lk::r_panel(t);
    let channel_ink = os_ui::kit::neon_track_ink(tint, t.note_top);
    if s.fl_aero {
        ui.c.fill_cell(body_rect,t.splitter_dark);
        os_ui::aero::panel(ui.c,card_face,if selected {t.mixer_channel_header_selected} else {body},5.);
    } else if refined {
        ui.c.fill_cell(body_rect, t.splitter_dark);
        separator_face(ui.c, card_face, card_radius, body);
    } else if t.style.neon_3036 {
        ui.c.fill_rect(body_rect, t.mixer_bg);
        os_ui::kit::neon_face(ui.c, t, card_face, card_radius, channel_ink,
            os_ui::kit::State::NORMAL.with_on(selected || also));
    } else if t.style.vintage_2005 && flat_body.is_none() {
        let steel = t.mixer_strip.mix(body, 0.35);
        os_ui::kit::styled_surface(ui.c, t, body_rect, 0.0, t.window_border, steel, steel.shade(-0.03),
            os_theme::appearance::Finish::Beveled);
    } else if lemon {
        // Lemon (spec: ui/lemon-design.md §8): each strip is a rounded card on the dark gap colour.
        ui.c.fill_cell(body_rect, ui.t.s(CARD_GAP));
        ui.c.fill_rrect(card_face, card_radius, body);
    } else {
        ui.c.fill_rect(body_rect, body);
        ui.c.fill_rect(Rect::new(body_rect.right() - 1.0, body_rect.y, 1.0, body_rect.h), ui.t.s(0x1c1f21));
    }
    // Select from the strip body. Below it, only explicit send controls and the footer take clicks.
    let hov = ui.hit(Rect::new(left, header_top, width, (bottom - ROUTING_DECK_H - header_top).max(0.)), Action::Mix(MHit::Strip(n)), mx::name(s, n));

    // Header number (insert strips only; the master's "M" sits in the fixed header band).
    if n != 0 {
        let hr = Rect::new(left, header_top, width, body_top - header_top);
        ui.live(Live::MixerNumber(n), hr.outset(2.));
        let header = Chrome::MixerHeader.get(t);
        if s.fl_aero {
            os_ui::aero::glass(ui.c,hr,if selected {t.mixer_channel_header_selected} else {tint.unwrap_or(t.button)},5.);
        } else if s.ml_clear {
            let channel = tint.unwrap_or_else(||os_theme::ml_clear::track(usize::from(n-1)));
            ui.c.fill_cell(hr, if selected { t.mixer_channel_header_selected } else { channel });
        } else if s.graphite {
            ui.c.fill_cell(hr, t.mixer_channel_header);
            if let Some(color) = tint {
                let rail = if preview.is_some() { Rect::new(hr.x, hr.y, hr.w, 2.0 * seam) }
                    else { Rect::new(hr.x + 1.0, hr.y, hr.w - 2.0, 2.0) };
                ui.c.fill_cell(rail, color);
            }
        } else if t.style.neon_3036 {
            os_ui::kit::neon_face(ui.c, t, hr.inset(1.0), 2.0, channel_ink, os_ui::kit::State::hover(hov));
        } else if t.style.vintage_2005 {
            let regular_body = if themed { t.mixer_strip } else { t.s(0x232527) };
            let face = flat_body.unwrap_or_else(|| tint.map_or(regular_body, |color| regular_body.mix(color, 0.22)));
            crate::vintage::metal(ui.c, hr, t.mixer_strip.mix(face, 0.35));
            crate::vintage::mixer_digits(ui.c, hr, n);
        } else {
            let face = header.unwrap_or_else(|| tint.map_or(t.s(0x2b2e30), |c| t.s(0x2b2e30).mix(c, 0.35)));
            if refined { ui.c.fill_cell(hr, face); }
            else { ui.c.fill_rect(hr, face); }
        }
        if right_rule {
            ui.c.fill_cell(Rect::new(hr.right() - seam, hr.y, seam, hr.h), t.splitter_dark);
        }
        if !t.style.vintage_2005 {
            let c = if hov { t.tx(0x9aa1a5) } else { t.s(0x6d7275) };
            let ink = if s.ml_clear { lk::ink_on(if selected {t.mixer_channel_header_selected} else {tint.unwrap_or_else(||os_theme::ml_clear::track(usize::from(n-1)))}) } else if s.graphite { if selected { t.text } else { t.text_dim } } else if t.style.neon_3036 { channel_ink } else { channel_number_ink(t, c, header) };
            let font = header_font(s);
            ui.c.text_center(font, Rect::new(left, ly.y(HEAD_Y0), width, 21.0), ink, &n.to_string());
        }
    }

    // Aero already has a single glass face behind the whole strip. A second
    // panel here would paint over both rims from the header down to the pan knob.
    if !s.fl_aero {
        let (well_x, well_w) = if refined || lemon { (card_face.x, card_face.w) } else { (left + 1.0, width - 2.0) };
        let well_top = if refined { body_top } else { ly.y(PANEL_Y0) };
        let well = Rect::new(well_x, well_top, well_w, ly.y(PANEL_Y1) - well_top);
        let well_face = if s.graphite { t.mixer_strip } else if themed { t.mixer_strip_dark } else { t.s(0x1d1f21) };
        if refined {
            separator_face(ui.c, well, if s.graphite { 0.0 } else { 9.0 }, well_face);
        } else {
            if t.style.vintage_2005 {
                os_ui::kit::bordered(ui.c, well, 0.0, t.window_border, t.mixer_strip_dark);
            } else {
                ui.c.fill_rrect(well, 9.0, well_face);
            }
            ui.c.fill_cell(Rect::new(well.x, well.y, well.w, 12.0), well_face);
        }
    }

    // Meter slot with its tick marks.
    let alt=matches!(layout_index(s),2|6);
    // Keep the 16-pixel stereo meter clear of the glass rim on narrow strips.
    let meter_x = if s.fl_aero { (mx - 7.5).min(card_face.right() - 3.0 - 16.0) } else { mx - 7.5 };
    let meter = Rect::new(meter_x, ly.y(METER_Y0), 16.0, ly.y(METER_Y1) - ly.y(METER_Y0)-if alt {20.} else {0.});
    let paint = MeterPaint::traditional(t);
    let frame_color = if paint.vintage { t.s(0x191d1e) } else { t.trad_meter_frame };
    let well_color = if paint.vintage { t.s(0x232729) } else { t.trad_meter_well };
    let radius = paint.style.radius.unwrap_or(if lemon { lk::r_small(t) } else { 2.0 });
    let (meter, well) = meter_well(meter, ui.c.scale);
    ui.c.fill_rrect_matched(meter, radius, frame_color);
    if lemon || paint.style.radius.is_some() {
        ui.c.fill_rrect_matched(well, paint.style.radius.map_or(2.5, |r| (r - 1.0).max(0.0)), well_color);
    } else {
        ui.c.fill_rect(well, well_color);
    }
    if t.style.vintage_2005 && crate::workspace_visibility::shown("visible_mixer-meters") {
        for side in 0..2 {
            crate::vintage::meter_idle(ui.c, Rect::new(meter.x + 2.0 + 6.0 * side as f32, meter.y + 2.0, 5.0, meter.h - 4.0));
        }
    } else if paint.style.ticks != Some(false) {
        let ticks = if paint.vintage { t.s(0x111315) } else { t.trad_meter_ticks };
        for y in [181.0, 230.0, 278.0, 327.0, 375.0, 423.0] {
            ui.c.fill_rect(Rect::new(meter.x + 3.0, ly.y(y), 9.0, 1.0), ticks);
        }
    }
    // Per-track peak meter (spec: ui/mixer.md §9): two 6 px bars on the same scale as the "C" column.
    ui.live(Live::Meter(n), meter);
    if let Some(m) = s.mixer.meters.get(usize::from(n)) {
        let cfg = &s.mixer.meter_cfg;
        let (top, bot) = (meter.y + 2.0, meter.bottom() - 2.0);
        let floor = cfg.v[meters::k::FLOOR_DB];
        let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
        let ys = |db: f32| bot - meters::frac(db, floor, alt) * (bot - top);
        stereo_meter(ui.c, well, m, cfg, &ys, &paint, crate::synthwave::active(s).then_some(s.neon_colors.inks[0]));
    }
    if selected && t.style.vintage_2005 {
        ui.c.stroke_rrect(Rect::new(meter.x - 1.0, meter.y - 2.0, meter.w + 2.0, meter.h + 4.0), 1.0, 2.0, t.accent);
    }

    let lamp = track.filter(|track| show_console_lights(s, track))
        .map(|track| console_lights(ui, s, track, meter));

    // Name, rotated, reading upward from the bottom of the meter.
    let name = track.and_then(|m| m.name.clone()).unwrap_or_else(|| if n == 0 { "Master".into() } else { format!("Bus {n}") });
    let name_c = track
        .and_then(|m| m.color)
        .map(crate::views::rgb)
        .map_or(if selected { ui.t.tx(0xaab2b7) } else if also { ui.t.tx(0xe4e8ea) } else { ui.t.s(0x7f868a) }, |c| {
            if also { c.mix(ui.t.tx(0xffffff), 0.5) } else { c.mix(ui.t.s(0x7f868a), 0.4) }
        });
    let name_c = if t.style.neon_3036 && tint.is_some() { channel_ink } else { channel_name_ink(t, name_c) };
    if alt {
        let name_width = width - 4.;
        ui.live(Live::MixerName(n), Rect::new(left+2., meter.bottom()+3., name_width, 15.));
        let label=crate::channel_icons::label(ui.c,s,n,Rect::new(left+2.,meter.bottom()+3.,name_width,15.),name_c);
        let font = label_font(ui.c, Font::new(11), &name, label.w);
        ui.c.text_clip(font,label.x,label.y,label.w,name_c,&name);
    } else {
        let name_top = lamp.map_or(ly.y(PANEL_Y0), |lamp| lamp.bottom() + 2.0);
        let name_rect = Rect::new(left + 2.0, name_top, cx-2., (ly.y(METER_Y1) - name_top).max(0.));
        ui.live(Live::MixerName(n), name_rect);
        let name_rect=crate::channel_icons::vertical_label(ui.c,s,n,name_rect,name_c);
        ui.c.push_clip(name_rect);
        let font = label_font(ui.c, Font::new(if s.graphite {12} else {15}), &name, (meter.bottom()-name_rect.y-2.).max(1.));
        ui.c.text_vertical(font, sx - 7.0, meter.bottom() - 1.0, name_c, &name);
        ui.c.pop_clip();
    }
    let kx=left+cx;
    let enabled = mx::audible(s, n);
    let led_y = ly.y(LED_Y);
    // In the narrow modern layouts, share the control row below the name.
    let shared_row = !s.vintage_2005 && matches!(layout_index(s), 0 | 2)
        && track.is_some() && crate::workspace_visibility::shown("visible_mixer-channel-lock");
    // On a slim 3036 strip keep the two targets together and clear of the lit rim.
    let pair = shared_row || (t.style.neon_3036 && width <= 48.0 && track.is_some()
        && crate::workspace_visibility::shown("visible_mixer-channel-lock"));
    let led_x = if pair { kx - if t.style.neon_3036 { 9.0 } else { 8.0 } } else { kx };
    ui.hit(Rect::new(led_x - 7., led_y - 7., 14., 14.), Action::Mix(MHit::Led(n)), "Mute; right-click solo; Alt-click solo with inputs");
    if preview.is_some() {
        super::preview_enable_square(ui, led_x, led_y, enabled);
    } else {
        led(ui, led_x, led_y, enabled);
    }
    let lock = if pair {
        Rect::new(kx + if t.style.neon_3036 { -2.0 } else { 1.0 }, led_y - 7., 14., 14.)
    } else if kx + 22. <= left + width {
        Rect::new(kx + 8., led_y - 7., 14., 14.)
    } else {
        Rect::new(kx - 7., led_y - 23., 14., 14.)
    };
    channel_lock(ui, s, n, lock);
    // Meters animate independently of the pan, fader and routing controls.
    let controls_top = ly.y(PAN_Y) - 18.;
    let controls = Rect::new(left, controls_top, width, (bottom - controls_top).max(0.));
    ui.part(crate::app::Seg::MixerControls(n), controls, |ui| {
        let pan = KnobId::MixPan(n);
        ui.hit(Rect::new(kx - 14.0, ly.y(PAN_Y) - 14.0, 28.0, 28.0), Action::Knob(pan), s.knob_text(pan));
        if s.graphite {
            let hot = ui.hovering(Rect::new(kx - 14., ly.y(PAN_Y) - 14., 28., 28.));
            console_skin::knob(ui, pan, kx, ly.y(PAN_Y), 9., s.knob(pan), t.knob_ring, hot);
        } else {
            mixer_knob(ui, pan, kx, ly.y(PAN_Y), 10.5, 15.0, s.knob(pan), Some(true));
        }

        // Reverse polarity (⇕) and swap left / right (⇔) buttons, lit when on, then the separation knob (§4).
        // They keep their size and spacing below the fader's top at any mixer height (FL's short mixer stacks them the
        // same way), so they are placed from the fader's top, not scaled with it.
        let (pol, swp) = (track.is_some_and(|m| m.polarity), track.is_some_and(|m| m.swap));
        let top = ly.y(TRACK_Y0);
        let (sep_y, swap_y, ring_y) = (top + SEP_Y - TRACK_Y0, top + SWAP_Y - TRACK_Y0, top + RING_Y - TRACK_Y0);
        let stereo_x = if refined { sx + 1.5 } else { sx };
        let factor = if refined { 0.8 } else { 1.0 };
        let x = |dx: f32| stereo_x + dx * factor;
        let point = |dx: f32, dy: f32, y: f32| (x(dx), y + dy * factor);
        let pr = Rect::new(stereo_x - 8.0, sep_y - 8.0, 16.0, 16.0);
        let hp = ui.hit(pr, Action::Mix(MHit::Polarity(n)), "Reverse polarity");
        let ink = if pol { ui.t.h(0xf3b234) } else if hp { ui.t.tx(0xffffff) } else { ui.t.tx(0xb7c3ca) };
        polarity_icon(ui, stereo_x, sep_y, factor, ink);
        let wr = Rect::new(stereo_x - 8.0, swap_y - 8.0, 16.0, 16.0);
        let hw = ui.hit(wr, Action::Mix(MHit::Swap(n)), "Swap left & right channels");
        let mut g = Glyph::new();
        g.polygon(&[point(-1.0, -6.0, swap_y), point(-7.0, 0.0, swap_y), point(-1.0, 6.0, swap_y)]);
        g.polygon(&[point(1.5, -6.0, swap_y), point(7.5, 0.0, swap_y), point(1.5, 6.0, swap_y)]);
        ui.c.glyph(if swp { if ui.t.style.neon_3036 { ui.t.accent } else { Color::rgb(0x5fb6f0) } } else if hw { ui.t.tx(0xffffff) } else { ui.t.tx(0xb7c3ca) }, &g);
        ui.c.fill_rect(Rect::new(stereo_x - 0.5, swap_y - 6.0 * factor, 1.0, 12.0 * factor), ui.t.s(0x5a6266));
        let sep = KnobId::MixSep(n);
        // Keep both the drawn halo and the pointer target inside the stereo-control lane.
        // The lower edge is the disk-arm row, even on strips where no button is drawn.
        let lane_left = left + seam;
        let lane_right = mx - 9.0 - seam;
        let lane_top = wr.bottom() + seam;
        let lane_bottom = bottom - 122.0 - seam;
        let growth = ((width - 35.0) * 0.16).clamp(0.0, 4.0);
        let desired = preview.map_or(9.0 + growth, |design| design.mixer_stereo_knob_radius.unwrap_or(9.5) + 2.0);
        let extent = desired.min((lane_right - lane_left) / 2.0).min((lane_bottom - lane_top) / 2.0);
        if extent >= 4.5 {
            let knob_x = stereo_x.max(lane_left + extent).min(lane_right - extent);
            let knob_y = ring_y.max(lane_top + extent).min(lane_bottom - extent);
            let hit = Rect::new(knob_x - extent, knob_y - extent, 2.0 * extent, 2.0 * extent);
            ui.hit(hit, Action::Knob(sep), s.knob_text(sep));
            if preview.is_some() {
                super::preview_stereo_knob(ui, sep, knob_x, knob_y, (extent - 2.0).max(2.5), hit, s.knob(sep));
            } else {
                let halo = (9.5 * factor + growth).min(extent - 0.75);
                let radius = (6.0 * factor + growth).min(halo - 1.0);
                mixer_knob(ui, sep, knob_x, knob_y, radius, halo, s.knob(sep), Some(true));
            }
        }

        // Fader: track, gain marks, handle (green on the selected strip, with the track lit below it).
        let track_y1 = bottom - 99.0;
        if ui.c.ml_clear {
            super::clean::clear_rail(ui, mx, ly.y(TRACK_Y0), track_y1, t.splitter_dark);
        } else if lemon {
            ui.c.fill_rrect(Rect::new(mx - 2.0, ly.y(TRACK_Y0), 4.0, track_y1 - ly.y(TRACK_Y0)), 2.0, ui.t.s(0x141618));
        } else {
            ui.c.fill_rect(Rect::new(mx - 1.5, ly.y(TRACK_Y0), 3.0, track_y1 - ly.y(TRACK_Y0)), ui.t.s(0x141618));
        }
        let v = s.displayed_volume(n) as f32;
        // max/min, not clamp: a very short window gives track_y1 < ly.y(TRACK_Y0) (clamp would panic).
        let position = |value: f32| track_y1 - value.clamp(0.0, 1.0) * (track_y1 - top).max(1.0);
        let hy = if t.style.vintage_2005 { position(v) }
            else { (ly.y(HANDLE_0DB + (0.8 - v) * 440.0)).min(track_y1 - 5.0).max(top + 5.0) };
        if t.style.vintage_2005 {
            crate::vintage::fader_unity(ui.c, mx, position(0.8), 6.0);
        } else {
            fader_marks(ui, mx, track_y1, ly);
        }
        if selected {
            if ui.c.ml_clear {
                super::clean::clear_rail(ui, mx, hy, track_y1, t.accent);
            } else if lemon {
                ui.c.fill_rrect(Rect::new(mx - 1.5, hy, 3.0, track_y1 - hy), 1.5, t.accent);
            } else {
                ui.c.fill_rect(Rect::new(mx - 1.0, hy, 2.0, track_y1 - hy), ui.t.a(0x8ec63a));
            }
        }
        let hov = ui.hit(Rect::new(mx - 9.0, ly.y(TRACK_Y0) - 5.0, 18.0, track_y1 - ly.y(TRACK_Y0) + 10.0), Action::Fader(n), mx::level_text("Volume", f64::from(v)));
        if refined && !ui.mixer_skin.uses(crate::mixer_skin::Part::Fader) {
            clean_fader(ui, mx, hy, selected, hov);
        } else if themed {
            themed::fader(ui, mx, hy, selected, hov);
        } else {
            fader_handle(ui, mx, hy, selected, hov);
        }

        let master=n==0;
        let by=bottom;
        if matches!(layout_index(s),1|4|5) {
            let readout=Rect::new(left+2.,by-103.,width-4.,18.);
            ui.live(Live::MixerGainReadout(n), readout.outset(1.));
            let text=fader_db_text(f64::from(v));
            let mut font=Font::new(10);
            for size in (8..=10).rev() {
                font=Font::new(size);
                if ui.c.text_width(font,&text)<=readout.w-2. {break;}
            }
            if !t.style.neon_3036 && !s.fl_aero { ui.c.fill_rect(readout, body); }
            ui.c.push_clip(readout);
            let ink = flat_body.map_or(t.text, |face| os_theme::fl::readable(t.text, face, 0.45));
            ui.c.text_center(font,readout,ink,&text);
            ui.c.pop_clip();
        }
        let fx = Rect::new(left + cx - 12.0, by - 79.0, 24.0, 16.0);
        effects_button(ui, s, n, fx, Font::new(10));
        if !master {
            use crate::record_light::{self, Lamp, Surface};
            use os_theme::appearance::RecordLightStyle;
            let surface = Surface::TraditionalMixer;
            let style = surface.appearance(t).style;
            let rec = if t.style.vintage_2005 || style == RecordLightStyle::Original {
                Rect::new(sx - 7., by - 122., 14., 14.)
            } else if style == RecordLightStyle::RecBadge {
                // Use the space to the left of the fader without widening the insert.
                let left = (sx - 28.).max(left + 1.);
                Rect::new(left, by - 122., sx + 10. - left, 14.)
            } else {
                Rect::new(sx - 9., by - 122., 18., 14.)
            };
            let hover = ui.hit(rec, Action::Mix(MHit::Disk(n)), "Arm / disarm disk recording");
            let lamp = if s.mixer.recording.armed.contains(&n) { Lamp::Armed } else { Lamp::Idle };
            record_light::paint(ui.c, t, rec, surface, lamp, hover);
        }
        // Routing (spec: ui/mixer.md §5): the current track's green ⬇ (its cables are drawn over all strips: `cables`),
        // a send knob where the current track sends, else the ▲ "route to this track" button; an orange "^" marks tracks that receive a route.
        let kx=left+width/2.;
        let ay = by - 38.0;
        let cur = s.selected_mixer;
        let cur_name = mx::name(s, cur);
        if selected {
            down_arrow(ui, s, kx, ay);
        } else if let Some(level) = mx::send(s, cur, n) {
            // Send knob (fader law) with its arc, the green "^" that removes the route; its cable is drawn with the others.
            let ky = by - 40.0;
            let id = KnobId::Send(cur, n);
            ui.hit(Rect::new(kx - 13.0, ky - 13.0, 26.0, 26.0), Action::Knob(id), s.knob_text(id));
            send_knob(ui, s, n, kx, ky, level);
            let ur = Rect::new(kx - 6.0, by - 61.0, 12.0, 8.0);
            let hov = ui.hit(ur, Action::Mix(MHit::Unroute(n)), format!("Remove the send from {cur_name} to {}", mx::name(s, n)));
            ui.c.fill_polygon(&[(kx - 4.0, by - 55.0), (kx, by - 59.0), (kx + 4.0, by - 55.0)], if hov { ui.t.tx(0xffffff) } else { t.accent });
        } else if !(master && cur == 0) {
            let hint = format!("Enable send from {cur_name} to {}  Ctrl/Shift", mx::name(s, n));
            let hov = ui.hit(route_hit_rect(kx, ay, width), Action::Mix(MHit::Route(n)), hint);
            let mut g = Glyph::new();
            g.polygon(&[(kx - 6.5, ay + 3.0), (kx, ay - 3.5), (kx + 6.5, ay + 3.0)]);
            ui.c.glyph(if hov { t.accent } else { ui.t.tx(0xd8e0e6) }, &g);
            if !master && mx::receives(s, n) {
                ui.c.fill_polygon(&[(kx - 3.5, ay - 9.0), (kx, ay - 12.5), (kx + 3.5, ay - 9.0)], ui.t.h(0xf09a28));
            }
        }
    });
    if selected || also {
        let ink = flat_body.map_or(t.accent, |face| os_theme::fl::readable(t.accent, face, 0.35));
        if s.graphite {
            let rail_width = if preview.is_some() { width } else { width - seam };
            ui.c.fill_cell(Rect::new(left, header_top, rail_width, 2.0 * seam), t.accent);
        } else if t.style.vintage_2005 {
            ui.c.stroke_rrect(Rect::new(left + 0.75, header_top + 0.75, width - 1.5, bottom - header_top - 17.5), 0.0, 1.0, ink);
        } else if lemon {
            let outline = Rect::new(left, header_top, width, card_face.bottom() - header_top);
            selection_outline(ui.c, outline, card_radius.min(card_face.w / 2.0).min(card_face.h / 2.0), side, ink);
        } else {
            let outline = Rect::new(left + 0.75, header_top + 0.75, width - 1.5, bottom - header_top - 1.5);
            ui.c.stroke_rrect(outline, 0.0, 1.5, ink);
        }
    }
    if s.vintage_2005 && mx::has_separator(s, n) {
        let r = Rect::new(left, ly.y(HEAD_Y0), 4.0, bottom - ly.y(HEAD_Y0) - 16.0);
        crate::vintage::mixer_divider(ui.c, r);
    }
}

// Snap the origin and size separately so neighbouring strips have the same physical
// dimensions even when their logical centres land on opposite sides of a pixel.
fn meter_well(r: Rect, scale: f32) -> (Rect, Rect) {
    let snap = |v: f32| (v * scale).round() / scale;
    let outer = Rect::new(snap(r.x), snap(r.y), snap(r.w), snap(r.h));
    (outer, outer.inset((2.0 * scale).round().max(1.0) / scale))
}

fn stereo_meter(c: &mut os_ui::Canvas, area: Rect, levels: &meters::Meter,
    cfg: &meters::Settings, ys: &dyn Fn(f32) -> f32, paint: &MeterPaint, light: Option<Color>,
) {
    if area.is_empty() || !c.visible(area) {
        return;
    }
    let scale = c.scale;
    let left = (area.x * scale).round();
    let pixels = (area.w * scale).round();
    let gap = (pixels * paint.style.gap.unwrap_or(0.0)).round().max(if c.ml_clear && pixels>=3. {1.} else {0.});
    // Centre an odd spare pixel outside both lanes on Aero so it cannot
    // form a dark vertical seam between two equal-height stereo signals.
    let pixels = if c.fl_aero { pixels - (pixels-gap).rem_euclid(2.) } else { pixels };
    let half = ((pixels - gap) * 0.5).floor();
    if half < 1.0 { return; }
    let bar = (half * paint.style.width.unwrap_or(1.0)).round().clamp(1.0, half);
    let margin = ((half - bar) * 0.5).floor();
    let width = bar / scale;
    for (lane, offset) in [margin, pixels - margin - bar].into_iter().enumerate() {
        let x = (left + offset) / scale;
        paint_meter_bar(c, x, width, area.bottom(), levels.db[lane], levels.hold[lane], cfg, ys, paint);
        let db = levels.db[lane];
        if let Some(ink) = light.filter(|_| !c.fl_aero && db.is_finite() && db > cfg.v[meters::k::FLOOR_DB]) {
            let tip = ys(db).clamp(area.y,area.bottom());
            let ink = if db >= cfg.v[meters::k::RED_DB] { paint.bands[2].0 }
                else if db >= cfg.v[meters::k::YELLOW_DB] { paint.bands[1].0 } else { ink };
            let h = (area.bottom()-tip).min(9.);
            if h > 0. {
                c.fill_rect_gradient(Rect::new(x,tip,width,h), ink.with_alpha(180),ink.with_alpha(0),0.);
                c.fill_rect(Rect::new(x,tip,width,h.min(1.5)),ink.shade(0.38));
            }
        }
    }
}

pub(crate) fn preview_peak_meter(c: &mut os_ui::Canvas, t: &Palette, rect: Rect,
    db: [f32; 2], cfg: &meters::Settings,
) {
    let paint = MeterPaint::traditional(t);
    let radius = paint.style.radius.unwrap_or(2.0);
    let (rect, well) = meter_well(rect, c.scale);
    c.fill_rrect_matched(rect, radius, t.trad_meter_frame);
    c.fill_rrect_matched(well, (radius - 1.0).max(0.0), t.trad_meter_well);
    let floor = cfg.v[meters::k::FLOOR_DB];
    let y = |db| well.bottom() - meters::frac(db, floor, false) * well.h;
    if paint.style.ticks != Some(false) {
        for db in [-36.0, -24.0, -12.0, -6.0, 0.0, 6.0] {
            c.fill_rect(Rect::new(well.x, y(db), well.w, 1.0), t.trad_meter_ticks);
        }
    }
    let levels = meters::Meter { db, hold: db.map(|value| value + 3.0), ..Default::default() };
    stereo_meter(c, well, &levels, cfg, &y, &paint, None);
}

#[cfg(test)]
#[test]
fn neon_3036_meter_pixels_match_at_fractional_scales() {
    let theme = os_theme::design::neon_3036();
    let cfg = meters::Settings::default();
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        for phase in [0.0, 0.25, 0.5, 0.75] {
            let rect = Rect::new(3.0 + phase, 2.0, 16.0, 96.0);
            let render = |levels| {
                let mut canvas = os_ui::Canvas::new(48, 204, scale).unwrap();
                preview_peak_meter(&mut canvas, theme, rect, levels, &cfg);
                canvas.pixmap
            };
            let idle = render([meters::SILENT; 2]);
            let left = render([-12.0, meters::SILENT]);
            let right = render([meters::SILENT, -12.0]);
            let mid = (50.0 * scale) as usize * 48;
            let start = (rect.x * scale).round() as usize;
            let w = (rect.w * scale).round() as usize;
            let idle_row = &idle.pixels()[mid + start..mid + start + w];
            assert!(idle_row.iter().eq(idle_row.iter().rev()), "meter frame at {scale}x");
            let mut signal = false;
            for ((base, l), r) in idle.pixels().chunks(48).zip(left.pixels().chunks(48)).zip(right.pixels().chunks(48)) {
                let width = l.iter().zip(base).filter(|(a,b)| a != b).count();
                let other = r.iter().zip(base).filter(|(a,b)| a != b).count();
                assert_eq!(width, other, "stereo bar at {scale}x, phase {phase}");
                signal |= width > 0;
            }
            assert!(signal);
        }
    }
}

/// The number header is square and the strip face rounds into the bottom edge.
fn selection_outline(canvas: &mut os_ui::Canvas, bounds: Rect, radius: f32, stroke: f32, color: Color) {
    let edge = snap_rect_edges(bounds, canvas.scale).inset(stroke / 2.0);
    if edge.w <= 0.0 || edge.h <= 0.0 {
        return;
    }
    let radius = (radius - stroke / 2.0).max(0.0);
    let tangent = radius * 0.552_284_8;
    let (left, top, right, bottom) = (edge.x, edge.y, edge.right(), edge.bottom());
    let mut path = tiny_skia::PathBuilder::new();
    path.move_to(left, top);
    path.line_to(right, top);
    path.line_to(right, bottom - radius);
    path.cubic_to(right, bottom - radius + tangent, right - radius + tangent, bottom, right - radius, bottom);
    path.line_to(left + radius, bottom);
    path.cubic_to(left + radius - tangent, bottom, left, bottom - radius + tangent, left, bottom - radius);
    path.close();
    if let Some(path) = path.finish() {
        canvas.stroke(&path, stroke, color);
    }
}

fn clean_fader(ui: &mut Ui, x: f32, y: f32, selected: bool, hover: bool) {
    if ui.c.fl_aero { return os_ui::aero::fader(ui.c,Rect::new(x-8.,y-10.,16.,20.),selected || hover); }
    if ui.c.ml_clear { return super::clean::clear_fader(ui,x,y,selected,hover); }
    if ui.t.style.ml_smooth { return super::clean::smooth_fader(ui, x, y, hover); }
    let edge = 1.0 / ui.c.scale;
    let cap = snap_rect_edges(Rect::new(x - 7.6, y - 12.4, 15.2, 24.8), ui.c.scale);
    let face = cap.inset(edge);
    let base = ui.t.fader_handle;
    let top = base.shade(if hover { 0.23 } else { 0.1 });
    let bottom = base.shade(if hover { -0.07 } else { -0.24 });
    ui.c.fill_rrect_matched(cap, 4.0, ui.t.splitter_dark);
    ui.c.fill_rect_gradient(face, top, bottom, 4.0 - edge);
    if ui.t.style.graphite {
        ui.c.fill_cell(Rect::new(face.x + 2.0 * edge, face.y, face.w - 4.0 * edge, edge), base.shade(0.27));
    }
    let ink = if selected { ui.t.accent } else { ui.t.glyph };
    ui.c.fill_rrect(Rect::new(face.x + 1.5, cap.cy() - edge, face.w - 3.0, 2.0 * edge), edge, ink);
}

fn fader_marks(ui: &mut Ui, mx: f32, track_y1: f32, ly: &Ly) {
    let marks = [0.0, -6.0, -12.0, -18.0]
        .map(|db| ly.y(HANDLE_0DB + (0.8 - fader_value(db)) * 440.0).floor());
    let ys = &marks[..marks.iter().take_while(|&&y| y < track_y1 - 1.0).count()];
    let (tick, rail) = (ui.t.s(0x181a1c), ui.t.s(0x202324));
    for w in ys.windows(2) {
        let (a, b) = (w[0] + 2.0, w[1] - 1.0);
        if b > a {
            ui.c.fill_rect(Rect::new(mx - 7.5, a, 4.0, b - a), rail);
            ui.c.fill_rect(Rect::new(mx + 3.5, a, 4.0, b - a), rail);
        }
    }
    for &y in ys {
        ui.c.fill_rect(Rect::new(mx - 9.5, y, 6.0, 1.0), tick);
        ui.c.fill_rect(Rect::new(mx + 3.5, y, 6.0, 1.0), tick);
    }
}


<<<<<<< HEAD
fn layout_picker(ui:&mut Ui,s:&State,r:Rect) {
    if s.vintage_2005 { return; }
    let b=Rect::new(r.right()-208.,r.y+2.,112.,20.);
    let hover=ui.hit(b,Action::Mix(MHit::Layout),"Traditional mixer layout");
    ui.c.fill_rrect(b,3.,if hover {ui.t.button_hi} else {ui.t.sunken});
    ui.c.text_clip(Font::new(13),b.x+6.,b.y+2.,b.w-22.,ui.t.text,mx::TRADITIONAL_LAYOUTS[layout_index(s) as usize]);
    ui.c.fill_polygon(&[(b.right()-13.,b.y+8.),(b.right()-5.,b.y+8.),(b.right()-9.,b.y+12.)],ui.t.text);
}
fn plugin_list(ui:&mut Ui,s:&State,n:u16,r:Rect) {
    let rows=((r.h/19.).floor() as usize).min(10);
    for i in 0..rows {
        let k=mx::visible_user_slot(s,n,i);
        let b=Rect::new(r.x,r.y+i as f32*19.,r.w,18.);
        let plugin = mx::slot_name(s, n, k);
        ui.c.fill_rrect(b, 2.0, if ui.mixer_finish == Finish::Theme { ui.t.slot } else { ui.t.sunken });
        let text = Rect::new(b.x + 3.0, b.y, b.w - 6.0, b.h);
        paint_slot_label(ui, text, plugin.as_deref(), i + 1, 12, 3.0, None);
        let hint = plugin.unwrap_or_else(|| format!("Slot {}", i + 1));
        ui.hit(b, Action::Mix(MHit::TrackSlot(n, k)), hint);
||||||| 1e1823b5
fn layout_picker(ui:&mut Ui,s:&State,r:Rect) {
    if s.vintage_2005 { return; }
    let b=Rect::new(r.right()-208.,r.y+2.,112.,20.);
    let hover=ui.hit(b,Action::Mix(MHit::Layout),"Traditional mixer layout");
    ui.c.fill_rrect(b,3.,if hover {ui.t.button_hi} else {ui.t.sunken});
    ui.c.text_clip(Font::new(13),b.x+6.,b.y+2.,b.w-22.,ui.t.text,mx::TRADITIONAL_LAYOUTS[layout_index(s) as usize]);
    ui.c.fill_polygon(&[(b.right()-13.,b.y+8.),(b.right()-5.,b.y+8.),(b.right()-9.,b.y+12.)],ui.t.text);
}
fn plugin_list(ui:&mut Ui,s:&State,n:u16,r:Rect) {
    let rows=((r.h/19.).floor() as usize).min(10);
    for i in 0..rows {
        let k=mx::visible_user_slot(s,n,i);
        let b=Rect::new(r.x,r.y+i as f32*19.,r.w,18.);
        let plugin = mx::slot_name(s, n, k);
        ui.c.fill_rrect(b, 2.0, if ui.mixer_finish == Finish::Theme { ui.t.slot } else { ui.t.sunken });
        let text = Rect::new(b.x + 3.0, b.y, b.w - 6.0, b.h);
        paint_slot_label(ui, text, plugin.as_deref(), i + 1, 12, 3.0);
        let hint = plugin.unwrap_or_else(|| format!("Slot {}", i + 1));
        ui.hit(b, Action::Mix(MHit::TrackSlot(n, k)), hint);
=======
fn layout_picker(ui: &mut Ui, s: &State, b: Rect) {
    if crate::clean_preview::design(s).is_some() {
        let label = format!("{} ▾", mx::traditional_label(layout_index(s)));
        super::attached_header_button(ui, b, &label, MHit::Layout, false, true);
        return;
>>>>>>> ml-new
    }
    let hover=ui.hit(b,Action::Mix(MHit::Layout),"Traditional mixer layout");
    if ui.t.style.neon_3036 {
        os_ui::kit::neon_face(ui.c, ui.t, b, 3.0, ui.t.note_top, os_ui::kit::State::hover(hover));
    } else {
        ui.c.fill_rrect(b,3.,if hover {ui.t.button_hi} else {ui.t.sunken});
    }
    let font = Font::new(13);
    let text_y = (b.cy() - ui.c.line_height(font) / 2.0).round();
    ui.c.text_clip(font,b.x+6.,text_y,b.w-22.,ui.t.text,mx::traditional_label(layout_index(s)));
    ui.c.fill_polygon(&[(b.right()-13.,b.cy()-2.),(b.right()-5.,b.cy()-2.),(b.right()-9.,b.cy()+2.)],ui.t.text);
}
