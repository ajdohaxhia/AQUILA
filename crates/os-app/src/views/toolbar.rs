// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The toolbar rows, their panels wherever the layout puts them (`crate::toolbar`), and the editor's palette.
// spec: ui/main-window.md §1–3, ui/toolbar-menu.md §8

mod aero;

use std::borrow::Cow;
use std::ops::Range;

use crate::workspace_visibility::{shown, WINDOW_BUTTONS};

use os_ui::{tabler::TablerIcon, Color, Font, Rect};

use super::{menus, sunken, tool_button, FrameInfo};
use crate::app::{Action, Live, State, Ui, Win};
use crate::command_search;
use crate::icons::{self, Icon};
use crate::toolbar::{place, At, BarHit, HintLine, Moving, Panel, Placed, Spacing, Target, Tile, PANELS, ROW_H, TRANSPORT_TAPPER_WIDTH};

/// The ▶ arrow's width at the band's right end.
pub const MORE_W: f32 = 18.0;
/// The overflow arrow provides access to windows hidden by a narrow toolbar.
pub const MORE_HINT: &str = "More windows and toolbar options";
pub(crate) const OPEN_HIGHLIGHTS: &str = "visible_win-open-highlights";
pub(crate) const AUTO_HIDE_LABEL: &str = "Auto-hide toolbar";
pub(crate) const AUTO_HIDE_VISIBILITY: &str = "visible_toolbar-auto-hide";
pub(crate) const AERO_FOLD: &str = "visible_aero-folding-toolbar";
pub(crate) const AERO_EXPANDED: &str = "fl_aero_toolbar_expanded";
const DISCLOSURE: f32 = 44.;
pub(crate) const AUTO_HIDE_EDGE: f32 = 3.0;

pub(super) const STAR_HINT: &str = "Star on GitHub";
pub(super) const SUPPORT_HINT: &str = "Support AQUILA on Ko-fi";

/// The heart of the ML Smooth bar (`smooth_bar`).
pub(crate) fn support_button(ui: &mut Ui, r: Rect) {
    let hover = ui.hit(r, Action::Support, SUPPORT_HINT);
    ui.c.fill_rrect(r, 4.0, if hover { Color::rgb(0xf7f473) } else { Color::rgb(0xe9e554) });
    ui.c.icon(&super::glyphs::HEART, Rect::new(r.cx() - 7.0, r.cy() - 7.0, 14.0, 14.0), Color::rgb(0x14171a));
}

/// The star of the ML Smooth bar (`smooth_bar`).
pub(crate) fn star_button(ui: &mut Ui, r: Rect) {
    let hover = ui.hit(r, Action::Star, STAR_HINT);
    ui.c.fill_rrect(r, 4.0, if hover { Color::rgb(0xf7f473) } else { Color::rgb(0xe9e554) });
    ui.c.text_center(Font::new(12), r, Color::rgb(0x14171a), STAR_HINT);
}

/// Every open window stays lit, including covered, collapsed and detached editors.
pub(super) fn window_shortcut_open(s: &State, action: &Action) -> bool {
    shown(OPEN_HIGHLIGHTS) && match action {
        Action::ToggleWin(win) => s.shown(*win),
        Action::ProjectPicker => crate::project_picker::is_open(s),
        Action::PickerOpen => crate::plugin_menu::is_open(s),
        _ => false,
    }
}

/// The Studio toolbar's corners.
const STUDIO_RADIUS: f32 = 6.0;

fn studio_tile(ui: &mut Ui, rect: Rect, face: Color) {
    if rect.w <= 2.0 || rect.h <= 2.0 {
        return;
    }
    if ui.t.style.fl_aero { return os_ui::aero::glass(ui.c,rect,face,5.); }
    if ui.t.style.ml_smooth {
        ui.c.fill_rrect_matched(rect, 4., ui.t.button_border);
        ui.c.fill_rect_gradient(rect.inset(1. / ui.c.scale), face.shade(0.05), face.shade(-0.04), 3.);
        return;
    }
    if ui.t.style.graphite {
        os_ui::kit::bordered(ui.c, rect, 0., ui.t.button_border, face);
        return;
    }
    if ui.t.style.neon_3036 {
        ui.c.fill_rrect(rect, STUDIO_RADIUS, face);
        os_ui::kit::neon_rim(ui.c, ui.t, rect, STUDIO_RADIUS, ui.t.note_top, os_ui::kit::NEON_IDLE_RIM);
        return;
    }
    os_ui::kit::lemon::raised_face(ui.c, rect, STUDIO_RADIUS.min(rect.h / 2.0), face);
}

/// Where the panels of a band `width` px wide must end to show, when all of them need `full` (`toolbar::natural_width`;
/// 1440 for the classic layout, whose last utility button ends at x 1437): anywhere when all of them fit, else before
/// the arrow. A narrower band leaves out the panels that don't fit, from the right of each row, and draws the ▶ arrow
/// at its right end. Spec: ui/ui-scaling.md §1 "Toolbars scaling".
pub fn room(width: f32, full: f32) -> f32 {
    if width >= full { f32::INFINITY } else { width - MORE_W }
}

/// How the panels of `s`'s look stand in their slots.
fn spacing(s: &State) -> Spacing {
    if s.vintage_2005 { Spacing::Vintage } else if s.graphite { Spacing::Tight } else { Spacing::Whole }
}

/// `room` for the band of `s`, `width` px wide.
pub fn fit(s: &State, width: f32) -> f32 {
    room(width, crate::toolbar::natural_width(&s.bar.layout, s.bar.editing, spacing(s)))
}

/// The Toolbars menu's switches (spec: ui/toolbar-menu.md §8): app-wide, kept in `settings.txt` across runs but for
/// Hide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opts {
    /// Group and row separator lines (§2).
    pub separators: bool,
    /// Square buttons without face and edges (§3).
    pub flat: bool,
    /// The compact hint field after Project Info.
    pub hint_bar: bool,
    /// Toolbar and menu bar hidden, the browser and workspace up to the window's top (§5).
    pub hidden: bool,
    /// Show detected MIDI chords near the status bar (§1): the chord of the keys held on a MIDI device, the typing
    /// keyboard or the touch keyboard, named in the status panel and the hint bar.
    pub chords: bool,
    /// Reveal the toolbar at the window's top edge.
    pub auto_hide: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { separators: true, flat: false, hint_bar: true, hidden: false, chords: false, auto_hide: false }
    }
}

impl Opts {
    /// The saved switches, with defaults for profiles made before a switch was added.
    pub fn load() -> Opts {
        use crate::settings_file::flag;
        let d = Opts::default();
        Opts {
            separators: flag("toolbar_separators", d.separators),
            flat: flag("toolbar_flat_buttons", d.flat),
            hint_bar: flag("toolbar_inline_hint", d.hint_bar),
            hidden: false,
            chords: flag("toolbar_midi_chords", d.chords),
            auto_hide: flag("toolbar_auto_hide", d.auto_hide),
        }
    }

    /// Keeps the switches but Hide for the next start.
    pub fn save(&self) {
        use crate::settings_file::set_flag;
        set_flag("toolbar_separators", self.separators);
        set_flag("toolbar_flat_buttons", self.flat);
        set_flag("toolbar_inline_hint", self.hint_bar);
        set_flag("toolbar_midi_chords", self.chords);
        set_flag("toolbar_auto_hide", self.auto_hide);
    }
}

/// The Toolbars menu entries that work (§8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// The toolbar editor on / off.
    Edit,
    SmoothLayout,
    Separators,
    Flat,
    HintBar,
    FloatHint,
    HintText(u8),
    Tesla,
    CpuMemory,
    Hide,
    AutoHide,
    /// Show detected MIDI chords near the status bar.
    Chords,
}

pub(crate) fn auto_hide(s: &State) -> bool {
    s.toolbar.auto_hide && shown(AUTO_HIDE_VISIBILITY)
}

pub(crate) fn visible(s: &State) -> bool {
    s.native_view.is_none() && !s.toolbar.hidden && (!auto_hide(s) || s.toolbar_revealed || s.bar.editing)
}

/// The toolbar's rows, the bottom edge excepted, in a band `width` px wide: one band, repainted whole while the
/// separators are off (their contents are moved by a pixel after painting, `paint`).
pub fn band(s: &State, width: f32) -> Rect {
    if super::control_bar::active(s) { return Rect::new(0.0, 0.0, width, super::control_bar::HEIGHT); }
    Rect::new(0.0, 0.0, width, if super::smooth_bar::active(s) { super::smooth_bar::HEIGHT } else { display_layout(s).height() })
}

/// The chord to name beside the hint: the keys held now, while Show detected MIDI chords near the status bar is on.
fn chord_shown(s: &State) -> Option<&str> {
    s.toolbar.chords.then_some(s.chord_held.as_deref()).flatten()
}

fn btn(x: f32, y: f32) -> Rect {
    Rect::new(x, y, 30.0, 33.0)
}

/// What a panel paints with: where it is, where the row's room ends (`room`, band px) and whether it is a palette
/// tile's picture (`preview`: nothing it paints may change the state, such as the tempo digits' places).
struct Ctx<'a> {
    s: &'a State,
    f: &'a FrameInfo,
    a: At,
    fit: f32,
    preview: bool,
}

pub(crate) fn legacy_vintage(s: &State) -> bool {
    s.vintage_2005 && !crate::settings_file::flag("toolbar_vintage_custom_layout",false)
}

pub(crate) fn visibility_tile(s: &State, key: &str) -> Option<Tile> {
    if legacy_vintage(s) || super::smooth_bar::active(s) || super::control_bar::active(s) {
        return None;
    }
    let tile = Tile::from_visibility_key(key)?;
    if tile == Tile::Logo && s.fl_aero && s.bar.layout == crate::toolbar::Layout::single_row() {
        // The factory Aero layout can show its fixed logo when space permits.
        return None;
    }
    if tile == Tile::Panel(Panel::Hint) && s.bar.floating_hint.is_some() {
        return None;
    }
    if key == crate::toolbar::TAPPER_VISIBILITY
        && !s.bar.layout.has(Panel::Tools)
        && s.bar.layout.has(Panel::Transport)
        && crate::toolbar::transport_tapper_available()
    {
        return None;
    }
    Some(tile)
}

pub(crate) fn visibility_checked(s: &State, key: &str) -> bool {
    let tile = visibility_tile(s, key);
    shown(key) && tile.is_none_or(|tile| {
        let enabled = match tile {
            Tile::Panel(Panel::Hint) => s.toolbar.hint_bar,
            Tile::Panel(Panel::Cpu) => crate::settings_file::flag("toolbar_cpu_visible", true),
            Tile::Panel(panel) if panel.separator() => s.toolbar.separators,
            _ => true,
        };
        enabled && tile.is_placed(&s.bar.layout)
    })
}

/// Whether the hint stands at the band's right end, before the window controls and outside the panels: where the default
/// layout has it. A hint moved elsewhere is a panel like the others.
fn hint_pinned(s: &State) -> bool {
    !s.vintage_2005 && !s.graphite && !s.bar.editing && inline_hint(s)
        && s.bar.layout.rows.first().is_some_and(|row| row.last() == Some(&Panel::Hint))
}

pub(crate) fn visible_layout(s:&State)->crate::toolbar::Layout {
    let mut layout = if legacy_vintage(s) {
        use Panel::*;
        crate::toolbar::Layout { rows: vec![
            vec![Caption, Hint, Recording, Volume, Pitch, Snap, Windows],
            vec![Menu, Transport, Time, Pattern, Utilities],
        ], logo: false }
    } else if s.fl_aero && !s.bar.editing && s.bar.layout == crate::toolbar::Layout::single_row() {
        // The Aero ribbon's own order; it folds into two rows below.
        crate::toolbar::Layout::uncentred()
    } else { s.bar.layout.clone() };
    if legacy_vintage(s) && crate::input_bindings::has_pinned() { layout.rows[1].push(Panel::CustomActions); }
    if s.graphite && !s.bar.editing && inline_hint(s) && !layout.has(Panel::Hint) {
        if let Some(row) = layout.rows.last_mut() {
            row.push(Panel::Hint);
        }
    }
    if !s.bar.editing {
        layout.logo &= shown("visible_logo");
        for row in &mut layout.rows {
            row.retain(|panel| match panel {
                Panel::Caption => s.vintage_2005,
                Panel::CustomActions => shown("visible_custom-actions") && crate::input_bindings::has_pinned(),
                Panel::Hint => inline_hint(s) && !hint_pinned(s),
                Panel::ProjectHint => shown(crate::toolbar::PROJECT_HINT_VISIBILITY),
                Panel::MidiActivity => shown(crate::toolbar::MIDI_ACTIVITY_VISIBILITY),
                Panel::Cpu => !legacy_vintage(s) && shown("visible_cpu") && crate::settings_file::flag("toolbar_cpu_visible",true),
                Panel::Ai => !legacy_vintage(s) && (s.ai.enabled || !s.ai.client.is_empty() || shown("visible_ai")),
                Panel::Update => !legacy_vintage(s) && shown("visible_update"),
                Panel::Feedback => !legacy_vintage(s) && shown("visible_feedback"),
                Panel::Menu | Panel::Transport | Panel::Space | Panel::Flex => true,
                panel if panel.separator() => s.toolbar.separators && shown(crate::toolbar::SEPARATORS_VISIBILITY),
                Panel::Windows => crate::notation::shortcut_shown() || WINDOW_BUTTONS[..5].iter().any(|key| shown(key)),
                Panel::Tools => crate::toolbar::window_buttons(crate::toolbar::TOOL_SHORTCUTS, false).next().is_some(),
                panel => shown(&format!("visible_{}", panel.key())),
            });
        }
        if s.graphite { layout.rows.retain(|row| !row.is_empty()); }
    }
    if s.fl_aero && !s.bar.editing && s.bar.layout == crate::toolbar::Layout::single_row() {
        // Keep custom layouts intact. The factory layout can fold its second
        // row only if there is space for the disclosure on the first.
        let (mut primary,secondary): (Vec<_>,Vec<_>) = layout.rows.into_iter().flatten().partition(|panel|
            matches!(panel, Panel::Menu | Panel::Transport | Panel::Time | Panel::Cpu | Panel::Windows));
        // The clock and live scope read together, before the window shortcuts.
        if let (Some(cpu),Some(windows)) = (
            primary.iter().position(|p| *p==Panel::Cpu),
            primary.iter().position(|p| *p==Panel::Windows),
        ) && cpu>windows { primary.swap(cpu,windows); }
        layout.rows=vec![primary];
        if !secondary.is_empty() { layout.rows.push(secondary); }
    }
    layout
}

pub(super) fn display_layout(s: &State) -> &crate::toolbar::Layout {
    s.toolbar_display_layout.as_ref().unwrap_or(&s.bar.layout)
}

pub(crate) fn refresh_layout(s: &mut State) {
    s.aero_toolbar_foldable=false;
    if super::control_bar::active(s) {
        s.toolbar_required_width = super::control_bar::NEEDS;
        s.toolbar_display_layout = None;
        return;
    }
    if super::smooth_bar::active(s) {
        s.toolbar_required_width = 760.;
        s.toolbar_display_layout = None;
        return;
    }
    s.bar.spacing = spacing(s);
    s.toolbar_actions.hint = if hint_pinned(s) { Panel::Hint.width() + 6.0 } else { 0.0 };
    let mut layout = visible_layout(s);
    let actions = s.toolbar_actions.width(s.vintage_2005);
    s.toolbar_required_width = crate::toolbar::natural_width(&layout, s.bar.editing, s.bar.spacing) + actions + 1.0;
    let width = s.screen.0 / super::band_k(s);
    if s.fl_aero && !s.bar.editing && s.bar.layout == crate::toolbar::Layout::single_row()
        && layout.rows.len()==2 && shown(AERO_FOLD) {
        let minimum=layout.rows[0].iter().map(|p|p.slot(Spacing::Tight,false,false,false).0).sum::<f32>();
        if width-actions>=minimum+DISCLOSURE {
            s.aero_toolbar_foldable=true;
            if !crate::settings_file::flag(AERO_EXPANDED,false) {layout.rows.truncate(1);}
        }
    }
    // The factory ribbon grows on wide displays. Wrap secondary panels at
    // the same scale used to paint them and map pointer coordinates.
    let width = s.screen.0 / super::band_k(s);
    let balance_console = !s.studio
        && !s.fl_aero
        && !s.vintage_2005
        && !s.ml_smooth
        && !s.graphite
        && !s.bar.editing
        && s.bar.layout == crate::toolbar::Layout::single_row();
    s.toolbar_display_layout = Some(if s.bar.editing || super::vintage_toolbar::active(s, width) {
        layout
    } else {
        wrap(layout, width, actions, s.bar.spacing, balance_console)
    });
}

/// Wrap whole panels after reaching the scale floor. Only the first row shares
/// space with the fixed actions and window controls.
fn wrap(
    mut layout: crate::toolbar::Layout,
    width: f32,
    actions: f32,
    spacing: Spacing,
    balance_console: bool,
) -> crate::toolbar::Layout {
    let has_modes = layout.has(Panel::Modes);
    let has_tools = layout.has(Panel::Tools);
    let slot = |panel: Panel| panel.slot(spacing, false, has_modes, has_tools).0;
    let mut rows = Vec::new();
    for original in layout.rows {
        let mut row: Vec<Panel> = Vec::new();
        let mut used = 0.0;
        for panel in original {
            let available = if rows.is_empty() { width - actions } else { width };
            let w = slot(panel);
            if used + w > available && (!row.is_empty() || rows.is_empty()) {
                // A row breaks where a flexible space already parts it, so its groups stay whole.
                let tail = match row.iter().rposition(|p| *p == Panel::Flex) {
                    Some(at) if at > 0 => {
                        let tail = row.split_off(at + 1);
                        if row.iter().filter(|p| **p == Panel::Flex).count() == 1 { row.pop(); }
                        tail
                    }
                    _ => Vec::new(),
                };
                rows.push(std::mem::replace(&mut row, tail));
                used = row.iter().map(|&p| slot(p)).sum();
            }
            used += w;
            row.push(panel);
        }
        rows.push(row);
    }
    // Keep small trailing action icons on row 0 whenever room remains, and anchor CPU/Memory
    // cleanly at the right edge of a wrapped second row instead of leaving the right half blank.
    if balance_console && rows.len() == 2 {
        let mut used0: f32 = rows[0].iter().map(|&p| slot(p)).sum();
        let avail0 = width - actions;
        let r1 = std::mem::take(&mut rows[1]);
        let mut keep1 = Vec::with_capacity(r1.len());
        for panel in r1 {
            let w = slot(panel);
            if matches!(panel, Panel::Ai | Panel::Update | Panel::Feedback) && used0 + w <= avail0 {
                rows[0].push(panel);
                used0 += w;
            } else {
                keep1.push(panel);
            }
        }
        rows[1] = keep1;
        if let Some(cpu_pos) = rows[1].iter().position(|&p| p == Panel::Cpu)
            && !rows[1].contains(&Panel::Flex)
        {
            rows[1].insert(cpu_pos, Panel::Flex);
        }
        rows.retain(|r| !r.is_empty());
    }
    layout.rows = rows;
    layout
}

const SCOPE_SAVING: f32 = 96.;

fn compact_scope(s: &State) -> bool {
    // At narrow widths the second row cannot fold, but the menu still needs
    // the same room. Only reclaim space from a monitor on the menu's own row.
    s.fl_aero && !s.bar.editing && s.toolbar_actions.combined()
        && s.bar.layout == crate::toolbar::Layout::single_row()
        && display_layout(s).rows.first().is_some_and(|row| row.contains(&Panel::Menu) && row.contains(&Panel::Cpu))
}

pub(super) fn placements(s: &State, width: f32) -> Vec<Placed> {
    let available=(width-s.toolbar_actions.width(s.vintage_2005)).max(0.);
    let mut placed=place(display_layout(s),available,s.bar.editing,spacing(s));
    if compact_scope(s) {
        let mut shift=0.;
        for p in placed.iter_mut().filter(|p| p.row==0) {
            p.x-=shift;
            if p.panel==Panel::Cpu { p.w-=SCOPE_SAVING; shift=SCOPE_SAVING; }
        }
    }
    if s.fl_aero && !s.bar.editing && s.bar.layout == crate::toolbar::Layout::single_row()
        && placed.first().is_some_and(|p|p.row==0 && p.panel==Panel::Menu)
    {
        let end=placed.iter().filter(|p|p.row==0).map(|p|p.x+p.w).fold(0.,f32::max);
        let usable=available-if s.aero_toolbar_foldable {DISCLOSURE} else {0.};
        // The labels can use spare row space even when the logo does not fit.
        // Keep the existing thresholds for the logo and appearance selector.
        let logo = if shown("visible_logo") && end + 158. <= usable { 158. } else { 0. };
        let spare = usable - end - logo;
        let chip = if logo > 0. && spare >= 117. { 117. } else { 0. };
        let extra = (spare - chip).clamp(0., 126.).floor();
        for p in placed.iter_mut().filter(|p| p.row == 0) {
            p.x += logo;
            if p.panel == Panel::Menu { p.w += extra; } else { p.x += extra; }
        }
    }
    if s.toolbar_actions.hint > 0.0 {
        // The window controls start 104 px from the right end.
        placed.push(Placed { panel: Panel::Hint, row: 0, idx: 0,
            x: width - 124.0 - Panel::Hint.width(), w: Panel::Hint.width(), offset: 0.0 });
    }
    placed
}

pub(super) fn menu_extra(s:&State)->f32 {
    if !s.fl_aero || s.bar.editing {return 0.;}
    placements(s,s.screen.0/super::band_k(s)).into_iter()
        .find(|p|p.panel==Panel::Menu)
        .map_or(0.,|p|(p.w-Panel::Menu.slot(Spacing::Tight,false,false,false).0).max(0.))
}

/// Measured once so the fit calculation and the painted buttons reserve identical space.
#[derive(Clone, Copy, Default)]
pub struct ActionSizes {
    ai: f32,
    update: f32,
    tesla: f32,
    pub(super) star: f32,
    pub(super) support: f32,
    feedback: f32,
    cpu: f32,
    scope: f32,
    /// The pinned hint's (`hint_pinned`), set with the layout.
    hint: f32,
}

impl ActionSizes {
    pub fn measure(ai_active: bool, vintage: bool) -> Self {
        Self {
            ai: if ai_active || shown("visible_ai") { 119.0 } else { 0.0 },
            update: if vintage && shown("visible_update") { 120.0 } else { 0.0 },
            tesla: if shown("visible_tesla") && crate::settings_file::flag("toolbar_tesla", false) { 30.0 } else { 0.0 },
            star: if !shown("visible_star") { 0.0 } else if vintage { 104.0 } else { 33.0 },
            support: if !shown("visible_support") { 0.0 } else if vintage { 60.0 } else { 33.0 },
            feedback: if vintage && shown("visible_feedback") { 84.0 } else { 0.0 },
            hint: 0.0,
            scope: if vintage && shown("visible_vintage_scope") { 145.0 } else { 0.0 },
            cpu: if vintage {
                if shown("visible_vintage_cpu") { 107.0 } else { 0.0 }
            } else if !shown("visible_cpu") || !crate::settings_file::flag("toolbar_cpu_visible", true) { 0.0 }
                 else if crate::settings_file::flag("toolbar_cpu_combined",true) { 245. }
                 else if crate::settings_file::flag("toolbar_cpu_classic",false) { crate::app::CPU_RECT.w+6.0 }
                 else { 54.0 },
        }
    }

    pub fn meters_width(self) -> f32 { self.cpu + self.scope }
    pub fn combined(self)->bool{self.cpu==245.}
    pub fn width(self, vintage: bool) -> f32 {
        let fixed_actions = vintage && !crate::settings_file::flag("toolbar_vintage_custom_layout",false);
        self.tesla + self.scope + self.hint + self.star + self.support + 38.0 + if fixed_actions { self.ai + self.cpu + self.update + self.feedback } else if vintage { 0. } else { 104.0 }
    }
}

/// The band in its own px, `width` of them wide (`views::paint` scales it by Toolbars scaling). In each row the panels
/// that would end past `room` are left out, from the first one that does not fit.
pub fn paint(ui: &mut Ui, s: &State, f: &FrameInfo, width: f32) {
    if super::control_bar::active(s) { return super::control_bar::paint(ui, s, f, width); }
    if super::smooth_bar::active(s) { return super::smooth_bar::paint(ui, s, f, width); }
    let t = ui.t;
    let lemon = super::lemon(ui);
    let studio = lemon && !s.vintage_2005;
    let editing = s.bar.editing;
    let l = display_layout(s);
    let action_font = if s.vintage_2005 {Font::vintage(11)}else{Font::new(12)};
    let sizes = s.toolbar_actions;
    let window_w = 104.0;
    let mini_cpu_w = sizes.cpu;
    let show_cpu = legacy_vintage(s) && mini_cpu_w > 0.0;
    let native_vintage = super::vintage_toolbar::active(s, width);
    let actions_w = sizes.width(s.vintage_2005) - if native_vintage { sizes.meters_width() } else { 0.0 };
    let content_width = (width - actions_w).max(100.0);
    s.toolbar_content_width.set(content_width);
    let fit = if editing { room(content_width, crate::toolbar::natural_width(l, true, spacing(s))) } else { f32::INFINITY };
    let (rows, h) = (l.rows.len(), l.height());
    // Separator lines: off from the Toolbars menu (spec: ui/toolbar-menu.md §2).
    let seps = s.toolbar.separators;
    // Bands.
    if native_vintage {
        ui.c.fill_rect(Rect::new(0.0, 0.0, width, h), t.toolbar);
        for y in [0.0, 40.0] {
            crate::vintage_skin::draw(ui.c, "RecordRail", 0, Rect::new(0.0, y, width, 40.0));
        }
    } else if s.fl_aero {
        ui.c.push_clip(Rect::new(0.,0.,width,h));
        crate::wallpaper::aero(ui);
        ui.c.pop_clip();
        os_ui::aero::panel(ui.c,Rect::new(0.,0.,width,h),os_ui::aero::SKY.with_alpha(197),11.);
        // Catch the light at the bottom rim without covering the controls.
        ui.c.fill_rect_gradient(Rect::new(8.,h-6.,(width-16.).max(0.),5.),
            os_ui::aero::WHITE.with_alpha(0),os_ui::aero::WHITE.with_alpha(148),2.);
    } else if lemon || s.graphite {
        // Lemon (spec: ui/lemon-design.md §4): flat bands, short rounded separators.
        ui.c.fill_rect(Rect::new(0.0, 0.0, width, h), t.toolbar);
        for r in (1..rows).filter(|_| seps) {
            ui.c.fill_rect(Rect::new(0.0, ROW_H * r as f32, width, 1.0), t.toolbar_line);
        }
    } else {
        for r in 0..rows {
            let (top, bottom) = l.row_span(r);
            let (a, b) = if r == 0 { (0.025, -0.015) } else { (0.02, -0.02) };
            ui.c.fill_rect_gradient(Rect::new(0.0, top, width, bottom - top), t.toolbar.shade(a), t.toolbar.shade(b), 0.0);
            if t.style.vintage_2005 {
                ui.c.fill_rect(Rect::new(0.0, top, width, 1.0), t.toolbar_edge);
                ui.c.fill_rect(Rect::new(0.0, bottom - 1.0, width, 1.0), t.toolbar_line);
            }
            if r > 0 {
                let line = if seps { t.toolbar_line } else { t.toolbar.shade(-0.015) };
                ui.c.fill_rect(Rect::new(0.0, ROW_H * r as f32, width, 1.0), line);
            }
        }
    }
    ui.c.fill_rect(Rect::new(0.0, h, width, 2.0), t.toolbar_line);
    // Empty toolbar areas drag the window (registered first, so controls win).
    ui.hit(Rect::new(0.0, 0.0, width, h), Action::DragWindow, "");

    let placed = placements(s, width);
    if s.fl_aero && s.aero_toolbar_foldable {
        let end=placed.iter().filter(|p|p.row==0).map(|p|p.x+p.w).fold(0.,f32::max);
        let b=Rect::new(end+4.,5.,34.,30.);
        let open=crate::settings_file::flag(AERO_EXPANDED,false);
        let hover=ui.hit(b,Action::AeroToolbar,if open{"Collapse the second toolbar row"}else{"Show pattern, recording, snap and other toolbar controls"});
        os_ui::aero::button(ui.c,b,os_ui::kit::State::hover(hover).with_on(open));
        for offset in [-3.,3.] {
            let y=b.cy()+offset;
            let dy=if open {-2.}else{2.};
            ui.c.polyline(&[(b.cx()-6.,y-dy),(b.cx(),y+dy),(b.cx()+6.,y-dy)],2.,t.text);
        }
    }
    if s.fl_aero && !editing && shown("visible_logo") {
        let lead = placed.first().is_some_and(|p|p.row==0 && p.x>=158.);
        if lead {
            let mark=Rect::new(4.,2.,150.,36.);
            ui.hit(mark,Action::MenuItem(menus::HELP_MENU,menus::HELP_ABOUT),"About AQUILA");
            icons::logo(ui.c,23.,20.,17.,t.text);
            ui.c.text_center(Font::new(19).bold(),Rect::new(43.,0.,110.,40.),t.text,"AQUILA");
        }
        let row=0;
        let end=placed.iter().filter(|p|p.row==row).map(|p|p.x+p.w).fold(0.,f32::max);
        if lead && content_width-end>=117.+(if s.aero_toolbar_foldable {DISCLOSURE}else{0.}) {
            let chip=Rect::new(content_width-114.,5.,109.,30.);
            os_ui::aero::glass(ui.c,chip,os_ui::aero::ICE,14.);
            aero::globe(ui.c,chip.x+16.,chip.cy());
            ui.c.text_center(Font::new(14).bold(),Rect::new(chip.x+30.,chip.y,63.,chip.h),t.text,"ML Aero");
            icons::draw(ui.c, Icon::ArrowDown, Rect::new(chip.right()-18.,chip.cy()-6.,12.,12.),t.text);
            ui.hit(chip,Action::Settings(super::settings::SAct::Button(super::settings::OPEN_APPEARANCE)),"Open Appearance");
        }
    }
    if native_vintage {
        super::vintage_toolbar::paint(ui,s,f);
    } else {
    for row in 0..rows {
        for p in placed.iter().filter(|p| p.row == row) {
            let a = p.at();
            let shows = if p.panel==Panel::Hint {p.x+64.<=fit} else if p.panel.repeats() { p.x + p.w <= fit } else { a.x(p.panel.first_end()) <= fit };
            if !shows {
                break;
            }
            if p.panel.separator() {
                let compact = crate::clean_preview::design(s).is_some();
                separator(ui, p.rect(l), lemon, compact);
            }
            // Group lines (2 px gaps measured in row 1 and row 2), each at the left edge of the panel it comes with,
            // shown with that panel; none at a row's start or next to a separator of the layout's.
            let grouped = p.idx > 0 && !l.rows[row][p.idx - 1].separator();
            if (seps || t.style.vintage_2005) && !s.graphite && grouped && p.panel.group_line() {
                group_line(ui, p.x, p.row, lemon);
            }
            if s.vintage_2005 && !p.panel.repeats() {
                let (top,bottom)=l.row_span(row);
                crate::vintage::metal(ui.c,Rect::new(p.x+2.,top+2.,p.w-4.,bottom-top-4.),t.toolbar);
            }
            let mark = ui.mark();
            let all = panel(ui, &Ctx { s, f, a, fit, preview: false }, p.panel);
            if editing {
                ui.forget(mark);
                item_frame(ui, l, p);
            }
            if !all {
                break;
            }
        }
    }
    }
    // Without separators row 1's contents move 1 px down and row 2's 1 px up, over the row line (§2). The pixels are
    // moved after painting; the band is always repainted whole then (`App::take_damage`).
    if !seps && rows == 2 && !s.vintage_2005 {
        let d = ui.c.scale.round().max(1.0) as i32;
        ui.c.shift(Rect::new(0.0, 0.0, width, 42.0), 0, d, &[]);
        ui.c.shift(Rect::new(0.0, 41.0, width, 40.0), 0, -d, &[]);
    }
    if editing {
        grips(ui, s);
    }

    {
        let cr=Rect::new(width-actions_w+2.,8.,48.,24.);
        if native_vintage {
            // The original upper shelf already owns the vintage meters.
        } else if legacy_vintage(s) {
            let mut x = cr.x;
            if show_cpu {
                super::vintage_toolbar::cpu(ui, s, x, 0.0);
                x += mini_cpu_w;
            }
            if sizes.scope > 0.0 {
                super::vintage_toolbar::scope(ui, s, x, 0.0);
            }
        } else if legacy_vintage(s) && sizes.combined() {live_monitor(ui,s,Rect::new(cr.x,3.,mini_cpu_w-6.,34.));}
        else if legacy_vintage(s) && mini_cpu_w > 54.0 {
            let a=At{dx:cr.x-crate::app::CPU_RECT.x,dy:0.};
            classic_cpu(ui,s,a);
        } else if show_cpu {ui.c.fill_rrect(cr,3.,t.sunken);
        ui.hit(cr,Action::CpuPanel,s.cpu.hint());
        let load=s.cpu.now.load;
        let ink=if load>=100{t.meter_clip}else if load>=75{t.meter_high}else{t.text_dim};
        ui.c.text_center(Font::new(10),Rect::new(cr.x,cr.y+2.,cr.w,15.),ink,&format!("CPU {}%",load.min(999)));
        ui.c.fill_rect(Rect::new(cr.x+4.,cr.bottom()-5.,40.,2.),t.toolbar_line);
        ui.c.fill_rect(Rect::new(cr.x+4.,cr.bottom()-5.,40.*(load as f32/100.).min(1.),2.),ink);
        }
        if s.vintage_2005 && !legacy_vintage(s) && sizes.scope > 0. {
            super::vintage_toolbar::scope(ui,s,cr.x,0.);
        }
        let mut x = cr.x + if native_vintage { 0.0 } else if legacy_vintage(s) { sizes.meters_width() } else { sizes.scope };
        if legacy_vintage(s) && sizes.ai > 0.0 {
            let ai = Rect::new(x, 8.0, sizes.ai - 6.0, 24.0);
            let hover = ui.hit(ai, Action::Ai, if !s.ai.enabled && crate::voice_assistant::available() {
                "AI assistant"
            } else if !s.ai.enabled {"AI control is off — connect an assistant"} else if s.ai.client.is_empty() {"AI control enabled — waiting for an approved assistant"} else {"AI assistant connected — manage or disconnect"});
            let face = if hover { t.button_hi } else { t.sunken };
            if studio { studio_tile(ui, ai, face); } else { ui.c.fill_rrect(ai, 3.0, face); }
            let chip = Rect::new(ai.x + 6.0, ai.y + 7.0, 10.0, 10.0);
            let ink = if s.ai.enabled { t.accent } else { t.text_dim };
            ui.c.stroke_rrect(chip, 2.0, 1.0, ink);
            for d in [2.0, 5.0, 8.0] {
                ui.c.line(chip.x - 2.0, chip.y + d, chip.x, chip.y + d, 1.0, ink);
                ui.c.line(chip.right(), chip.y + d, chip.right() + 2.0, chip.y + d, 1.0, ink);
            }
            ui.c.text_clip(action_font, ai.x + 22.0, ai.y + 5.0, ai.w - 26.0, t.text, "AI assistant");
            if !s.ai.client.is_empty() {
                ui.c.fill_circle(ai.right() - 3.0, ai.y + 3.0, 2.0, t.accent);
            }
            x += sizes.ai;
        }
        if sizes.tesla > 0.0 {
            let b = Rect::new(x, 8.0, sizes.tesla - 6.0, 24.0);
            ui.hit(b, Action::Util(crate::app::Util::AudioEditor), "Open Tesla audio editor");
            if studio { studio_tile(ui, b, t.sunken); } else { ui.c.fill_rrect(b, 3.0, t.sunken); }
            draw_toolbar_icon(ui, Icon::Wave, b.inset(4.0), t.accent);
            x += sizes.tesla;
        }
        if legacy_vintage(s) && sizes.update > 0.0 {
            let r = Rect::new(x, 8.0, sizes.update - 6.0, 24.0);
            update_button(ui, r);
            x += sizes.update;
        }
        if sizes.star > 0.0 {
            if s.vintage_2005 {
                let r = Rect::new(x, 8.0, sizes.star - 6.0, 24.0);
                ui.hit(r, Action::Star, STAR_HINT);
                ui.c.fill_rrect(r, 3.0, t.sunken);
                ui.c.text_clip(action_font, r.x + 6.0, r.y + 5.0, r.w - 12.0, t.text, STAR_HINT);
            } else {
                quiet_button(ui, Rect::new(x, 4.0, 30.0, 33.0), &os_ui::tabler::STAR, None, Action::Star, STAR_HINT.into());
            }
            x += sizes.star;
        }
        if sizes.support > 0.0 {
            if s.vintage_2005 {
                let r = Rect::new(x, 8.0, sizes.support - 6.0, 24.0);
                ui.hit(r, Action::Support, SUPPORT_HINT);
                ui.c.fill_rrect(r, 3.0, t.sunken);
                ui.c.text_clip(action_font, r.x + 6.0, r.y + 5.0, r.w - 12.0, t.text, "Support");
            } else {
                quiet_button(ui, Rect::new(x, 4.0, 30.0, 33.0), &super::glyphs::HEART, None, Action::Support, SUPPORT_HINT.into());
            }
            x += sizes.support;
        }
        if legacy_vintage(s) && sizes.feedback > 0.0 {
            let r = Rect::new(x, 8.0, sizes.feedback - 6.0, 24.0);
            ui.hit(r, Action::ReportBug, "Report a bug on GitHub");
            ui.c.fill_rrect(r, 3.0, t.accent);
            ui.c.text_center(Font::new(11), r, t.sunken, "Report a bug");
        }
    }
    if !s.vintage_2005 {
        // Window controls remain at the far right, outside the customizable panels.
        if !s.graphite {
            ui.c.fill_rect(Rect::new(width-window_w-17.,11.,1.,18.),t.toolbar_line);
        }
        for (offset, icon, action, hint) in [
            (0., Icon::Minimize, Action::Minimize, "Minimize"),
            (32., Icon::Restore, Action::Maximize, "Restore / maximize"),
            (64., Icon::Close, Action::Close, "Exit AQUILA"),
        ] {
            let r=Rect::new(width-window_w+offset,8.,30.,24.);
            let hover=ui.hit(r,action,hint);
            if studio {
                if hover || !s.toolbar.flat {
                    studio_tile(ui, r, if hover { t.button_hi } else { t.toolbar.mix(t.button, 0.45) });
                }
            } else {
                super::button_face(ui,r,if hover {super::Look::Hover}else{super::Look::Off});
            }
            draw_toolbar_icon(ui,icon,r.inset(6.),t.glyph);
        }
    }
    // Panels left out (spec: ui/ui-scaling.md §1 "Toolbars scaling"): the ▶ arrow at the band's right end, in the logo's
    // place. Open View so hidden window buttons remain accessible.
    let mid = (h / 2.0).floor();
    if fit.is_finite() {
        let r = Rect::new(content_width - MORE_W, 0.0, MORE_W, h);
        ui.hit(r, Action::MenuSub(menus::VIEW,11), "Toolbar options · some controls are hidden at this width");
        ui.c.text_center(Font::new(14),r,t.glyph,"…");
        return;
    }
    if !l.logo {
        return;
    }
    // The last placement is the pinned hint when present. Its width is
    // already reserved with the fixed actions, outside the logo's lane.
    let panel_count = placed.len() - usize::from(sizes.hint > 0.0);
    let end = placed[..panel_count].iter().map(|p| p.x + p.w).fold(0.0, f32::max);
    let radius = 26.0 * h / 81.0;
    let left = radius.max(35.0);
    let right = radius.max(43.0);
    let limit = width - actions_w;
    let lx = limit - right - 2.0;
    if lx - left < end + 2.0 {
        return;
    }
    let r = Rect::new(lx - left, 0.0, left + right, h - 1.0);
    if editing {
        ui.hit(r, Action::Bar(BarHit::Logo), "Logo - drag onto the palette to take it off");
        frame(ui, r.inset(2.0));
    } else {
        ui.hit(r, Action::MenuItem(menus::HELP_MENU, menus::HELP_ABOUT), "About AQUILA");
    }
    icons::logo(ui.c, lx, mid, radius, if lemon { t.toolbar_edge } else { t.toolbar_line });
}

/// A group line at band x `x` of row `row`.
fn group_line(ui: &mut Ui, x: f32, row: usize, lemon: bool) {
    let t = ui.t;
    let top = ROW_H * row as f32;
    if lemon {
        ui.c.fill_rrect(Rect::new(x, top + 9.0, 2.0, 23.0), 1.0, t.toolbar_line);
        return;
    }
    let (y, h) = if row == 0 { (2.0, 37.0) } else { (top + 3.0, 35.0) };
    ui.c.fill_rect(Rect::new(x, y, 1.0, h), t.toolbar_line);
    ui.c.fill_rect(Rect::new(x + 1.0, y, 1.0, h), t.toolbar_edge.with_alpha(110));
}

/// Center the existing separator artwork in both sizes of separator slot.
fn separator(ui: &mut Ui, slot: Rect, lemon: bool, compact: bool) {
    let t = ui.t;
    let cy = slot.cy();
    if compact {
        let w = 1.0 / ui.c.scale;
        ui.c.fill_cell(Rect::new(slot.cx() - w / 2.0, cy - 12.5, w, 25.0), t.toolbar_line);
    } else if lemon {
        ui.c.fill_rrect(Rect::new(slot.cx() - 1.0, cy - 11.5, 2.0, 23.0), 1.0, t.toolbar_line);
    } else {
        let x = slot.cx() - 1.0;
        ui.c.fill_rect(Rect::new(x, cy - 18.0, 1.0, 36.0), t.toolbar_line);
        ui.c.fill_rect(Rect::new(x + 1.0, cy - 18.0, 1.0, 36.0), t.toolbar_edge.with_alpha(110));
    }
}

/// Paints panel `p`; false when one of its buttons did not fit (its row ends there).
fn panel(ui: &mut Ui, c: &Ctx, p: Panel) -> bool {
    match p {
        Panel::CustomActions => return crate::input_bindings::toolbar(ui,c.a.r(Rect::new(1440.,6.,144.,29.)),c.fit),
        Panel::Caption => { if c.preview || c.s.vintage_2005 { caption(ui, c); } },
        Panel::Hint => hint_panel(ui, c),
        Panel::ProjectHint => project_hint_panel(ui, c),
        Panel::Transport => transport(ui, c),
        Panel::Recording => return recording(ui, c),
        Panel::Time => time(ui, c),
        Panel::Monitor => monitor(ui, c),
        Panel::Cpu | Panel::Ai | Panel::Update | Panel::Feedback => action_panel(ui,c,p),
        Panel::Utilities => return utilities(ui, c),
        Panel::Menu => menu_bar(ui, c),
        Panel::Volume => volume(ui, c),
        Panel::Pitch => pitch(ui, c),
        Panel::MidiActivity => midi_activity(ui, c),
        Panel::SongPos => song_pos(ui, c),
        Panel::Modes => return modes(ui, c),
        Panel::Snap => snap(ui, c),
        Panel::Pattern => pattern(ui, c),
        Panel::Windows => return window_buttons(ui, c, 0..5),
        Panel::Tools => return window_buttons(ui, c, crate::toolbar::TOOL_SHORTCUTS),
        Panel::Space | Panel::Flex | Panel::SeparatorSmall | Panel::SeparatorLarge => {}
    }
    true
}

/// These controls use the same placement, drag handles and saved layout as every other panel.
fn action_panel(ui: &mut Ui, c: &Ctx, p: Panel) {
    let (s,t) = (c.s,ui.t);
    let (_,x,_) = p.home();
    let r = c.a.r(Rect::new(x+3.,8.,p.width()-6.,24.));
    if p == Panel::Cpu {
        if crate::settings_file::flag("toolbar_cpu_combined",true) {
            let saving=if !c.preview && compact_scope(s) {SCOPE_SAVING} else {0.};
            live_monitor(ui,s,Rect::new(r.x,r.y-5.,r.w-saving,34.));
        } else if crate::settings_file::flag("toolbar_cpu_classic",false) {
            classic_cpu(ui,s,At{dx:r.x-crate::app::CPU_RECT.x,dy:c.a.dy});
        } else {
            if t.style.neon_3036 { studio_tile(ui, r, t.sunken); } else { ui.c.fill_rrect(r,3.,t.sunken); }
            ui.hit(r,Action::CpuPanel,s.cpu.hint());
            let load=s.cpu.now.load;
            let ink=if load>=100{t.meter_clip}else if load>=75{t.meter_high}else{t.text_dim};
            ui.c.text_center(Font::new(10),r,ink,&format!("CPU {}%",load.min(999)));
        }
        return;
    }
    let (action,icon,lamp,hint) = match p {
        Panel::Ai => (Action::Ai,&SPARKLES,s.ai.enabled.then_some(t.accent),if s.ai.enabled {"AI assistant: manage or disconnect"} else {"AI assistant: connect one"}.to_string()),
        Panel::Update => {
            use crate::updates::Phase;
            let (phase,hint)=crate::updates::display();
            let lamp=match phase {Phase::Available|Phase::Ready(_)=>Some(t.accent),Phase::Failed=>Some(t.meter_high),_=>None};
            (Action::Updates,&UPDATE,lamp,if hint.is_empty(){"Check for updates".into()}else{hint})
        },
        Panel::Feedback => (Action::ReportBug,&BUG,None,"Report a bug on GitHub".into()),
        _ => return,
    };
    quiet_button(ui,Rect::new(r.x-1.5,r.y-4.,30.,33.),icon,lamp,action,hint);
}

// The occasional commands' icons, on Tabler's 24-unit grid.
const SPARKLES: TablerIcon = TablerIcon { filled: false, d: "M 10 5 C 10.8 9.6 12.4 11.2 17 12 C 12.4 12.8 10.8 14.4 10 19 C 9.2 14.4 7.6 12.8 3 12 C 7.6 11.2 9.2 9.6 10 5 Z M 18.5 3 L 18.5 7 M 16.5 5 L 20.5 5 M 18.5 17 L 18.5 21 M 16.5 19 L 20.5 19" };
const UPDATE: TablerIcon = TablerIcon { filled: false, d: "M 20 11 C 19.4 6.9 16 4 12 4 C 8.7 4 5.8 6 4.6 9 M 4 4.5 L 4 9 L 8.5 9 M 4 13 C 4.6 17.1 8 20 12 20 C 15.3 20 18.2 18 19.4 15 M 20 19.5 L 20 15 L 15.5 15" };
const BUG: TablerIcon = TablerIcon { filled: false, d: "M 9 9 L 9 8 C 9 6.3 10.3 5 12 5 C 13.7 5 15 6.3 15 8 L 15 9 M 8 9 L 16 9 C 16.6 10 17 11.5 17 13 L 17 14 C 17 16.8 14.8 19 12 19 C 9.2 19 7 16.8 7 14 L 7 13 C 7 11.5 7.4 10 8 9 Z M 3 13 L 7 13 M 17 13 L 21 13 M 12 19 L 12 14 M 4 19 L 7.4 17 M 20 19 L 16.6 17 M 4 7 L 7.8 9.4 M 20 7 L 16.2 9.4" };

/// A command that is seldom needed: a dim icon that lights under the pointer, with a small lamp when it has news.
fn quiet_button(ui: &mut Ui, r: Rect, icon: &TablerIcon, lamp: Option<Color>, action: Action, hint: String) {
    let hover = ui.hit(r, action, hint);
    let t = ui.t;
    if hover && super::lemon(ui) {
        studio_tile(ui, r.inset(1.0), t.button_hi);
    } else if hover {
        super::button_face(ui, r, super::Look::Hover);
    }
    let place = Rect::new(r.cx() - 9.0, r.cy() - 9.0, 18.0, 18.0);
    ui.c.icon_stroke(icon, place, if hover { t.glyph } else { t.text_dim }, 1.7);
    if let Some(lamp) = lamp {
        ui.c.fill_circle(r.right() - 7.0, r.y + 8.0, 3.0, lamp);
    }
}

/// A Studio toolbar button that lights in its own signal colour; the other skins' button otherwise.
fn signal_button(ui: &mut Ui, r: Rect, icon: Icon, on: bool, signal: Color, action: Action, hint: &'static str) {
    if !super::lemon(ui) || !on {
        return tool_button(ui, r, icon, on, action, hint);
    }
    let hover = ui.hit(r, action, hint);
    let face = if hover { signal.shade(0.1) } else { signal };
    if ui.flat {
        icons::draw(ui.c, icon, Rect::new(r.x + 5.0, r.y + 6.5, 20.0, 20.0), face.shade(0.15));
        return;
    }
    os_ui::kit::lemon::raised_face(ui.c, r.inset(1.0), ui.t.style.radius, face);
    icons::draw(ui.c, icon, Rect::new(r.x + 5.0, r.y + 6.5, 20.0, 20.0), os_ui::kit::lemon::ink_on(face));
}

/// Shared by the toolbar layouts and Settings so the action follows the same download.
pub(super) fn update_button(ui: &mut Ui, r: Rect) {
    use crate::updates::Phase;
    let (phase, hint) = crate::updates::display();
    let hover = ui.hit(r, Action::Updates, if hint.is_empty() { "Check for updates".into() } else { hint });
    let t = ui.t;
    let active = matches!(phase, Phase::Available | Phase::Ready(_));
    let face = if active { t.accent } else if hover { t.button_hi } else { t.sunken };
    let ink = if active { t.sunken } else { t.text };
    if super::lemon(ui) { studio_tile(ui, r, face); } else { ui.c.fill_rrect(r, 3.0, face); }
    if r.w < 46. {
        let icon = match phase {
            Phase::Current => Icon::Tick,
            Phase::Failed => Icon::Info,
            Phase::Ready(_) => Icon::Restore,
            _ => Icon::Download,
        };
        icons::draw(ui.c, icon, Rect::new(r.cx() - 6., r.cy() - 7., 12., 13.), ink);
        if let Phase::Downloading(percent) = phase {
            let line = Rect::new(r.x + 3., r.bottom() - 3., r.w - 6., 2.);
            ui.c.fill_cell(line, t.toolbar_line);
            ui.c.fill_cell(Rect::new(line.x, line.y, line.w * f32::from(percent) / 100., line.h), t.accent);
        }
        return;
    }
    let (title, action) = match phase {
        Phase::Available => ("New update available", "Click to update"),
        Phase::Ready(_) => ("Ready to install", "Click to restart"),
        Phase::Failed => ("Update failed", "Details / retry"),
        Phase::Checking => ("Checking…", ""),
        Phase::Current => ("Up to date", ""),
        Phase::Idle | Phase::Development => ("Check for updates", ""),
        Phase::Downloading(percent) => {
            let track = Rect::new(r.x + 5.0, r.bottom() - 6.0, r.w - 10.0, 4.0);
            ui.c.fill_rect(track, t.toolbar_line);
            ui.c.fill_rect(Rect::new(track.x, track.y, track.w * f32::from(percent) / 100.0, track.h), t.accent);
            let label = if percent == 100 { "Verifying update…".into() } else { format!("Downloading {percent}%") };
            ui.c.text_center(Font::new(11), Rect::new(r.x, r.y, r.w, r.h - 6.0), ink, &label);
            return;
        }
    };
    if action.is_empty() {
        ui.c.text_center(Font::new(12), r, ink, title);
    } else {
        let half = r.h / 2.0;
        ui.c.text_center(Font::new(11), Rect::new(r.x, r.y, r.w, half), ink, title);
        ui.c.text_center(Font::new(11), Rect::new(r.x, r.y + half, r.w, half), ink, action);
    }
}

/// Caption buttons.
fn caption(ui: &mut Ui, c: &Ctx) {
    let (t, a) = (ui.t, c.a);
    for (x, icon, action, hint) in [
        (4.0, Icon::Minimize, Action::Minimize, "Minimize"),
        (24.0, Icon::Restore, Action::Maximize, "Restore / maximize"),
        (44.0, Icon::Close, Action::Close, "Exit AQUILA"),
    ] {
        let r = a.r(Rect::new(x, 11.0, 19.0, 19.0));
        let hov = ui.hit(r, action, hint);
        if c.s.vintage_2005 {
            let frame = match icon { Icon::Minimize => 0, Icon::Restore => 2, _ => 4 };
            if crate::vintage_skin::native(ui.c, "MinClose", frame + usize::from(hov), (r.cx()-7.0).round(), (r.cy()-7.5).round()) {
                continue;
            }
        }
        super::button_face(ui, r, if hov { super::Look::Hover } else { super::Look::Off });
        draw_toolbar_icon(ui, icon, r.inset(3.5), if hov { ui.t.tx(0xffffff) } else { t.glyph });
    }
}

pub(crate) fn inline_hint(s: &State) -> bool {
    s.toolbar.hint_bar && shown("visible_hint") && s.bar.floating_hint.is_none()
}

/// Keep the bar entirely below the toolbar and inside the workspace, even after
/// reopening on a smaller screen or with different display scaling.
pub(crate) fn clamp_hint(s: &State, mut r: Rect) -> Rect {
    let top = super::band_h(s) + 4.0;
    let avail_w = (s.screen.0 - 8.0).max(1.0);
    let avail_h = (s.screen.1 - top - 4.0).max(1.0);
    r.w = r.w.clamp(130.0_f32.min(avail_w), avail_w);
    r.h = r.h.clamp(34.0_f32.min(avail_h), avail_h);
    r.x = r.x.clamp(4.0, 4.0 + (avail_w - r.w));
    r.y = r.y.clamp(top, top + (avail_h - r.h));
    r
}

pub(crate) fn floating_hint_rect(s: &State) -> Option<Rect> {
    if !visible(s) || !s.toolbar.hint_bar || !shown("visible_hint") {
        return None;
    }
    s.bar.floating_hint.map(|r| clamp_hint(s, r))
}

pub(super) fn paint_floating_hint(ui: &mut Ui, s: &State, f: &FrameInfo, rect: Rect) {
    ui.hit(rect, Action::HintDrag(false), "Move hint bar");
    hint_content(ui, s, f, rect);
    let corner = Rect::new(rect.right() - 12.0, rect.bottom() - 12.0, 12.0, 12.0);
    if ui.hit(corner, Action::HintDrag(true), "Resize hint bar") {
        let (x, y) = (rect.right() - 4.0, rect.bottom() - 4.0);
        ui.c.line(x - 6.0, y, x, y - 6.0, 1.0, ui.t.text_dim);
    }
}

fn hint_panel(ui: &mut Ui, c: &Ctx) {
    let (a, s, f) = (c.a, c.s, c.f);
    let mut hp = a.span(72.0, 72.0+Panel::Hint.width()-7., 4.0, 36.0);
    hp.w=hp.w.min((c.fit-hp.x-2.).max(0.));
    ui.hit(hp, Action::DragWindow, "Hint bar");
    if s.vintage_2005 && hp.x < 150.0 && s.bar.hint_font_size() == 11 {
        let lamps = shown("visible_vintage_activity") && hp.w >= 100.0;
        let info = Rect::new(hp.x, hp.y, hp.w - if lamps { 29.0 } else { 0.0 }, hp.h);
        super::vintage_toolbar::compact_info(ui, s, f, info);
        if lamps {
            super::vintage_toolbar::activity(ui, s, f, hp.right() - 10.0, hp.y + 7.0, false);
        }
        return;
    }
    hint_content(ui, s, f, hp);
}

pub(super) const PROJECT_HINT_RECT: Rect =
    Rect::new(crate::toolbar::PROJECT_HINT_X + 4.0, 3.0, crate::toolbar::PROJECT_HINT_W - 7.0, 34.0);

fn project_hint_panel(ui: &mut Ui, c: &Ctx) {
    let mut bounds = c.a.r(PROJECT_HINT_RECT);
    bounds.w = bounds.w.min((c.fit - bounds.x - 2.0).max(0.0));
    ui.hit(bounds, Action::DragWindow, "Project hint bar");
    hint_background(ui, c.s, bounds);
    let name = c.s.project_name();
    let x = bounds.x + 7.0;
    let width = bounds.w - 14.0;
    scrolling_hint_line(ui, c.s, HintLine::ProjectName, Font::new(13).bold(),
        Rect::new(x, bounds.y + 2.0, width, 16.0), ui.t.text, name.as_deref().unwrap_or("Untitled"));
    scrolling_hint_line(ui, c.s, HintLine::ProjectHint, Font::new(12),
        Rect::new(x, bounds.y + 18.0, width, 15.0), ui.t.text_dim, &current_hint(c.s, c.f, ui.t.style.vintage_2005));
}

fn hint_scroll_allowed(s: &State) -> bool {
    !s.bar.editing && shown(crate::toolbar::HINT_SCROLL_VISIBILITY)
}

fn ellipsize(c: &mut os_ui::Canvas, font: Font, text: &str, max_w: f32, force: bool) -> String {
    let text = text.trim_end();
    if max_w <= 0.0 {
        return String::new();
    }
    if !force && c.text_width(font, text) <= max_w {
        return text.to_string();
    }
    let dot_w = c.text_width(font, "…");
    if dot_w > max_w {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0.0;
    for ch in text.chars() {
        let mut buf = [0u8; 4];
        let cw = c.text_width(font, ch.encode_utf8(&mut buf));
        if used + cw + dot_w > max_w {
            break;
        }
        out.push(ch);
        used += cw;
    }
    let trimmed = out.trim_end().len();
    out.truncate(trimmed);
    out.push('…');
    while out.chars().count() > 1 && c.text_width(font, &out) > max_w {
        out.pop();
        if out.pop().is_none() {
            return "…".to_string();
        }
        let trimmed = out.trim_end().len();
        out.truncate(trimmed);
        out.push('…');
    }
    out
}

pub(super) fn scrolling_hint_line(
    ui: &mut Ui, s: &State, line: HintLine, font: Font, area: Rect, ink: Color, text: &str,
) {
    if area.is_empty() {
        return;
    }
    let text = if text.contains(['\n', '\r']) {
        Cow::Owned(text.replace(['\n', '\r'], " "))
    } else {
        Cow::Borrowed(text)
    };
    let width = ui.c.text_width(font, &text);
    let studio = ui.t.style.studio();
    if !hint_scroll_allowed(s) || width <= area.w {
        if studio && width > area.w {
            let shown = ellipsize(ui.c, font, &text, area.w, false);
            ui.c.text_clip(font, area.x, area.y, area.w, ink, &shown);
        } else {
            ui.c.text_clip(font, area.x, area.y, area.w, ink, &text);
        }
        return;
    }

    let cycle = width.ceil() + 24.0;
    let offset = s.hint_scroll.borrow_mut()[line.index()]
        .paint(&text, cycle, std::time::Instant::now());
    ui.live(Live::HintScroll(line), area);
    if studio && offset == 0.0 {
        let shown = ellipsize(ui.c, font, &text, area.w, false);
        ui.c.text_clip(font, area.x, area.y, area.w, ink, &shown);
        return;
    }
    ui.c.push_clip(area);
    for x in [area.x - offset, area.x - offset + cycle] {
        if x < area.right() && x + width > area.x {
            ui.c.text(font, x, area.y, ink, &text);
        }
    }
    ui.c.pop_clip();
}

fn current_hint<'a>(s: &'a State, f: &'a FrameInfo, vintage: bool) -> std::borrow::Cow<'a, str> {
    use std::borrow::Cow;
    let base = if !f.hint.is_empty() {
        &f.hint
    } else {
        s.message.as_deref().unwrap_or(if vintage { "AQUILA  /  2005" } else { "" })
    };
    if s.memory.microphone_open() {
        if base.is_empty() {
            Cow::Borrowed(s.memory.mic_status.as_str())
        } else {
            Cow::Owned(format!("{} · {}", base, s.memory.mic_status))
        }
    } else {
        Cow::Borrowed(base)
    }
}

fn hint_background(ui: &mut Ui, s: &State, hp: Rect) {
    let t = ui.t;
    if super::lemon(ui) && !s.vintage_2005 {
        studio_tile(ui, hp, t.toolbar.mix(t.sunken, 0.52));
    } else {
        sunken(ui, hp, t.sunken);
    }
}

fn hint_content(ui: &mut Ui, s: &State, f: &FrameInfo, hp: Rect) {
    hint_background(ui, s, hp);
    let t = ui.t;
    let midi = !s.vintage_2005 && shown(crate::midi_play::HINT_ACTIVITY) && hp.w >= 70.0;
    let text_width = hp.w - if midi { 37.0 } else { 10.0 };
    if midi {
        let bounds = Rect::new(hp.right() - 27.0, hp.y + 2.0, 24.0, hp.h - 4.0);
        midi_light(ui, bounds, s.midi_activity.input());
    }
    let hint = current_hint(s, f, t.style.vintage_2005);
    let requested = s.bar.hint_font_size();
    let mut font=Font::new(u16::from(requested));
    if requested == 11 {
        for size in (9..=11).rev() {
            font=Font::new(size);
            if ui.c.line_height(font)*2.<=hp.h-4. {break;}
        }
    }
    let line_height=ui.c.line_height(font);
    ui.c.push_clip(hp.inset(2.));
    let chars:Vec<char>=hint.chars().collect();
    let max_lines = ((hp.h - 4.0) / line_height).floor().max(1.0) as usize;
    let lines = super::settings::wrap_limited(ui, font, &hint, text_width, max_lines.saturating_add(1));
    let overflow = lines.len() > max_lines;
    let scroll_tail = overflow && hint_scroll_allowed(s);
    let studio = t.style.studio();
    for (row, (start, n)) in lines.into_iter().take(max_lines).enumerate() {
        let area = Rect::new(hp.x + 5.0, hp.y + 2.0 + row as f32 * line_height, text_width, line_height);
        if scroll_tail && row + 1 == max_lines {
            let tail: String = chars[start..].iter().collect();
            scrolling_hint_line(ui, s, HintLine::Compact, font, area, t.text, &tail);
        } else {
            let line: String = chars[start..start + n].iter().collect();
            let last_overflow = overflow && row + 1 == max_lines;
            let shown = if studio && (last_overflow || ui.c.text_width(font, line.trim_end()) > area.w) {
                ellipsize(ui.c, font, &line, area.w, last_overflow)
            } else {
                line
            };
            ui.c.text_clip(font, area.x, area.y, area.w, t.text, &shown);
        }
    }
    ui.c.pop_clip();
}

/// Transport group: PAT / SONG, play, stop, record and the tempo (to the tempo box's right edge, x 572).
fn transport(ui: &mut Ui, c: &Ctx) {
    if c.s.vintage_2005 && !c.preview && !c.s.bar.editing && super::vintage_toolbar::transport_available() {
        super::vintage_toolbar::transport(ui, c.s, c.f, c.a.x(379.0), c.a.y(0.0));
        return;
    }
    if super::lemon(ui) && !c.s.vintage_2005 {
        studio_transport(ui, c);
        return;
    }
    let (t, s, f) = (ui.t, c.s, c.f);
    let lemon = super::lemon(ui);
    let tap = tap_key(s);
    // The Tap key is last in the skins that pad their panels, else between the keys and the tempo (`Panel::slot`).
    let split = tap && spacing(s) == Spacing::Whole;
    let a = if split { At { dx: c.a.dx - TRANSPORT_TAPPER_WIDTH, ..c.a } } else { c.a };
    let capsule = a.span(383.0, 483.0, 4.0, 36.0);
    if s.fl_aero {
        os_ui::aero::glass(ui.c, a.span(394., 449., 5., 35.), os_ui::aero::ICE, 14.);
        os_ui::aero::glass(ui.c, a.span(479., 516., 4., 36.), os_ui::aero::ICE, 8.);
    } else if s.graphite {
        studio_tile(ui, a.span(383., 418., 5., 35.), t.sunken);
    } else if t.style.vintage_2005 {
        os_ui::kit::sunken(ui.c, t, capsule, t.sunken_dark);
    } else if lemon {
        studio_tile(ui, capsule, t.toolbar.mix(t.sunken, 0.6));
        for x in [418.0, 449.0] {
            ui.c.fill_rect(a.r(Rect::new(x, 9.0, 1.0, 22.0)), t.toolbar_edge.with_alpha(110));
        }
    } else {
        ui.c.fill_rrect(capsule, 15.0, t.toolbar_line.shade(-0.2));
        ui.c.fill_rect_gradient(capsule.inset(1.0), t.sunken.shade(0.03), t.sunken.shade(-0.05), 14.0);
        ui.c.fill_rect(a.r(Rect::new(418.0, 6.0, 1.0, 29.0)), t.toolbar_line);
        ui.c.fill_rect(a.r(Rect::new(449.0, 6.0, 1.0, 29.0)), t.toolbar_line);
    }
    // The span endpoints are inclusive. Split Aero mode hits between rows 19 and 20.
    let (left, right) = if s.fl_aero { (479.,516.) } else { (384.,418.) };
    let pat = a.span(left, right, 5.0, if s.fl_aero { 19. } else { 20. });
    let song = a.span(left, right, 20.0, 35.0);
    let pat_hot = ui.hit(pat, Action::PatSong(false), "Pattern mode: play the current pattern");
    let song_hot = ui.hit(song, Action::PatSong(true), "Song mode: play the playlist");
    let mode_font = if s.vintage_2005 {
        Font::vintage(9)
    } else {
        (9..=12).rev().map(Font::new)
            .find(|&font| ui.c.text_width(font, "SONG") <= song.w - 4.0 && ui.c.line_height(font) <= song.h)
            .unwrap_or(Font::new(9))
    };
    let mode_font = if s.fl_aero { Font::new(10).bold() } else { mode_font };
    for (r, label, active, hot) in [(pat, "PAT", !s.song_mode, pat_hot), (song, "SONG", s.song_mode, song_hot)] {
        if t.style.vintage_2005 {
            os_ui::kit::styled_surface(ui.c, t, r.inset(1.0), 0.0, t.window_border,
                if active { t.on_top } else { t.button }, t.button,
                os_theme::appearance::Finish::Beveled);
        } else if s.fl_aero {
            aero::mode(ui.c,r.inset(0.6),active,hot);
        } else if active && s.graphite {
            ui.c.fill_cell(r.inset(2.), t.pill);
        } else if active && lemon {
            ui.c.fill_rrect(r.inset(1.5), 3.0, t.pill);
        } else if active {
            ui.c.push_clip(r);
            ui.c.fill_rrect(capsule.inset(1.0), 14.0, t.main());
            ui.c.pop_clip();
        }
        let mode_ink = if active && !t.style.vintage_2005 && !s.fl_aero && !s.graphite && !lemon {
            os_theme::design::ink_on(t.main())
        } else if active { t.pill_text } else { t.text_dim };
        ui.c.text_center(mode_font, r, mode_ink, label);
    }
    // Lit while playing, with a pause glyph (Play pauses); unlit with the play glyph when paused.
    let play_on = f.playing && !f.paused;
    let (play, stop) = if s.fl_aero {
        (a.span(383.,418.,2.,37.), a.span(419.,448.,5.,35.))
    } else {
        (a.span(419.,449.,5.,35.), a.span(450.,482.,5.,35.))
    };
    for (r, icon, on, action, hint) in [
        (play, Icon::Play, play_on, Action::Play, "Play / pause (Space plays / stops)"),
        (stop, Icon::Stop, false, Action::Stop, "Stop (Space)"),
    ] {
        let hov = ui.hit(r, action.clone(), hint);
        let on = on || ui.down(r, &action);
        // Lit / hovered sections fill their whole slot of the capsule (clipped to its round end).
        if t.style.vintage_2005 {
            let face = if on { t.on_top } else if hov { t.button_hi } else { t.button };
            os_ui::kit::styled_surface(ui.c, t, r.inset(1.0), 0.0, t.window_border, face, face,
                os_theme::appearance::Finish::Beveled);
        } else if s.fl_aero {
            aero::transport_face(ui.c,r,icon == Icon::Play,on,hov);
        } else if s.graphite {
            let face = Rect::new(r.x + 2., r.y, r.w - 4., r.h);
            studio_tile(ui, face, if on { t.pill } else if hov { t.button_hi } else { t.button });
        } else if (on || hov) && lemon {
            let seg = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0);
            ui.c.fill_rrect(seg, STUDIO_RADIUS, if on { t.on_top } else { t.button_hi });
        } else if on || hov {
            ui.c.push_clip(r);
            if on {
                ui.c.fill_rrect(capsule.inset(1.0), 14.0, t.main());
            } else {
                ui.c.fill_rrect(capsule.inset(1.0), 14.0, t.button_hi.with_alpha(110));
            }
            ui.c.pop_clip();
        }
        let g = r.inset(if s.fl_aero { 6. } else { 8. });
        let c = if s.fl_aero { t.text } else if on && !t.style.vintage_2005 && !s.graphite && !lemon { os_theme::design::ink_on(t.main()) } else if on { t.on_glyph } else { t.glyph };
        if icon == Icon::Play && s.rec.waiting {
            // Waiting for input (spec: ui/recording.md §3): three dots.
            for k in [-1.0, 0.0, 1.0] {
                ui.c.fill_circle(g.cx() + k * g.w * 0.32, g.cy(), (g.w * 0.1).max(1.5), c);
            }
        } else {
            let glyph = if icon == Icon::Play && on { Icon::Pause } else { icon };
            if s.graphite { draw_toolbar_icon(ui, glyph, g, c); }
            else { draw_transport_icon(ui.c, glyph, g, c); }
        }
    }
    // Record (spec: ui/recording.md §2): armed, the whole round face fills with the record colour, a lighter rim and a
    // dark dot in the middle; disarmed, a small dimmed dot. The record colour is white under High visibility
    // (`crate::high_visibility`).
    let rec = if s.fl_aero { a.span(449.,478.,5.,35.) } else { a.span(486.,513.,7.,33.) };
    let hov = ui.hit(rec, Action::Record, crate::record::hint());
    let armed = s.rec.armed;
    let down = ui.down(rec, &Action::Record);
    let dot = crate::high_visibility::record_dot(t, crate::high_visibility::on());
    let face = Rect::new(rec.cx() - 14.0, rec.cy() - 14.0, 28.0, 28.0);
    let live = s.graphite && play_on && !s.rec.waiting && s.rec.count.is_none() && s.rec.preroll.is_none()
        && (armed || s.rec.audio || !s.mixer.recording.live.is_empty());
    if s.graphite {
        if s.fl_aero {
            aero::record(ui.c, rec, dot, armed, live, hov || down);
        } else {
            studio_tile(ui, a.span(486., 513., 5., 35.), if hov || down { t.button_hi } else { t.button });
            draw_clean_record(ui, face, armed || live, live);
        }
    } else if t.style.vintage_2005 {
        crate::vintage::metal(ui.c,face,if hov {t.button_hi}else{t.button});
    } else if lemon {
        studio_tile(ui, face, if hov || down { t.button_hi } else { t.toolbar.mix(t.sunken, 0.6) });
    } else {
        ui.c.fill_circle(rec.cx(), rec.cy(), 14.0, t.toolbar_line.shade(-0.25));
        let bg = if hov || down { t.button_hi } else { t.button.shade(-0.12) };
        ui.c.fill_circle(rec.cx(), rec.cy(), 12.6, bg);
    }
    if !s.graphite && armed {
        let fill = if hov || down { dot.shade(0.12) } else { dot };
        ui.c.fill_circle(rec.cx(), rec.cy(), 12.0, fill);
        ui.c.stroke_circle(rec.cx(), rec.cy(), 11.4, 1.6, dot.shade(0.45));
        if ui.c.icon_pack() == 0 {
            ui.c.fill_circle(rec.cx(), rec.cy(), 4.6, dot.shade(-0.6));
        } else {
            icons::draw(ui.c, Icon::Record, face.inset(5.0), dot.shade(-0.6));
        }
    } else if !s.graphite {
        let bg = if lemon { t.toolbar } else { t.button.shade(-0.12) };
        if ui.c.icon_pack() == 0 {
            ui.c.fill_circle(rec.cx(), rec.cy(), 5.6, if hov { dot } else { dot.mix(bg, 0.35) });
        } else {
            icons::draw(ui.c, Icon::Record, face.inset(4.0), if hov { dot } else { dot.mix(bg, 0.35) });
        }
    }
    // Tempo.
    let a = c.a;
    let tb = a.span(if s.fl_aero { 517. } else { 514. }, 572.0, 5.0, 35.0);
    ui.hit(tb, Action::Tempo, "Tempo (drag up/down: the whole number, or the decimal place the drag starts on)");
    if t.style.vintage_2005 {
        crate::vintage::recess(ui.c,tb,Color::rgb(0x779394));
    } else if s.fl_aero {
        os_ui::aero::glass(ui.c,tb,os_ui::aero::ICE,9.);
    } else if lemon || s.graphite {
        studio_tile(ui, tb, t.time_panel);
    } else {
        ui.c.fill_rrect(tb, 5.0, ui.t.s(0x5b5f61));
        ui.c.fill_rrect(tb.inset(1.0), 4.0, ui.t.s(0x5f6466));
    }
    // Lemon displays show their digits in the brand colour.
    let digits = if t.style.vintage_2005 {Color::rgb(0x23383d)}else if lemon { t.pill } else { t.glyph };
    tempo_readout(ui, s, tb, f.tempo, digits, c.preview);
    if tap {
        tap_button(ui, s, a.r(Rect::new(if split { 488.0 } else { 575.0 }, 5.0, 23.0, 30.0)));
    }
}

const TAP_HINT: &str = "Tap tempo (Ctrl+F5)";

/// Whether the transport has the Tap key: the Tools panel has one of its own.
fn tap_key(s: &State) -> bool {
    !display_layout(s).has(Panel::Tools) && crate::toolbar::transport_tapper()
}

pub(super) fn tap_button(ui: &mut Ui, s: &State, rect: Rect) {
    if !shown(crate::toolbar::TAPPER_VISIBILITY) { return; }
    let action = Action::ToggleWin(Win::Tapper);
    let hover = ui.hit(rect, action.clone(), TAP_HINT);
    let on = window_shortcut_open(s, &action);
    let t = ui.t;
    let face = if on { t.pill } else if hover { t.button_hi } else { t.button };
    if s.fl_aero {
        os_ui::aero::glass(ui.c,rect,face,7.);
    } else if super::lemon(ui) && !s.vintage_2005 {
        studio_tile(ui, rect, face);
    } else {
        os_ui::kit::bordered(ui.c, rect, 3.0, t.window_border, face);
    }
    ui.c.text_center(Font::new(9).bold(), rect, if on { t.pill_text } else { t.glyph }, "TAP");
}

/// Single-weight line icons for the ML Clean toolbar. Family and per-icon choices take precedence.
pub(super) fn draw_toolbar_icon(ui: &mut Ui, icon: Icon, r: Rect, ink: Color) {
    let (choice, color) = ui.c.icon_override(icon as usize);
    if (ui.t.style.ml_smooth || ui.t.style.fl_aero) && choice == 0 && ui.c.icon_pack() == 0 && matches!(icon, Icon::Play | Icon::Pause | Icon::Stop) {
        draw_transport_icon(ui.c, icon, r, color.unwrap_or(ink));
        return;
    }
    if ui.t.style.fl_aero || !ui.t.style.graphite || choice != 0 || ui.c.icon_pack() != 0 {
        icons::draw(ui.c, icon, r, ink);
        return;
    }
    use os_ui::tabler::TablerIcon;
    use Icon::*;
    let path = match icon {
        Play => "M 6 3 L 21 12 L 6 21 Z",
        Pause => "M 8 4 L 8 20 M 16 4 L 16 20",
        Stop => "M 4 4 L 20 4 L 20 20 L 4 20 Z",
        Playlist => "M 2 5 L 7 5 M 11 3 L 21 3 L 21 7 L 11 7 Z M 2 12 L 5 12 M 8 10 L 16 10 L 16 14 L 8 14 Z M 2 19 L 9 19 M 13 17 L 22 17 L 22 21 L 13 21 Z",
        PianoRoll => "M 2 4 L 2 20 L 22 20 M 6 15 L 11 15 M 11 10 L 16 10 M 16 5 L 22 5",
        ChannelRack => "M 2 5 L 5 5 M 10 5 L 13 5 M 17 5 L 22 5 M 2 12 L 5 12 M 10 12 L 16 12 M 20 12 L 22 12 M 2 19 L 7 19 M 11 19 L 13 19 M 17 19 L 22 19",
        Mixer => "M 4 2 L 4 9 M 4 12 L 4 22 M 1.5 9 L 6.5 9 L 6.5 12 L 1.5 12 Z M 12 2 L 12 15 M 12 18 L 12 22 M 9.5 15 L 14.5 15 L 14.5 18 L 9.5 18 Z M 20 2 L 20 5 M 20 8 L 20 22 M 17.5 5 L 22.5 5 L 22.5 8 L 17.5 8 Z",
        Browser => "M 2 5 L 9 5 L 12 8 L 22 8 L 22 19 L 2 19 Z",
        Project => "M 5 2 L 15 2 L 20 7 L 20 22 L 5 22 Z M 14 2 L 14 8 L 20 8 M 8 13 L 16 13 M 8 17 L 13 17",
        Plug => "M 8 2 L 8 7 M 16 2 L 16 7 M 6 7 L 18 7 L 18 12 Q 18 17 12 17 Q 6 17 6 12 Z M 12 17 L 12 22",
        ArrowRight => "M 9 5 L 16 12 L 9 19",
        _ => icons::default_shape(icon).d,
    };
    let ink = color.or(ui.c.icon_color()).map_or(ink, |c| c.with_alpha(ink.a));
    let stroke = (r.w.min(r.h) * 0.075).clamp(1.0, 1.5);
    ui.c.icon_stroke(&TablerIcon { filled: false, d: path }, r, ink, stroke);
}

fn draw_clean_record(ui: &mut Ui, face: Rect, armed: bool, live: bool) {
    let (x, y) = (face.cx(), face.cy());
    let signal = if ui.t.style.ml_smooth { ui.t.record } else { Color::rgb(0xff8078) };
    if ui.t.style.ml_smooth && ui.c.icon_pack() == 0 && ui.c.icon_override(Icon::Record as usize).0 == 0 {
        if armed { ui.c.stroke_circle(x, y, 7.6, 1.0, ui.t.text); }
        ui.c.fill_circle(x, y, if live { 6.5 } else { 5.3 }, signal);
        return;
    }
    let ink = if armed { signal } else if crate::high_visibility::on() { ui.t.text } else { ui.t.glyph };
    if ui.c.icon_pack() == 0 && ui.c.icon_override(Icon::Record as usize).0 == 0 {
        ui.c.stroke_circle(x, y, 6.5, 1.35, ink);
        if armed {
            ui.c.fill_circle(x, y, 3.1, signal);
        }
    } else {
        icons::draw(ui.c, Icon::Record, face.inset(4.0), ink);
    }
    if live {
        ui.c.fill_cell(Rect::new(x - 7.0, face.bottom() - 2.0, 14.0, 1.5), signal);
    }
}

/// One key of the Studio transport's strip: a hairline at its left, a face in `signal` while it is lit and a plain one
/// under the mouse.
fn transport_key(ui: &mut Ui, r: Rect, action: Action, hint: &str, signal: Option<Color>) {
    let hover = ui.hit(r, action.clone(), hint.to_owned());
    let down = ui.down(r, &action);
    let t = ui.t;
    ui.c.fill_rect(Rect::new(r.x, r.y + 7.0, 1.0, r.h - 14.0), t.toolbar_line.with_alpha(150));
    let face = match signal {
        Some(signal) => if hover { signal.shade(0.1) } else { signal },
        None if down => t.button_hi,
        None if hover => t.button_hi.with_alpha(130),
        None => return,
    };
    ui.c.fill_rrect(Rect::span(r.x + 2.0, r.right() - 1.0, r.y + 1.5, r.bottom() - 1.5), t.style.radius - 1.0, face);
}

/// The Studio skin's transport: one row of keys, green while playing and red while recording, then the tempo at the
/// start of the display.
fn studio_transport(ui: &mut Ui, c: &Ctx) {
    use os_theme::design::lemon as brand;
    let (t, s, f) = (ui.t, c.s, c.f);
    let radius = t.style.radius;
    let tap = tap_key(s);
    // The keys before the Tap key make room for it to their left (`Panel::slot`).
    let a = if tap { At { dx: c.a.dx - TRANSPORT_TAPPER_WIDTH, ..c.a } } else { c.a };
    let keys = Rect::span(a.x(383.0), c.a.x(513.0), a.y(4.0), a.y(37.0));
    os_ui::kit::lemon::raised_face(ui.c, keys, radius, t.button.mix(t.toolbar, 0.35));
    let (pat, song) = (a.span(384.0, 418.0, 5.0, 20.5), a.span(384.0, 418.0, 20.5, 36.0));
    ui.hit(pat, Action::PatSong(false), "Pattern mode: play the current pattern");
    ui.hit(song, Action::PatSong(true), "Song mode: play the playlist");
    let font = (8..=11).rev().map(|size| Font::new(size).bold())
        .find(|&font| ui.c.text_width(font, "SONG") <= song.w - 6.0)
        .unwrap_or(Font::new(8));
    for (r, label, active) in [(pat, "PAT", !s.song_mode), (song, "SONG", s.song_mode)] {
        if active {
            ui.c.fill_rrect(r.inset(1.5), radius - 2.0, t.pill);
        }
        ui.c.text_center(font, r, if active { t.pill_text } else { t.text_dim }, label);
    }
    let playing = f.playing && !f.paused;
    let dot = crate::high_visibility::record_dot(t, crate::high_visibility::on());
    let record_hint = crate::record::hint();
    let live = if crate::high_visibility::on() { dot } else { brand::RECORD };
    for (x0, x1, icon, lit, signal, action, hint) in [
        (418.0, 449.0, Icon::Play, playing, brand::PLAY, Action::Play, "Play / pause (Space plays / stops)"),
        (449.0, 481.0, Icon::Stop, false, t.button_hi, Action::Stop, "Stop (Space)"),
        (481.0, 513.0, Icon::Record, s.rec.armed, live, Action::Record, record_hint.as_str()),
    ] {
        let r = a.span(x0, x1, 4.0, 37.0);
        transport_key(ui, r, action, hint, lit.then_some(signal));
        let ink = if lit { os_ui::kit::lemon::ink_on(signal) } else { t.glyph };
        let g = Rect::new(r.cx() - 7.0, r.cy() - 7.5, 15.0, 15.0);
        if icon == Icon::Record {
            if ui.c.icon_pack() == 0 {
                ui.c.fill_circle(r.cx() + 0.5, r.cy(), 5.8, if lit { ink } else { dot });
            } else {
                icons::draw(ui.c, icon, g, if lit { ink } else { dot });
            }
        } else if icon == Icon::Play && s.rec.waiting {
            // Waiting for input (spec: ui/recording.md §3): three dots.
            for k in [-1.0, 0.0, 1.0] {
                ui.c.fill_circle(g.cx() + k * 5.0, g.cy(), 1.6, ink);
            }
        } else {
            let glyph = if icon == Icon::Play && lit { Icon::Pause } else { icon };
            draw_transport_icon(ui.c, glyph, g, ink);
        }
    }
    let a = c.a;
    if tap {
        let r = a.span(513.0 - TRANSPORT_TAPPER_WIDTH, 513.0, 4.0, 37.0);
        let action = Action::ToggleWin(Win::Tapper);
        let open = window_shortcut_open(s, &action);
        transport_key(ui, r, action, TAP_HINT, open.then_some(t.pill));
        ui.c.text_center(Font::new(9).bold(), r, if open { t.pill_text } else { t.glyph }, "TAP");
    }
    let joined = display_layout(s).one_display() && !s.bar.editing && !c.preview;
    let tempo = a.span(517.0, if joined { 575.0 } else { 573.0 }, 4.0, 37.0);
    ui.hit(tempo, Action::Tempo, "Tempo (drag up/down: the whole number, or the decimal place the drag starts on)");
    display_face(ui, tempo, false, joined);
    tempo_readout(ui, s, tempo, f.tempo, display_ink(t), c.preview);
}

/// The display's digits: nearly white on a dark face, the text's ink on a light one.
fn display_ink(t: &os_theme::Palette) -> Color {
    if t.time_panel.hsl().2 > 0.5 { t.text } else { t.glyph.mix(Color::rgb(0xffffff), 0.6) }
}

/// The dark face behind the tempo and the time. A side that another part of the display continues has no corners and
/// no edge there, only a hairline between the two.
fn display_face(ui: &mut Ui, r: Rect, from_left: bool, to_right: bool) {
    let t = ui.t;
    let radius = t.style.radius;
    let whole = Rect::span(r.x - if from_left { 20.0 } else { 0.0 }, r.right() + if to_right { 20.0 } else { 0.0 }, r.y, r.bottom());
    ui.c.push_clip(r);
    os_ui::kit::lemon::outlined(ui.c, whole, radius, t.time_panel.mix(t.glyph, 0.13), t.time_panel);
    // A pane of glass: a shadow under its upper edge, light rising from its foot.
    let glass = whole.inset(1.0);
    ui.c.fill_rect_gradient(glass, t.time_panel.shade(-0.30), t.time_panel.mix(t.glyph, 0.10), (radius - 1.0).max(0.0));
    if from_left {
        ui.c.fill_rect(Rect::new(r.x, r.y + 8.0, 1.0, r.h - 16.0), t.glyph.with_alpha(38));
    }
    ui.c.pop_clip();
}

/// Use grayscale coverage for the small, solid default glyphs so their edges stay the color of the ink.
pub(super) fn draw_transport_icon(canvas: &mut os_ui::Canvas, icon: Icon, bounds: Rect, ink: Color) {
    if canvas.icon_pack() != 0 || canvas.icon_override(icon as usize) != (0, None) {
        icons::draw(canvas, icon, bounds, ink);
        return;
    }
    let size = bounds.w.min(bounds.h) * 0.78;
    let half = size * 0.5;
    let (x, y) = (bounds.cx(), bounds.cy());
    match icon {
        Icon::Play => canvas.fill_polygon(&[(x - half * 0.8, y - half), (x + half, y), (x - half * 0.8, y + half)], ink),
        Icon::Stop => canvas.fill_rrect(Rect::new(x - half, y - half, size, size), 1.5, ink),
        Icon::Pause => {
            let width = size * 0.32;
            canvas.fill_rrect(Rect::new(x - half, y - half, width, size), 0.8, ink);
            canvas.fill_rrect(Rect::new(x + half - width, y - half, width, size), 0.8, ink);
        }
        _ => icons::draw(canvas, icon, bounds, ink),
    }
}

/// Center the full BPM value on one baseline. Drag boundaries follow the rendered decimal digits.
pub(super) fn tempo_readout(ui: &mut Ui, s: &State, rect: Rect, tempo: f64, ink: Color, preview: bool) {
    let tempo = if tempo.is_finite() { tempo } else { 120.0 };
    let label = format!("{tempo:.3}");
    let modern = super::lemon(ui) && !s.vintage_2005;
    let (size, min) = if s.ml_clear { (13, 10) } else if s.vintage_2005 { (11, 8) } else if modern { (18, 11) } else { (19, 11) };
    let font_at = |size| {
        if s.vintage_2005 { Font::vintage(size).bold() }
        else if s.fl_aero { Font::new(size).bold() }
        else if modern || s.ml_clear { Font::new(size) }
        else { Font::condensed(size, 6) }
    };
    let mut font = font_at(size);
    for size in (min..size).rev() {
        if ui.c.text_width(font, &label) <= rect.w - 10.0 { break; }
        font = font_at(size);
    }
    let width = ui.c.text_width(font, &label);
    let x = (rect.cx() - width / 2.0).round();
    let y = (rect.cy() - ui.c.line_height(font) / 2.0).round();
    let decimal = label.find('.').expect("formatted tempo has a decimal point");
    ui.c.push_clip(rect.inset(2.0));
    if modern {
        // The whole number leads; the decimals stand back.
        let dec_alpha = if ui.t.time_panel.hsl().2 > 0.5 { 185 } else { 110 };
        ui.c.text(font, x, y, ink, &label[..decimal]);
        let point = x + ui.c.text_width(font, &label[..decimal]);
        ui.c.text(font, point, y, ink.with_alpha(dec_alpha), &label[decimal..]);
    } else {
        ui.c.text(font, x, y, ink, &label);
    }
    ui.c.pop_clip();
    if !preview {
        s.tempo_digits.set([1, 2, 3].map(|i| x + ui.c.text_width(font, &label[..decimal + i])));
    }
}

/// Recording options. The metronome works (spec: ui/metronome.md); the others wait for recording.
fn recording(ui: &mut Ui, c: &Ctx) -> bool {
    let a = c.a;
    if c.s.vintage_2005 && a.x(743.0) <= c.fit
        && super::vintage_toolbar::compact_recording(ui, c.s, a.x(575.0), a.y(0.0)) {
        return true;
    }
    use os_theme::design::lemon as brand;
    let vintage = c.s.vintage_2005;
    let button = move |ui: &mut Ui, r: Rect, icon: Icon, on: bool, signal: Color, action: Action, hint: &'static str| {
        if vintage { super::vintage_toolbar::record_button(ui, r, icon, on, action, hint) } else { signal_button(ui, r, icon, on, signal, action, hint) }
    };
    let m = a.r(btn(580.0, 4.0));
    if m.right() > c.fit {
        return false;
    }
    button(ui, m, Icon::Metronome, crate::metronome::on(), brand::CLICK, Action::Metronome, "Metronome (Ctrl+M) - right-click for the sound and volume");
    // Start on input, Recording precount, Blend, Loop record (spec: ui/recording.md §3-4).
    use crate::record::Opt;
    let opts = [(Icon::WaitInput, Opt::Wait), (Icon::Countdown, Opt::Precount), (Icon::LoopRecord, Opt::Loop)];
    for (i, (icon, opt)) in opts.into_iter().enumerate() {
        let r = a.r(btn(613.0 + 33.0 * i as f32, 4.0));
        if r.right() > c.fit {
            return false;
        }
        let signal = match opt { Opt::Loop => brand::CYCLE, Opt::Wait => brand::RECORD, _ => brand::CLICK };
        button(ui, r, icon, opt.on(), signal, Action::RecOpt(opt), crate::record::option_hint(opt));
    }
    let r = a.r(btn(712.0, 4.0));
    if r.right() > c.fit { return false; }
    button(ui, r, Icon::Slide, c.s.params.capture_armed, brand::RECORD, Action::AutomationCapture,
        "Create automation: click, then move a control; click again to cancel");
    true
}

/// Song position (B:S:T, or M:S:CS: a click toggles, right-click opens the mode menu).
fn time(ui: &mut Ui, c: &Ctx) {
    let (t, a, s, f) = (ui.t, c.a, c.s, c.f);
    let lemon = super::lemon(ui);
    let studio = lemon && !s.vintage_2005;
    let joined = studio && display_layout(s).one_display() && !s.bar.editing && !c.preview;
    let tp = if studio { a.span(if joined { 743.0 } else { 745.0 }, 873.0, 4.0, 37.0) }
        else if s.fl_aero { a.span(745.0, 873.0, 2.0, 38.0) }
        else { a.span(745.0, 873.0, 4.0, 36.0) };
    if s.fl_aero {
        aero::display(ui.c,tp);
    } else if t.style.vintage_2005 {
        os_ui::kit::styled_surface(ui.c, t, tp, 1.0, t.window_border, t.time_panel, t.time_panel,
            os_theme::appearance::Finish::Recessed);
    } else if studio {
        display_face(ui, tp, joined, false);
    } else if s.ml_smooth {
        studio_tile(ui, tp, t.time_panel);
    } else {
        ui.c.fill_rect(tp, ui.t.s(0x212829));
        ui.c.fill_rect(tp.inset(1.0), t.time_panel);
    }
    // spec: ui/time-display.md §2-3 (the bar's signature is the project's).
    ui.hit(tp, Action::Clock, s.clock.hint());
    ui.live(Live::Clock, tp);
    let ppq = f64::from(s.project.ppq.max(1));
    // A bar that makes no signature (3 steps per beat) counts its beats as quarters.
    let sig = s.project.signature().unwrap_or((s.project.bar().0, 4));
    let secs = if f.song && s.project.arrangement().is_some_and(|a| !a.timeline.tempo.is_empty()) {
        s.project.tempo_map(s.tempo).seconds(f.tick)
    } else { f.tick / ppq * 60.0 / s.project.tick_tempo(s.tempo.max(1.0)) };
    let (bar, step, tick) = s.clock.reading(secs, f.tick * 96.0 / ppq, sig);
    ui.c.push_clip(tp.inset(1.0));
    let g = if s.fl_aero { os_ui::aero::WHITE } else if studio { t.text } else { t.glyph };
    if let Some(target)=s.rec.preroll.filter(|target|f.playing && !f.paused && f.tick<f64::from(*target)) {
        let beats=((f64::from(target)-f.tick)/f64::from(s.project.beat_ticks().max(1))).ceil().max(1.) as u32;
        ui.c.text_center(Font::light(18,8),Rect::new(tp.x,tp.y+2.,tp.w,tp.h-2.),g,&format!("PRE-ROLL {beats}"));
    } else if let Some(c) = s.rec.count.as_ref().filter(|c| c.left() > 0) {
        // A recording count-in (spec: ui/recording.md §3): the beats left.
        ui.c.text_center(Font::light(22, 8), Rect::new(tp.x, tp.y + 2.0, tp.w, tp.h - 2.0), g, &format!("REC IN {}", c.left()));
    } else if s.ml_smooth {
        use crate::clock::Mode;
        let labels = match s.clock.mode {
            Mode::Bar => ["BAR", if s.clock.beat { "BEAT" } else { "STEP" }, "TICK"],
            Mode::Msc => ["MIN", "SEC", "CS"],
            Mode::Smpte(_) => ["MIN", "SEC", "FRAME"],
        };
        let face = tp.inset(2.);
        let width = face.w / 3.;
        for (i, (value, label)) in [bar, step, tick].into_iter().zip(labels).enumerate() {
            let cell = Rect::new(face.x + width * i as f32, face.y, width, face.h);
            let digits = if i == 0 { value.to_string() } else { format!("{value:02}") };
            let font = ui.c.fit_font(Font::new(16), &digits, width - 3.);
            ui.c.text_center(font, Rect::new(cell.x, cell.y, width, cell.h - 9.), t.text, &digits);
            ui.c.text_center(Font::new(8), Rect::new(cell.x, cell.bottom() - 10., width, 10.), t.text_dim, label);
            if i != 0 { ui.c.fill_cell(Rect::new(cell.x, cell.y + 3., 1. / ui.c.scale, cell.h - 6.), t.toolbar); }
        }
    } else if s.fl_aero {
        aero::clock(ui, tp, s.clock.label(), &format!("{bar:02}:{step:02}:{tick:02}"));
    } else if s.graphite {
        let value = format!("{bar}:{step:02}:{tick:02}");
        let mode = Font::new(8);
        let mode_width = ui.c.text_width(mode, s.clock.label()) + 6.;
        let readout = Rect::new(tp.x + 3., tp.y, tp.w - mode_width - 5., tp.h);
        let mut font = Font::new(21);
        while font.size > 9 && ui.c.text_width(font, &value) > readout.w { font.size -= 1; }
        ui.c.text_center(font, readout, t.text, &value);
        let mode_box = Rect::new(readout.right(), tp.y, mode_width, tp.h);
        ui.c.text_center(mode, mode_box, t.text_dim, s.clock.label());
    } else if t.style.vintage_2005 {
        crate::vintage::clock(ui.c, tp, bar, step, tick);
    } else if studio {
        display_digits(ui, tp, bar, step, tick);
    } else {
        // Light digits drawn piece by piece (measured: big 36 px condensed to 14, small 24 to 9),
        // right-aligned so long bar numbers grow to the left and never leave the panel.
        let (big, small) = (Font::light(32, 13), Font::light(22, 8));
        let bar_s = bar.to_string();
        let step_s = format!("{step:02}");
        let tick_s = format!("{tick:02}");
        let (bw, sw, kw) = (ui.c.text_width(big, &bar_s), ui.c.text_width(big, &step_s), ui.c.text_width(small, &tick_s));
        let right = a.x(863.0);
        let tick_x = right - kw;
        let step_x = tick_x - 8.0 - sw;
        let bar_x = (step_x - 8.0 - bw).max(tp.x + 2.0);
        let big_y = a.y(-3.0);
        let small_y = big_y + ui.c.ascent(big) - ui.c.ascent(small);
        ui.c.text(big, bar_x, big_y, g, &bar_s);
        ui.c.fill_rect(Rect::new(step_x - 5.5, a.y(20.0), 2.0, 2.5), g);
        ui.c.fill_rect(Rect::new(step_x - 5.5, a.y(30.0), 2.0, 2.5), g);
        ui.c.text(big, step_x, big_y, g, &step_s);
        ui.c.fill_rect(Rect::new(tick_x - 5.0, a.y(21.0), 2.0, 2.0), g);
        ui.c.fill_rect(Rect::new(tick_x - 5.0, a.y(29.5), 2.0, 2.0), g);
        ui.c.text(small, tick_x, small_y, g, &tick_s);
    }
    ui.c.pop_clip();
    if !t.style.vintage_2005 && !studio && !s.graphite {
        let label = s.clock.label();
        ui.c.text_right(Font::condensed(7, 3).bold(), a.x(871.0), a.y(5.0), if lemon { t.text_dim } else { t.glyph.shade(-0.1) }, label);
    }
}

/// The Studio display's position: three groups in one size, the zeros that lead the first one barely lit.
fn display_digits(ui: &mut Ui, r: Rect, bar: u32, step: u32, tick: u32) {
    let ink = display_ink(ui.t);
    let font = Font::new(24);
    let (bars, step, tick) = (format!("{bar:03}"), format!("{step:02}"), format!("{tick:02}"));
    let lead = bars.len() - bar.to_string().len();
    // Every digit keeps the widest digit's room, so the display stands still while the song runs.
    let digit = (0..10).map(|n| ui.c.text_width(font, &n.to_string())).fold(0.0, f32::max);
    let gap = 9.0;
    let count = (bars.len() + step.len() + tick.len()) as f32;
    let k = ((r.w - 12.0) / (count * digit + 2.0 * gap)).min(1.0);
    let mut x = r.cx() - k * (count * digit + 2.0 * gap) / 2.0;
    let y = (r.cy() - ui.c.line_height(font) / 2.0).round();
    let light = ui.t.time_panel.hsl().2 > 0.5;
    for (group, text) in [bars, step, tick].into_iter().enumerate() {
        for (i, ch) in text.chars().enumerate() {
            let alpha = if group == 0 && i < lead {
                if light { 115 } else { 40 }
            } else if group == 2 {
                if light { 210 } else { 165 }
            } else {
                255
            };
            let ch = ch.to_string();
            let w = ui.c.text_width(font, &ch);
            ui.c.text(font, x + (digit - w) * k / 2.0, y, ink.with_alpha(alpha), &ch);
            x += digit * k;
        }
        x += gap * k;
    }
}

/// The output monitor (spec ui/monitor.md): a scope / analyzer panel at x 882..968 and two peak bars at x 970..1047.
fn monitor(ui: &mut Ui, c: &Ctx) {
    use crate::monitor::{Mode, COLS};
    let (a, s) = (c.a, c.s);
    let (edge, fill, ink) = (ui.t.s(0x1d2022), ui.t.s(0x25282a), ui.t.tx(0xb9bfc3));
    let m = &s.monitor;
    // Left panel: border, then 84 x 31 px of picture, bottom edge at y 36. Pictures are drawn as cells, which tile at
    // any scale (spec ui/ui-scaling.md §4).
    let lemon = super::lemon(ui);
    let (fill, ink) = if lemon { (ui.t.time_panel, ui.t.pill.mix(ui.t.time_panel, 0.15)) } else { (fill, ink) };
    let scope = a.r(Rect::new(880.0, 4.0, 86.0, 33.0));
    if ui.t.style.neon_3036 {
        studio_tile(ui, scope, fill);
    } else if lemon {
        os_ui::kit::lemon::well(ui.c, ui.t, scope, fill);
    } else {
        ui.c.fill_rect(scope, edge);
        ui.c.fill_rect(a.r(Rect::new(881.0, 5.0, 84.0, 31.0)), fill);
    }
    let (x0, bottom) = (a.x(881.0), a.y(36.0));
    match m.mode {
        Mode::Spectrum => {
            for col in 0..COLS {
                let h = m.bar(col) * 31.0;
                let whole = h.floor();
                let x = x0 + col as f32;
                if whole > 0.0 {
                    ui.c.fill_cell(Rect::new(x, bottom - whole, 1.0, whole), ink);
                }
                let part = h - whole;
                if part > 0.05 && whole < 31.0 {
                    ui.c.fill_cell(Rect::new(x, bottom - whole - 1.0, 1.0, 1.0), ink.with_alpha((part * 255.0) as u8));
                }
            }
        }
        Mode::Scope => {
            for col in 0..COLS {
                let (lo, hi) = m.wave[col];
                let (y0, y1) = (a.y(20.0) - hi * 15.0, a.y(20.0) - lo * 15.0);
                let (top, bottom) = (y0.min(y1).round(), y0.max(y1).round());
                ui.c.fill_cell(Rect::new(x0 + col as f32, top, 1.0, (bottom - top).max(1.0)), ink);
            }
        }
    }
    ui.hit(scope, Action::Monitor, "Oscilloscope / spectrum analyzer (click to switch)");

    // Right panel: two peak bars (meter range .. 0 dB), light grey fading to cream at the tip, plus the held peak.
    let peaks = a.r(Rect::new(968.0, 4.0, 77.0, 23.0));
    if ui.t.style.neon_3036 {
        studio_tile(ui, peaks, fill);
    } else if lemon {
        os_ui::kit::lemon::well(ui.c, ui.t, peaks, fill);
    } else {
        ui.c.fill_rect(peaks, edge);
        ui.c.fill_rect(a.r(Rect::new(969.0, 5.0, 75.0, 21.0)), fill);
    }
    // Classic: both ends follow the theme's highlight key. Lemon: the displays' digit colour (like the scope's ink),
    // dimmed toward the panel at the left and full at the tip. The held peak takes the tip colour.
    let (lo, hi) = if lemon {
        (ui.t.pill.mix(ui.t.time_panel, 0.45), ui.t.pill)
    } else {
        (ui.t.h(0xc8ced1), ui.t.h(0xcdc7a8))
    };
    let x0 = a.x(969.0);
    for i in 0..2 {
        let y = a.y(5.0 + 11.0 * i as f32);
        let hold = (m.meter_pos(m.hold[i].0) * 75.0).round();
        if m.hold[i].1.is_some() && hold >= 1.0 {
            ui.c.fill_rect(Rect::new(x0 + hold - 1.0, y, 1.0, 10.0), hi);
        }
        let len = (m.meter_pos(m.meter_db[i]) * 75.0).round();
        if len < 1.0 {
            continue;
        }
        let mix = |k: f32, shade: f32| {
            let l = |u: u8, v: u8| (((u as f32 + (v as f32 - u as f32) * k) * shade).round() as u32).min(255);
            os_ui::Color::rgb((l(lo.r, hi.r) << 16) | (l(lo.g, hi.g) << 8) | l(lo.b, hi.b))
        };
        for x in 0..len as i32 {
            let k = x as f32 / len.max(1.0);
            // Tip column darker, left column slightly dark; top and bottom rows shaded like a raised bar.
            let side = if x == len as i32 - 1 { 0.58 } else if x == 0 { 0.82 } else { 1.0 };
            let px = x0 + x as f32;
            ui.c.fill_cell(Rect::new(px, y, 1.0, 1.0), mix(k, 0.82 * side));
            ui.c.fill_cell(Rect::new(px, y + 1.0, 1.0, 8.0), mix(k, side));
            ui.c.fill_cell(Rect::new(px, y + 9.0, 1.0, 1.0), mix(k, 0.75 * side));
        }
    }
    ui.hit(peaks, Action::Swallow, "Output level (peak L / R)");
    ui.c.stroke_circle(a.x(1037.0), a.y(33.5), 4.0, 2.0, ui.t.s(0x66737d));
}

/// CPU panel (spec: ui/main-window.md §13): audio load (bar, percent, recent history or the Misc counts), memory,
/// voices (or frames per second), dropouts. The hint is the reading in words (`App::tick`).
fn live_monitor(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    ui.hit(r, Action::CpuPanel, s.cpu.hint());
    if s.fl_aero {
        os_ui::aero::glass(ui.c,r,t.button,6.);
    } else if super::lemon(ui) && !s.vintage_2005 {
        studio_tile(ui, r, t.sunken);
    } else {
        ui.c.fill_rrect(r, 4., t.sunken);
        ui.c.stroke_rrect(r, 4., 1., t.toolbar_line);
    }
    let reading = &s.cpu.now;
    let compact = s.fl_aero && r.w < 170.;
    if compact {
        // Keep load and memory visible. The full reading is in the CPU hint.
        let line = |y| Rect::new(r.right()-59., r.y+y, 39., 15.);
        let load = format!("{}%",reading.load.min(999));
        let mem = reading.mem_mb.map_or_else(|| "—".into(), |mb|
            if mb>=1000 { format!("{:.1}G",mb as f64/1024.) } else { format!("{mb}M") });
        let ink = if reading.dropouts>0 || reading.load>=100 {t.meter_clip} else {t.text};
        ui.c.text_center(Font::new(11).bold(),line(2.),ink,&load);
        ui.c.text_center(Font::new(10),line(16.),t.text_dim,&mem);
    } else {
        let font = Font::new(11);
        ui.c.text(font, r.x + 5., r.y + 2., t.text_dim, "Audio load");
        ui.c.text(font, r.x + 5., r.y + 17., t.text_dim, "Memory");
        ui.c.text_right(
            font,
            r.x + 99.,
            r.y + 2.,
            t.text,
            &format!("{}%", reading.load),
        );
        let memory = reading
            .mem_mb
            .map_or_else(|| "— MB".to_string(), |m| format!("{m} MB"));
        ui.c.text_right(font, r.x + 99., r.y + 17., t.text, &memory);
        if reading.dropouts > 0 {
            ui.c.text(
                Font::new(9),
                r.x + 102.,
                r.y + 4.,
                t.meter_clip,
                &format!("!{}", reading.dropouts.min(9999)),
            );
        }
    }
    let plot = if compact {
        // Put the trace beside the clock and reserve the right edge for CPU and L/R.
        Rect::span(r.x + 2., r.right() - 61., r.y + 2., r.bottom() - 2.)
    } else {
        Rect::span(r.x + 128., r.right() - 21., r.y + 3., r.bottom() - 3.)
    };
    if s.fl_aero { aero::display(ui.c,plot.outset(2.)); }
    let grid = t.toolbar_line.with_alpha(if s.fl_aero {45} else {120});
    for i in 0..7 {
        let x = plot.x + plot.w * i as f32 / 6.;
        ui.c.line(x, plot.y, x, plot.bottom(), 1., grid);
    }
    ui.c.line(plot.x, plot.cy(), plot.right(), plot.cy(), 1., grid);
    let mut last = None;
    for (i, &(lo, hi)) in s.monitor.wave.iter().enumerate() {
        let x = plot.x + i as f32 * plot.w / (crate::monitor::COLS - 1) as f32;
        let y = plot.cy() - (lo + hi).clamp(-2., 2.) * plot.h * 0.25;
        if s.fl_aero {
            ui.c.line(x,plot.cy()-hi.clamp(-1.,1.)*plot.h*0.46,
                x,plot.cy()-lo.clamp(-1.,1.)*plot.h*0.46,1.2,t.playhead);
        }
        if let Some((px, py)) = last {
            ui.c.line(px, py, x, y, 1., if s.fl_aero {t.playhead} else {t.main()});
        }
        last = Some((x, y));
    }
    for ch in 0..2 {
        let level = s.monitor.meter_pos(s.monitor.meter_db[ch]);
        let peak = s.monitor.meter_pos(s.monitor.hold[ch].0);
        for i in 0..10 {
            let mark = (i + 1) as f32 / 10.;
            let active = level >= mark || (peak >= mark && peak < mark + 0.1);
            let ink = if !active {
                grid
            } else if i >= 8 {
                t.meter_high
            } else {
                os_ui::Color::rgb(0x98d752)
            };
            ui.c.fill_rect(
                Rect::new(
                    r.right() - 17. + 7. * ch as f32,
                    r.bottom() - 10. - 2.2 * i as f32,
                    5.,
                    2.,
                ),
                ink,
            );
        }
        let lr_ink = if t.sunken.hsl().2 > 0.5 {
            os_theme::fl::readable(t.text_dim, t.sunken, 0.45)
        } else {
            t.text_dim
        };
        ui.c.text_center(
            Font::new(7),
            Rect::new(r.right() - 18. + 7. * ch as f32, r.bottom() - 8., 7., 8.),
            lr_ink,
            if ch == 0 { "L" } else { "R" },
        );
    }
}

fn classic_cpu(ui:&mut Ui,s:&State,a:At) {
    let t=ui.t;
    let cpu = a.r(crate::app::CPU_RECT);
    if t.style.neon_3036 { studio_tile(ui, cpu, t.sunken_dark); } else { sunken(ui, cpu, t.sunken_dark); }
    ui.hit(cpu, Action::CpuPanel, s.cpu.hint());
    let r = &s.cpu.now;
    let level = |load: u32| match load {
        0..75 => t.glyph,
        75..100 => t.meter_high,
        _ => t.meter_clip,
    };
    let k = (r.load as f32 / 100.0).min(1.0);
    ui.c.fill_rect(a.r(Rect::new(1055.0, 6.0, 1.5, 12.0)), t.glyph.with_alpha(60));
    if k > 0.0 {
        ui.c.fill_cell(a.r(Rect::new(1055.0, 6.0 + 12.0 * (1.0 - k), 1.5, 12.0 * k)), level(r.load));
    }
    ui.c.text_right(Font::new(17), a.x(1136.0), a.y(3.0), level(r.load), &format!("{}%", r.load));
    if let Some(m) = r.misc {
        // Misc: handles, threads, fonts in the history's place.
        ui.c.text(Font::new(13), a.x(1058.0), a.y(20.0), t.glyph, &format!("{} H  {} T  {} F", m.handles, m.threads, m.fonts));
    } else {
        // One 2 px column per reading, newest on the right, full height at 100 %.
        for (i, &h) in s.cpu.history.iter().rev().enumerate() {
            let hh = (11.0 * h as f32 / 100.0).min(11.0).round();
            if hh > 0.0 {
                ui.c.fill_cell(a.r(Rect::new(1128.0 - 2.0 * i as f32, 32.0 - hh, 2.0, hh)), level(h).with_alpha(170));
            }
        }
        ui.c.line(a.x(1055.0), a.y(32.0), a.x(1130.0), a.y(32.0), 1.0, t.glyph.with_alpha(160));
    }
    let mem = r.mem_mb.map_or("- MB".to_string(), |m| format!("{m} MB"));
    ui.c.text_right(Font::condensed(18, 6), a.x(1199.0), a.y(3.0), t.glyph, &mem);
    if s.cpu.fps_view {
        let unit = Font::new(13);
        let uw = ui.c.text_width(unit, "fps");
        ui.c.text_right(unit, a.x(1166.0), a.y(21.0), t.glyph, "fps");
        ui.c.text_right(Font::condensed(18, 6), a.x(1166.0) - uw - 2.0, a.y(17.0), t.glyph, &r.fps.to_string());
    } else {
        ui.c.text_right(Font::condensed(18, 6), a.x(1166.0), a.y(17.0), t.glyph, &r.voices.to_string());
    }
    if r.dropouts > 0 {
        ui.c.text_right(Font::condensed(18, 6), a.x(1199.0), a.y(17.0), t.meter_clip, &format!("!{}", r.dropouts.min(9999)));
    }
}

/// Utility buttons: "left / right" hints, right clicks in `App::toolbar_right` (spec: ui/toolbar-buttons.md §2).
/// FL's last one, the content library's download, is left out (spec: ui/main-window.md §2).
fn utilities(ui: &mut Ui, c: &Ctx) -> bool {
    let mut next = 1242.0;
    let button = c.a.r(btn(1209.0, 4.0));
    if button.right() > c.fit { return false; }
    tool_button(ui, button, Icon::SaveRender, false, Action::MenuItem(0, menus::FILE_EXPORT), "Export audio... (Ctrl+R)");
    if !display_layout(c.s).has(Panel::Modes) {
        let keyboard = c.a.r(btn(1242.0, 4.0));
        if keyboard.right() > c.fit { return false; }
        tool_button(ui, keyboard, Icon::TypingKeyboard, c.s.toggles.contains(&"typing"), Action::Typing, TYPING_HINT);
        next += 33.0;
    }
    if shown(command_search::VISIBILITY) {
        let search = c.a.r(btn(next, 4.0));
        if search.right() > c.fit { return false; }
        tool_button(ui, search, Icon::Search, command_search::is_open(c.s), Action::Palette(crate::plugin_palette::PalAct::Functions), command_search::HINT);
    }
    true
}

/// Menu bar.
fn menu_bar(ui: &mut Ui, c: &Ctx) {
    let (t, a, s) = (ui.t, c.a, c.s);
    let extra=if c.preview {0.}else{menu_extra(s)};
    let mb = a.span(4.0, 296.0+extra, 45.0, 77.0);
    let lemon = super::lemon(ui);
    if s.graphite {
        if s.fl_aero {
            os_ui::aero::glass(ui.c,mb,t.menu_panel.with_alpha(151),15.);
        } else {
            studio_tile(ui, a.span(4., 296., 46., 76.), t.menu_panel);
        }
    } else if t.style.vintage_2005 {
        crate::vintage::recess(ui.c,mb,t.menu_panel);
    } else if lemon {
        studio_tile(ui, mb, t.toolbar.mix(t.menu_panel, 0.45));
    } else {
        ui.c.fill_rect_gradient(mb, t.menu_panel.shade(-0.04), t.menu_panel.shade(0.02), 2.5);
        ui.c.stroke_rrect(mb, 2.5, 1.0, t.toolbar_line.shade(-0.1));
    }
    if (lemon || s.graphite) && !s.vintage_2005 {
        let (font, items) = menus::bar_with_space(ui.c, crate::clean_preview::design(s).is_some(),extra);
        let english = crate::prefs::language::Language::current().english();
        // Keep a small separation between neighbouring hover and click targets.
        let gap = items[1].1 - items[0].2;
        let pad = if gap < 5.99 { (gap - 0.5).max(0.) * 0.5 } else { 3. };
        for (i, (title, x0, x1)) in items.into_iter().enumerate() {
            let r = a.r(Rect::new(x0 - pad, 47.0, x1 - x0 + 2. * pad, 29.0));
            let hovered = ui.hit(r, Action::Menu(i), title);
            let open = s.menu_open == Some(i) && !c.preview;
            if open || hovered {
                ui.c.fill_rrect(r.inset(1.5), STUDIO_RADIUS, t.menu_drop_hi);
            }
            if open {
                ui.c.fill_rrect(Rect::new(r.x + 5.0, r.bottom() - 4.0, r.w - 10.0, 2.0), 1.0, t.accent);
            }
            let label = if english && title != "…" { menus::VINTAGE_TITLES[i] } else { title };
            ui.c.text_center(font, r, t.menu_text, label);
        }
        return;
    }
    let language = crate::prefs::language::Language::current();
    let layout = menus::bar_layout(ui.c,s.vintage_2005);
    for (i, (m, (x0, x1, width))) in menus::MENUS.iter().zip(layout).enumerate() {
        let title = if !language.english() {
            language.text(menus::VINTAGE_TITLES[i])
        } else if s.vintage_2005 {
            menus::VINTAGE_TITLES[i]
        } else if i == menus::HELP_MENU && ui.c.size().0 < 1300. {
            "…"
        } else {
            m.title
        };
        let r = a.r(Rect::new(x0 - 3.0, 47.0, x1 - x0 + 6.0, 29.0));
        let hov = ui.hit(r, Action::Menu(i), title);
        let open = s.menu_open == Some(i) && !c.preview;
        if hov || open {
            ui.c.fill_rrect(r, 2.0, t.menu_drop_hi);
        }
        if language.english() && s.vintage_2005 && crate::vintage_skin::available() {
            crate::vintage_skin::lettering(ui.c,title,a.x(x0).round(),a.y(49.));
        } else {
        let font = if !language.english() {
            if width >= 9.0 { Font::new(width as u16) } else { Font::condensed(10, 4) }
        } else if s.vintage_2005 {
            Font::vintage(width as u16)
        } else {
            Font::condensed(menus::BAR_FONT.size, width as u16)
        };
        let ty = if !language.english() {
            r.y + (r.h - ui.c.line_height(font)) * 0.5
        } else {
            a.y(if s.vintage_2005 { 53.0 } else { 51.0 })
        };
        ui.c.text(font, if s.vintage_2005 { a.x(x0).round() } else { a.x(x0) }, ty, t.menu_text, title);
        }
    }
}

fn vintage_slider(ui: &mut Ui, x: f32, y: f32, value: f32, mark_unity: bool) {
    let t = ui.t;
    ui.c.fill_rect(Rect::new(x - 2.0, y - 14.0, 4.0, 28.0), t.sunken_dark);
    for offset in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        ui.c.fill_rect(Rect::new(x + 5.0, y + offset, 4.0, 1.0), t.text_dim);
    }
    if mark_unity {
        crate::vintage::fader_unity(ui.c, x, y + 11.0 - 0.8 * 22.0, 7.0);
    }
    let cap = Rect::new(x - 6.0, y + 11.0 - value.clamp(0.0, 1.0) * 22.0 - 3.0, 12.0, 6.0);
    os_ui::kit::styled_surface(ui.c, t, cap, 0.0, t.window_border, t.fader_handle, t.fader_handle,
        os_theme::appearance::Finish::Beveled);
    ui.c.fill_rect(Rect::new(cap.x + 2.0, cap.cy(), cap.w - 4.0, 1.0), t.record);
}

fn midi_activity(ui: &mut Ui, c: &Ctx) {
    let (_, left, right) = Panel::MidiActivity.home();
    let bounds = c.a.r(Rect::new((left + right) * 0.5 - 12.0, ROW_H + 6.0, 24.0, 28.0));
    ui.hit(bounds, Action::Swallow, "MIDI input activity");
    midi_light(ui, bounds, c.s.midi_activity.input());
}

fn midi_light(ui: &mut Ui, bounds: Rect, level: f32) {
    let t = ui.t;
    let light = t.brand_lit(os_theme::design::lemon::HIGHLIGHT);
    let ink = t.text_dim.mix(light, level);
    let cx = bounds.cx();
    let cy = bounds.cy() - 5.0;
    ui.live(Live::MidiInput, bounds);
    if level > 0.0 {
        ui.c.fill_circle(cx, cy, 9.0, light.with_alpha((52.0 * level) as u8));
    }
    ui.c.fill_circle(cx, cy, 6.0, t.sunken.mix(light, 0.40 * level));
    ui.c.stroke_circle(cx, cy, 6.0, 1.0, ink);
    ui.c.line(cx, cy, cx + 2.4, cy - 2.9, 1.4, ink);
    ui.c.text_center(Font::new(8), Rect::new(bounds.x, cy + 6.0, bounds.w, 9.0), ink, "MIDI");
}

/// Main volume (project value; spec: audio/mixer.md "Main volume").
fn volume(ui: &mut Ui, c: &Ctx) {
    use crate::knobs::KnobId;
    let (t, a, s) = (ui.t, c.a, c.s);
    ui.hit(a.span(303.0, 337.0, 45.0, 77.0), Action::Knob(KnobId::MasterVol), s.knob_text(KnobId::MasterVol));
    if t.style.vintage_2005 {
        vintage_slider(ui, a.x(319.0), a.y(61.0), s.knob(KnobId::MasterVol), true);
    } else {
        super::knob(ui, a.x(319.0), a.y(61.0), 14.0, s.knob(KnobId::MasterVol), false, t.glyph, t.button_hi);
    }
}

/// Main pitch (project value; spec: audio/voice-levels.md).
fn pitch(ui: &mut Ui, c: &Ctx) {
    use crate::knobs::KnobId;
    let (t, a, s) = (ui.t, c.a, c.s);
    let id = if t.style.vintage_2005 { KnobId::MasterPitch } else { KnobId::Varispeed };
    ui.hit(a.span(340.0, 376.0, 45.0, 77.0), Action::Knob(id), s.knob_text(id));
    let (cx, cy) = (a.x(357.0), a.y(61.0));
    if t.style.vintage_2005 {
        vintage_slider(ui, cx, cy, s.knob(id), false);
        return;
    }
    super::knob(ui, cx, cy, 14.0, s.knob(KnobId::Varispeed), true, t.glyph, t.button_hi);
    for k in 0..20 {
        let ang = 0.75 * std::f32::consts::PI + 1.5 * std::f32::consts::PI * k as f32 / 19.0;
        ui.c.fill_circle(cx + 17.5 * ang.cos(), cy + 17.5 * ang.sin(), 0.7, t.glyph_dim);
    }
}

/// Song position slider (spec: ui/song-position-slider.md): the handle follows the playhead while playing.
fn song_pos(ui: &mut Ui, c: &Ctx) {
    let (t, a, s, f) = (ui.t, c.a, c.s, c.f);
    let lemon = super::lemon(ui);
    let sp = a.r(crate::song_pos_ui::PANEL);
    let range = crate::song_pos_ui::range(s);
    let pos = crate::song_pos_ui::shown(s, f.playing, f.song, f.tick, f.song_pos_drag);
    ui.live(Live::Clock, sp);
    match range {
        Some(_) => {
            ui.hit(sp, Action::SongPos, crate::song_pos_ui::hint(s, pos));
        }
        // An empty playlist in SONG mode: nothing to move through.
        None => {
            ui.hit(sp, Action::Swallow, "Song position: the playlist is empty");
        }
    }
    let hx = range.map(|len| a.x(crate::song_pos_ui::handle_x(pos, len).round()));
    let y = |v: f32| a.y(v);
    if lemon {
        let x0 = a.x(390.0);
        ui.c.fill_rrect(Rect::new(x0, y(60.0), 180.0, 4.0), 2.0, t.sunken_dark);
        match hx {
            Some(hx) => {
                use os_theme::design::lemon as brand;
                ui.c.fill_rrect(Rect::new(x0, y(60.0), hx - x0, 4.0), 2.0, t.brand_lit(brand::MAIN));
                ui.c.fill_rrect(Rect::new(hx - 6.0, y(55.0), 12.0, 14.0), 3.0, t.button);
                ui.c.fill_rect(Rect::new(hx - 1.0, y(58.0), 2.0, 8.0), t.brand_lit(brand::MAIN));
            }
            None => ui.c.fill_rect(a.r(Rect::new(394.0, 58.0, 2.0, 8.0)), t.button),
        }
    } else {
        // Classic: the measured colours (§1).
        let x0 = a.x(394.0);
        ui.c.fill_rect(Rect::new(x0, y(60.0), 172.0, 4.0), ui.t.s(0x343739));
        match hx {
            Some(hx) => {
                let green = ui.t.a(0xa8e44a);
                ui.c.fill_rect(Rect::new(x0, y(60.0), hx - x0, 4.0), green);
                ui.c.fill_circle(hx + 0.5, y(62.0), 6.5, ui.t.s(0x1c1f21));
                ui.c.fill_circle(hx + 0.5, y(62.0), 5.5, ui.t.s(0x26292b));
                ui.c.fill_rect(Rect::new(hx, y(56.0), 1.0, 2.0), ui.t.s(0x9a9d9f));
                ui.c.fill_rect(Rect::new(hx, y(58.0), 1.0, 7.0), green);
                ui.c.fill_rect(Rect::new(hx, y(65.0), 1.0, 3.0), ui.t.s(0x686b6d));
            }
            None => ui.c.fill_rect(a.r(Rect::new(395.0, 56.0, 1.0, 12.0)), ui.t.s(0x282b2d)),
        }
    }
}

/// Mode buttons (spec: ui/main-window.md §3). Typing keyboard, auto scrolling (spec: ui/auto-scrolling.md), step edit
/// (spec: ui/step-edit.md), enable groups (spec: ui/enable-groups.md) and multilink (spec: ui/remote-control.md §4)
/// work.
pub(super) const TYPING_HINT: &str = "Typing keyboard to piano (Ctrl+T) - right-click for key and scale";
pub(super) const FOLLOW_HINT: &str = "Follow playhead (right-click for scrolling mode)";

fn modes(ui: &mut Ui, c: &Ctx) -> bool {
    let (a, s) = (c.a, c.s);
    for (i, (icon, hint)) in [
        (Icon::TypingKeyboard, TYPING_HINT),
        (Icon::AutoScroll, FOLLOW_HINT),
        (Icon::StepEdit, "Step editing (Ctrl+E)"),
        (Icon::Link, "Enable groups (Shift+Alt+G)"),
        (Icon::MidiControl, "Multilink to controllers (Ctrl+J)"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = a.r(btn(580.0 + 33.0 * i as f32, 45.0));
        if r.right() > c.fit {
            return false;
        }
        let (on, action) = match i {
            0 => (s.toggles.contains(&"typing"), Action::Typing),
            1 => (crate::autoscroll::on(), Action::AutoScroll),
            2 => (crate::step_edit::on(), Action::StepEdit),
            3 => (crate::enable_groups::on(), Action::EnableGroups),
            _ => (s.multilink.on, Action::Multilink),
        };
        tool_button(ui, r, icon, on, action, hint);
    }
    true
}

/// Snap panel (spec: ui/global-snap.md §1): the magnet turns snapping on / off, the combo holds the global snap.
fn snap(ui: &mut Ui, c: &Ctx) {
    let (t, a, s) = (ui.t, c.a, c.s);
    if s.vintage_2005 {
        super::vintage_toolbar::compact_snap(ui, s, a.x(743.0), a.y(41.0));
        return;
    }
    let lemon = super::lemon(ui);
    let global = s.global_snap.now;
    let on = global != crate::playlist::Snap::None;
    ui.hit(a.span(746.0, 767.0, 50.0, 72.0), Action::GlobalSnapToggle, crate::snap::MAGNET_HINT);
    let magnet = if lemon {
        if on { t.glyph_dim } else { t.glyph_dim.mix(t.toolbar, 0.55) }
    } else {
        t.tx(if on { 0x8b959c } else { 0x52585c })
    };
    draw_toolbar_icon(ui, Icon::Magnet, a.span(748.0, 766.0, 52.0, 70.0), magnet);
    let snap = a.span(768.0, 830.0, 50.0, 72.0);
    let hov = ui.hit(snap, Action::GlobalSnap, crate::snap::HINT);
    if lemon {
        studio_tile(ui, snap, if hov { t.sunken.mix(t.button_hi, 0.5) } else { t.sunken });
    } else {
        ui.c.fill_rrect(snap, 2.0, t.sunken_dark);
    }
    // The longest labels ("1/6 step") are narrowed to fit before the arrow.
    let label = &crate::detailed_grid::label(global);
    let room = snap.w - 5.0 - 14.0;
    let font = if s.vintage_2005 {Font::vintage(11)}else if ui.c.text_width(Font::new(16), label) <= room { Font::new(16) } else { Font::condensed(16, 6) };
    if lemon {
        let font = ui.c.fit_font(Font::new(15), label, room);
        ui.c.text_mid(font, snap.x + 7.0, snap.cy(), t.glyph, label);
    } else {
        ui.c.text(font, snap.x + 5.0, a.y(if s.vintage_2005 {55.0}else{51.0}), t.glyph, label);
    }
    // The arrow points down while the mouse is over the combo (§1).
    let dir = if hov { os_ui::kit::Dir::Down } else { os_ui::kit::Dir::Right };
    os_ui::kit::triangle(ui.c, snap.right() - 8.0, a.y(61.0), 3.5, dir, t.glyph_dim);
}

/// Pattern selector (to the "+", x 962).
fn pattern(ui: &mut Ui, c: &Ctx) {
    let (t, a, s) = (ui.t, c.a, c.s);
    if s.vintage_2005 && super::vintage_toolbar::pattern_panel(ui, s, a.x(834.0), a.y(41.0)) {
        let add = a.r(Rect::new(949.0, 46.0, 17.0, 28.0));
        let hot = ui.hit(add, Action::PatternAdd, "New pattern (find first / next empty)");
        crate::vintage::metal(ui.c, add, if hot { t.button_hi } else { t.button });
        draw_toolbar_icon(ui, Icon::Plus, add.inset(3.0), t.glyph);
        return;
    }
    let lemon = super::lemon(ui);
    let prev = a.span(838.0, 851.0, 47.0, 76.0);
    ui.hit(prev, Action::PatternPrev, "Pattern options"); // spec: ui/pattern-menu.md §1
    if t.style.neon_3036 || s.graphite { studio_tile(ui, prev, t.button); } else { ui.c.fill_rrect(prev, if lemon { 4.0 } else { 2.0 }, t.button); }
    draw_toolbar_icon(ui, Icon::ArrowRight, prev.inset(2.0), t.glyph);
    let pb = a.span(855.0, 948.0, 47.0, 76.0);
    let hov = ui.hit(pb, Action::PatternNext, crate::patterns::name_of(s, s.pattern.max(1)));
    if t.style.vintage_2005 {
        crate::vintage::recess(ui.c,pb,Color::rgb(0x344c4f));
    } else if lemon || s.graphite {
        studio_tile(ui, pb, if hov { t.sunken.mix(t.button_hi, 0.5) } else { t.sunken });
    } else {
        ui.c.fill_rrect(pb, 2.0, t.tempo_box.shade(if hov { 0.16 } else { 0.08 }));
    }
    let name = s
        .project
        .patterns
        .iter()
        .find(|p| p.number == s.pattern)
        .and_then(|p| p.name.clone())
        .unwrap_or_else(|| format!("Pattern {}", s.pattern));
    // Right-aligned before the spin arrow; a name too long for that keeps its start and is cut at the arrow, as FL
    // cuts long labels (long names were not measured here: Lemon Studio's choice).
    let pf = if t.style.vintage_2005 { Font::vintage(12).bold() }
        else if s.graphite { menus::CLEAN_BAR_FONT }
        else if lemon { Font::new(15) }
        else { Font::condensed(21, 7) };
    let y = if lemon || s.graphite { (pb.cy() - ui.c.line_height(pf) / 2.0).round() } else { a.y(49.0) };
    let end = pb.right() - 11.0;
    if lemon {
        let top = pb.cy() - ui.c.cap_mid(pf);
        ui.c.text_clip(pf, pb.x + 8.0, top, pb.w - 14.0, t.glyph, &name);
    } else if ui.c.text_width(pf, &name) <= end - (pb.x + 2.0) {
        ui.c.push_clip(pb.inset(2.0));
        ui.c.text_right(pf, end, y, t.glyph, &name);
        ui.c.pop_clip();
    } else {
        ui.c.text_clip(pf, pb.x + 4.0, y, end - (pb.x + 4.0), t.glyph, &name);
    }
    let add = a.span(951.0, 962.0, 50.0, 72.0);
    ui.hit(add, Action::PatternAdd, "New pattern (find first / next empty)");
    draw_toolbar_icon(ui, Icon::Plus, add, t.glyph);
}

/// Window buttons `which` of the row of nine (spec: ui/toolbar-buttons.md §2; right clicks in `App::toolbar_right`):
/// the window buttons are the first five, the pickers and tools the rest.
fn window_buttons(ui: &mut Ui, c: &Ctx, which: Range<usize>) -> bool {
    let a = c.a;
    if c.s.vintage_2005 && which.start == 0 && a.x(1136.0) <= c.fit
        && super::vintage_toolbar::compact_shortcuts(ui, c.s, a.x(967.0), a.y(41.0)) {
        return true;
    }
    let wins = [
        (Icon::Playlist, Action::ToggleWin(Win::Playlist), "Playlist / Maximize Play list (F5)"),
        (Icon::PianoRoll, Action::ToggleWin(Win::PianoRoll), "Piano roll / Maximize Piano roll (F7)"),
        (Icon::ChannelRack, Action::ToggleWin(Win::ChannelRack), "Channel rack (F6)"),
        (Icon::Mixer, Action::ToggleWin(Win::Mixer), "Mixer (F9)"),
        (Icon::Browser, Action::ToggleWin(Win::Browser), "Browser / Plugin picker (Alt+F8)"),
        (Icon::Project, Action::ProjectPicker, "Project picker / Plugin picker (Ctrl+F8)"),
        (Icon::Plug, Action::PickerOpen, "Plugin picker (F8)"),
        (Icon::Kick, Action::ToggleWin(Win::Tapper), "Tempo tapper (Ctrl+F5)"),
        (Icon::Touch, Action::ToggleWin(Win::Touch), "Touch controller (Alt+F7)"),
        (Icon::Score, Action::ToggleWin(Win::Score), "Score Editor"),
        // FL's store button is hidden: its stand-in, a repository of free and open-source plugins (spec:
        // ui/main-window.md §3), had the plugin picker's icon. It is to come back with a shop icon.
    ];
    let buttons = crate::toolbar::window_buttons(which.clone(), c.preview || c.s.bar.editing);
    for (slot, i) in buttons.enumerate() {
        let (icon, ref action, hint) = wins[i];
        let r = a.r(btn(973.0 + 33.0 * (which.start + slot) as f32, 45.0));
        if r.right() > c.fit {
            return false;
        }
        let down = ui.down(r, action);
        let hov = ui.hit(r, action.clone(), hint) || down;
        let on = window_shortcut_open(c.s, action);
        if c.s.vintage_2005 && i < 5 {
            // FL4 orders Playlist, Rack, Piano Roll, Browser and Mixer.
            let frame = [0, 4, 2, 8, 6][i] + usize::from(on || hov);
            if crate::vintage_skin::native(ui.c, "SCBtns", frame, (r.cx()-14.5).round(), (r.cy()-12.5).round()) {
                continue;
            }
        }
        let ink = if c.s.fl_aero {
            let tint = if hov { Color::rgb(0x74edff) } else if on { os_ui::aero::SKY } else { os_ui::aero::ICE };
            os_ui::aero::glass(ui.c,r.inset(0.5),tint,7.);
            if on {
                ui.c.fill_rrect(Rect::new(r.cx()-7.,r.bottom()-4.,14.,2.),1.,os_ui::aero::lime(ui.c));
            }
            ui.t.text
        } else if c.s.graphite {
            let face = r.inset(1.0);
            if on || hov || !c.s.toolbar.flat {
                ui.c.fill_cell(face, if hov { ui.t.button_hi } else if on { ui.t.sunken } else { ui.t.toolbar });
            }
            if on {
                ui.c.fill_cell(Rect::new(face.cx() - 8.0, face.bottom() - 2.0, 16.0, 1.5), ui.t.accent);
            }
            if on { ui.t.accent } else { ui.t.glyph }
        } else if c.s.neon_3036 && on {
            let t = ui.t;
            let face = r.inset(1.5);
            ui.c.fill_rrect(face, 4., t.toolbar.mix(t.accent, if hov {0.18} else {0.10}));
            ui.c.stroke_rrect(face.inset(0.5),4.,1.,t.toolbar.mix(t.accent,0.53));
            let y=face.bottom()-2.;
            ui.c.line(face.cx()-3.,y,face.cx()+3.,y,1.,t.accent);
            t.accent
        } else if super::lemon(ui) && !c.s.vintage_2005 {
            if on || hov || !c.s.toolbar.flat {
                studio_tile(ui, r.inset(1.0), if on { ui.t.pill } else if hov { ui.t.button_hi } else { ui.t.toolbar.mix(ui.t.button, 0.45) });
            }
            if on { ui.t.pill_text } else { ui.t.glyph }
        } else if !c.s.vintage_2005 && !c.s.graphite && !c.s.neon_3036 && !c.s.fl_aero {
            if down {
                super::tool_face(ui, r, super::Look::Hot)
            } else if on {
                ui.c.fill_rrect(r.inset(1.5), 3.0, ui.t.main());
                os_theme::design::ink_on(ui.t.main())
            } else {
                if hov { ui.c.fill_rrect(r.inset(1.5), 3.0, ui.t.button_hi); }
                ui.t.glyph
            }
        } else {
            super::tool_face(ui, r, if on { super::Look::On } else if hov { super::Look::Hot } else { super::Look::Off })
        };
        if c.s.vintage_2005 {
            ui.c.fill_rrect(r.inset(1.),12.,Color::rgb(0x23353b));
            ui.c.fill_rect_gradient(r.inset(2.),Color::rgb(0x87999e),Color::rgb(0x344d55),11.);
            ui.c.stroke_rrect(r.inset(4.),9.,1.,if on {ui.t.accent}else{Color::rgb(0x293f46)});
            icons::draw(ui.c,icon,Rect::new(r.x+7.,r.y+8.,16.,16.),if on || hov {ui.t.accent}else{Color::rgb(0xc3d7d0)});
        } else if !c.s.fl_aero || !aero::shortcut(ui.c, icon, r) {
            draw_toolbar_icon(ui, icon, Rect::new(r.x + 5.0, r.y + 6.5, 20.0, 20.0), ink);
        }
    }
    // FL's news panel (x 1304..1470, with its separator) is left out: it suggested an online service Lemon Studio
    // does not have. A tips panel may take its place (spec: ui/main-window.md §3).
    true
}

/// The editor's outline around something that can be dragged.
fn frame(ui: &mut Ui, r: Rect) {
    let c = ui.t.glyph_dim.with_alpha(130);
    ui.c.stroke_rrect(r, 3.0, 1.0, c);
}

/// While editing, a panel on the toolbar is one thing to drag: its controls' hits are dropped (`Ui::forget`) for one of
/// its own, and it is framed. The spaces show as hatched boxes.
fn item_frame(ui: &mut Ui, l: &crate::toolbar::Layout, p: &Placed) {
    let r = p.rect(l);
    let name = p.panel.name();
    ui.hit(r, Action::Bar(BarHit::Item(p.row, p.idx)), format!("{name} - drag to move it, onto the palette to take it off"));
    if p.panel.repeats() && !p.panel.separator() {
        space_picture(ui, r.inset(3.0), p.panel);
    }
    frame(ui, r.inset(1.0));
}

/// A space: a hatched box, a flexible one with arrows to both sides.
fn space_picture(ui: &mut Ui, r: Rect, p: Panel) {
    let t = ui.t;
    ui.c.push_clip(r);
    let mut x = r.x - r.h;
    while x < r.right() {
        ui.c.line(x, r.bottom(), x + r.h, r.y, 1.0, t.glyph_dim.with_alpha(60));
        x += 6.0;
    }
    ui.c.pop_clip();
    if p == Panel::Flex && r.w >= 24.0 {
        use os_ui::kit::{triangle, Dir};
        triangle(ui.c, r.x + 6.0, r.cy(), 3.5, Dir::Left, t.glyph_dim);
        triangle(ui.c, r.right() - 6.0, r.cy(), 3.5, Dir::Right, t.glyph_dim);
    }
}

/// While editing, each row starts with a grip (a column of short dashes) that drags the row.
fn grips(ui: &mut Ui, s: &State) {
    let t = ui.t;
    let l = &s.bar.layout;
    for row in 0..l.rows.len() {
        let (top, bottom) = l.row_span(row);
        let r = Rect::new(0.0, top, crate::toolbar::GRIP_W, bottom - top);
        let hov = ui.hit(r, Action::Bar(BarHit::Grip(row)), "Row - drag onto the other row to swap them");
        let c = if hov { t.glyph } else { t.glyph_dim };
        let mut y = top + 6.0;
        while y + 2.0 <= bottom - 5.0 {
            ui.c.fill_rect(Rect::new(3.0, y, 4.0, 1.0), c);
            y += 4.0;
        }
    }
}

/// Palette spacing (band px): padding, the gap between tiles, the label under a tile, a line of tiles, the bottom bar.
const PAD: f32 = 10.0;
const GAP: f32 = 14.0;
const LABEL_H: f32 = 16.0;
const LINE_H: f32 = ROW_H + LABEL_H + 8.0;
const BAR_H: f32 = 30.0;

/// The editor's palette under the band (band px): where it is, its tiles (each the picture's rect, its name under it)
/// and its bottom bar.
pub struct PaletteLayout {
    pub rect: Rect,
    pub tiles: Vec<(Tile, Rect)>,
    pub bar: Rect,
}

/// A tile's picture width.
fn tile_w(t: Tile) -> f32 {
    match t {
        Tile::Panel(p) if p.separator() => 114.0,
        Tile::Panel(p) => p.width().max(64.0),
        Tile::Logo => 92.0,
    }
}

/// The palette of a band `width` px wide: every panel and the logo as tiles, line after line, the bottom bar below.
pub fn palette(s: &State, width: f32) -> PaletteLayout {
    let top = s.bar.layout.band_h();
    let (mut x, mut y) = (PAD, top + PAD);
    let mut tiles = Vec::new();
    for tile in PANELS.iter().map(|&p| Tile::Panel(p)).chain([Tile::Logo]) {
        let w = tile_w(tile);
        if x > PAD && x + w > width - PAD {
            x = PAD;
            y += LINE_H;
        }
        tiles.push((tile, Rect::new(x, y, w, ROW_H)));
        x += w + GAP;
    }
    let bar = Rect::new(0.0, y + ROW_H + LABEL_H + PAD, width, BAR_H);
    PaletteLayout { rect: Rect::new(0.0, top, width, bar.bottom() - top), tiles, bar }
}

/// Whether tile `tile` is on the toolbar already (dimmed: it cannot be added twice).
fn placed_already(s: &State, tile: Tile) -> bool {
    match tile {
        Tile::Panel(p) => !p.repeats() && s.bar.layout.has(p),
        Tile::Logo => s.bar.layout.logo,
    }
}

/// The toolbar editor's palette (spec: ui/toolbar-menu.md §8), right under the band, the window's width: a tile for
/// every panel (a picture of it, its name under it), dimmed when it is on the toolbar already; at the bottom, what to
/// do, the layout's preset with its menu, the rows and Done. Then what a drag carries, under the mouse.
pub fn paint_palette(ui: &mut Ui, s: &State, f: &FrameInfo, width: f32) {
    let t = ui.t;
    let p = palette(s, width);
    let bg = t.toolbar.shade(-0.06);
    ui.c.fill_rect(p.rect, bg);
    ui.c.fill_rect(Rect::new(0.0, p.rect.bottom() - 1.0, width, 1.0), t.toolbar_line);
    ui.hit(p.rect, Action::Bar(BarHit::Palette), "");
    for &(tile, r) in &p.tiles {
        let name = match tile {
            Tile::Panel(p) => p.name(),
            Tile::Logo => "Logo",
        };
        ui.c.fill_rrect(r, 3.0, t.toolbar);
        ui.c.push_clip(r);
        match tile {
            Tile::Panel(pn) if pn.separator() => {
                let separator_width = pn.width();
                let slot = Rect::new(r.cx() - separator_width / 2.0, r.y + 1.0, separator_width, r.h - 2.0);
                ui.c.stroke_rrect(slot, 2.0, 1.0, t.toolbar_edge);
                separator(ui, slot, super::lemon(ui), crate::clean_preview::design(s).is_some());
            }
            Tile::Panel(pn) if pn.repeats() => space_picture(ui, r.inset(4.0), pn),
            Tile::Panel(pn) => {
                let (row, x0, _) = pn.home();
                // As on the toolbar, centred in a tile wider than the panel.
                let layout = display_layout(s);
                let (w, offset) = pn.slot(spacing(s), true, layout.has(Panel::Modes), layout.has(Panel::Tools));
                let dx = ((r.w - w) / 2.0).floor() + offset;
                let a = At { dx: r.x + dx - x0, dy: r.y - ROW_H * row as f32 };
                let mark = ui.mark();
                panel(ui, &Ctx { s, f, a, fit: f32::INFINITY, preview: true }, pn);
                ui.forget(mark);
            }
            Tile::Logo => icons::logo(ui.c, r.cx(), r.cy(), 13.0, if super::lemon(ui) { t.toolbar_edge } else { t.toolbar_line }),
        }
        ui.c.pop_clip();
        let label = Rect::new(r.x - GAP / 2.0, r.bottom() + 2.0, r.w + GAP, LABEL_H - 2.0);
        if placed_already(s, tile) && !tile.hidden_by_visibility() {
            ui.veil(r.outset(1.0), bg);
            ui.hit(r, Action::Bar(BarHit::Palette), format!("{name} is on the toolbar"));
            ui.c.text_center(Font::new(12), label, t.text_dim.mix(bg, 0.5), name);
        } else {
            let hint = if placed_already(s, tile) {
                format!("{name} is hidden. Drag to show and place it.")
            } else {
                format!("{name} - drag onto the toolbar")
            };
            let hov = ui.hit(r, Action::Bar(BarHit::Tile(tile)), hint);
            frame(ui, r.outset(1.0));
            ui.c.text_center(Font::new(12), label, if hov { t.text } else { t.text_dim }, name);
        }
    }

    // The bottom bar.
    let b = p.bar;
    ui.c.fill_rect(b, t.toolbar.shade(-0.1));
    ui.c.fill_rect(Rect::new(0.0, b.y, width, 1.0), t.toolbar_line);
    let font = Font::new(13);
    let text = "Drag panels to and from the toolbar";
    ui.c.text(font, PAD, b.y + 7.0, t.text_dim, text);
    let x = PAD + ui.c.text_width(font, text) + 24.0;
    let name = format!("Preset: {}", s.bar.name());
    let pr = Rect::new(x, b.y + 4.0, ui.c.text_width(font, &name) + 30.0, BAR_H - 8.0);
    let hov = ui.hit(pr, Action::Bar(BarHit::Presets), "The toolbar presets, Save preset as... and Delete preset");
    os_ui::kit::combo(ui.c, t, pr, &name, font, os_ui::kit::State::hover(hov));
    let done = Rect::new(width - PAD - 70.0, b.y + 4.0, 70.0, BAR_H - 8.0);
    let hov = ui.hit(done, Action::Bar(BarHit::Done), "Done: the toolbar keeps this layout");
    os_ui::kit::button(ui.c, t, done, os_ui::kit::State::hover(hov));
    ui.c.text_center(font, done, t.text, "Done");
    let rows = s.bar.layout.rows.len();
    for (i, label) in ["1 row", "2 rows"].into_iter().enumerate() {
        let r = Rect::new(done.x - 24.0 - 64.0 * (2 - i) as f32, b.y + 5.0, 60.0, BAR_H - 10.0);
        let hov = ui.hit(r, Action::Bar(BarHit::Rows(i + 1)), format!("The toolbar in {label}"));
        os_ui::kit::pill(ui.c, t, r, label, Font::new(12), os_ui::kit::State::new(hov, false, rows == i + 1));
    }

    if let Some(d) = f.bar_drag {
        ghost(ui, s, &d, &p, width);
    }
}

/// What a drag carries, under the mouse, and where it would land: a caret between the panels of a row.
fn ghost(ui: &mut Ui, s: &State, d: &crate::toolbar::BarDrag, p: &PaletteLayout, width: f32) {
    let t = ui.t;
    let l = &s.bar.layout;
    let (name, w, h) = match d.moving {
        Moving::Item(r, i) => match l.rows.get(r).and_then(|row| row.get(i)) {
            Some(&pn) => (pn.name(), pn.slot(spacing(s), true, l.has(Panel::Modes), l.has(Panel::Tools)).0.max(40.0), ROW_H),
            None => return,
        },
        Moving::Tile(tile @ Tile::Panel(pn)) => (pn.name(), tile_w(tile), ROW_H),
        Moving::Tile(Tile::Logo) | Moving::Logo => ("Logo", tile_w(Tile::Logo), ROW_H),
        Moving::Row(_) => ("Row", width, ROW_H),
    };
    let (mx, my) = ui.mouse;
    let r = Rect::new(mx - d.grab.0, my - d.grab.1, w, h);
    ui.c.fill_rrect(r, 4.0, t.pill.with_alpha(50));
    ui.c.stroke_rrect(r, 4.0, 1.5, t.pill);
    ui.c.text_center(Font::new(13), r, t.text, name);
    let content = s.toolbar_content_width.get();
    let to = crate::toolbar::drop_at(&s.bar, content, d, (mx, my), (p.rect.y, p.rect.bottom()), s.vintage_2005);
    let Target::Insert { row, idx } = to else { return };
    if matches!(d.moving, Moving::Row(_) | Moving::Logo | Moving::Tile(Tile::Logo)) {
        return;
    }
    let skip = d.source_item(l);
    let mut right = crate::toolbar::GRIP_W;
    for panel in placements(s, width).into_iter().filter(|q| q.row == row && Some((row, q.idx)) != skip) {
        let slot = panel.idx - usize::from(skip.is_some_and(|(r, i)| r == row && i < panel.idx));
        if slot >= idx { right = panel.x; break; }
        right = panel.x + panel.w;
    }
    let x = right.min(content - 1.0);
    let (top, bottom) = l.row_span(row);
    ui.c.fill_rect(Rect::new(x - 1.0, top + 2.0, 2.0, bottom - top - 4.0), t.pill);
}

/// Minutes, seconds and centiseconds of a position in seconds.
pub fn msc_ticks(secs: f64) -> (u32, u32, u32) {
    let cs = (secs.max(0.0) * 100.0) as u32;
    (cs / 6000, cs / 100 % 60, cs % 100)
}

/// Bar:step:tick (1-based bar and step, 16 steps per bar, `ppq / 4` ticks per step).
#[cfg(test)]
pub fn bst(seconds: f64, tempo: f64, ppq: u32) -> (u32, u32, u32) {
    bst_ticks(seconds * tempo / 60.0 * f64::from(ppq))
}

/// Bar:step:tick of a position given in ticks of a 96-per-quarter clock (the display's own resolution).
pub fn bst_ticks(ticks: f64) -> (u32, u32, u32) {
    let ticks = ticks.max(0.0) as u32;
    let per_step = 96 / 4;
    let steps = ticks / per_step;
    (steps / 16 + 1, steps % 16 + 1, ticks % per_step)
}

#[cfg(test)]
mod tests {
    use super::bst;

    #[test]
    fn bar_step_tick() {
        assert_eq!(bst(0.0, 120.0, 96), (1, 1, 0));
        // 120 BPM: one bar (4 beats) = 2 s.
        assert_eq!(bst(2.0, 120.0, 96), (2, 1, 0));
        assert_eq!(bst(0.125, 120.0, 96), (1, 2, 0));
    }

    use crate::app::{Action, App, Win};
    use crate::prefs::{choice, set_choice, TOOLBARS_SCALING};
    use os_ui::{Canvas, Rect};

    fn hit(app: &App, a: &Action) -> Rect {
        app.hits.iter().rev().find(|h| &h.action == a).map(|h| h.rect).unwrap_or_else(|| panic!("no hit for {a:?}"))
    }

    fn has(app: &App, a: &Action) -> bool {
        app.hits.iter().any(|h| &h.action == a)
    }

    fn click(app: &mut App, c: &mut Canvas, x: f32, y: f32) {
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_up();
        app.paint(c, None);
    }

    #[test]
    fn main_menu_title_sizes_and_spacing() {
        use crate::vintage::Featured;
        use crate::prefs::{INTERFACE_LANGUAGE, set_choice};
        use crate::views::{band_k, menus};
        // Exercise click-to-switch. In hover mode moving to the next title
        // opens it first, so a subsequent click would close it again.
        crate::prefs::set_check(&crate::prefs::HOVER_MENUS, false);
        let mut app = App::new(None);
        // Test profiles start on Classic. Match the regular app's Standard skin.
        app.set_design(os_theme::Design::Lemon, false);
        app.state.startup_layout_pending = false;
        app.state.show_browser = false;
        app.state.z.clear();
        for aero in [false, true] {
            app.set_featured(if aero { Featured::FlAero } else { Featured::Standard }, false);
            for (width, scale) in [(1080., 1.), (1280., 1.), (1360., 1.25), (1440., 1.), (1600., 1.5), (1920., 2.)] {
                let mut c = Canvas::new((width * scale) as u32, (480. * scale) as u32, scale).unwrap();
                app.paint(&mut c, None);
                let k = band_k(&app.state);
                let extra = super::menu_extra(&app.state);
                let old = c.rescale(scale * k);
                let (font, titles) = menus::bar_with_space(&mut c, aero, extra);
                eprintln!("Aero={aero} width={width} scale={scale} toolbar={k} extra={extra} font={} height={}",
                    font.size, c.line_height(font));
                for (i, (name, left, right)) in titles.into_iter().enumerate() {
                    let r = hit(&app, &Action::Menu(i));
                    assert!(c.text_width(font, name) <= right - left + 0.01);
                    assert!(r.w + 0.01 >= (right - left) * k, "{name} at {scale}x: {r:?}, {left}..{right}");
                    if i > 0 { assert!(hit(&app, &Action::Menu(i - 1)).right() <= r.x + 0.01); }
                }
                let last = hit(&app, &Action::Menu(7));
                let play = hit(&app, &Action::Play);
                if play.y < last.bottom() { assert!(last.right() < play.x); }
                for i in 1..INTERFACE_LANGUAGE.choices.len() {
                    set_choice(&INTERFACE_LANGUAGE, i);
                    let (_, localized) = menus::bar_with_space(&mut c, aero, extra);
                    assert!(localized.windows(2).all(|p| p[0].2 + 4.4 <= p[1].1));
                    assert!(localized[7].2 <= 291.01 + extra);
                }
                set_choice(&INTERFACE_LANGUAGE, 0);
                c.unscale(old);
                if width == 1440. {
                    let old = c.rescale(1.);
                    let (compact, _) = menus::bar_with_space(&mut c, aero, 0.);
                    assert!(compact.size >= 12);
                    c.unscale(old);
                    for i in 0..8 {
                        let r = hit(&app, &Action::Menu(i));
                        click(&mut app, &mut c, r.cx(), r.cy());
                        assert_eq!(app.state.menu_open, Some(i));
                        let popup = app.state.playlist.popup.as_ref().unwrap();
                        assert_eq!((popup.x, popup.y), (r.x, r.bottom()));
                    }
                    app.state.menu_open = None;
                    app.state.playlist.popup = None;
                }
            }
        }
    }

    #[test]
    fn ml_clean_toolbar_draws_blue_states_and_docks_the_hint() {
        let mut app = App::new(None);
        app.state.graphite = true;
        app.state.toolbar.hint_bar = true;
        app.state.bar.layout = crate::toolbar::Layout::single_row();
        app.state.z = vec![Win::Playlist, Win::PianoRoll, Win::ChannelRack];
        let mut c = Canvas::new(1920, 1080, 1.25).unwrap();
        app.paint(&mut c, None);
        let automation = hit(&app, &Action::AutomationCapture);
        click(&mut app, &mut c, automation.cx(), automation.cy());
        assert!(app.state.params.capture_armed);

        let blue = os_theme::design::lemon::MAIN;
        for flat in [false, true] {
            app.state.toolbar.flat = flat;
            app.paint(&mut c, None);
            for action in [
                Action::ToggleWin(Win::Playlist), Action::ToggleWin(Win::PianoRoll),
                Action::ToggleWin(Win::ChannelRack), Action::AutomationCapture,
            ] {
                let r = hit(&app, &action).inset(2.0);
                let mut blue_pixels = 0;
                for y in (r.y * c.scale).ceil() as u32..(r.bottom() * c.scale).floor() as u32 {
                    for x in (r.x * c.scale).ceil() as u32..(r.right() * c.scale).floor() as u32 {
                        let p = c.pixmap.pixel(x, y).unwrap();
                        let (r, g, b) = (p.red(), p.green(), p.blue());
                        blue_pixels += usize::from(r == blue.r && g == blue.g && b == blue.b);
                        assert!(!(r > 140 && b.saturating_sub(g) > 20 && r.saturating_sub(g) > 20), "{action:?}: pink pixel");
                    }
                }
                assert!(blue_pixels > 0, "{action:?}: no blue pixels in flat={flat}");
            }
        }

        let hint = |app: &App| app.hits.iter().find(|h| h.hint == "Hint bar").map(|h| h.rect);
        assert!(hint(&app).is_some());
        app.toolbar_switch(super::Switch::FloatHint);
        app.paint(&mut c, None);
        assert!(hint(&app).is_none());
        let floating = super::floating_hint_rect(&app.state).unwrap();
        app.mouse_move(floating.cx(), floating.cy());
        app.mouse_down_right();
        app.mouse_up();
        app.paint(&mut c, None);
        let item = app.state.playlist.popup.as_ref().unwrap().items.iter()
            .position(|i| i.label == "Dock hint bar").unwrap();
        let dock = hit(&app, &Action::PlPopup(item));
        click(&mut app, &mut c, dock.cx(), dock.cy());
        assert!(app.state.bar.floating_hint.is_none());
        assert!(hint(&app).is_some_and(|r| r.bottom() <= super::super::band_h(&app.state)));
        assert!(crate::toolbar::Bar::load().floating_hint.is_none());
        app.toolbar_switch(super::Switch::HintBar);
        app.paint(&mut c, None);
        assert!(hint(&app).is_none());
    }

    #[test]
    fn clean_record_face_distinguishes_armed_waiting_and_recording() {
        let mut app = App::new(None);
        app.state.graphite = true;
        app.state.bar.layout = crate::toolbar::Layout::single_row();
        let mut canvas = Canvas::new(1920, 900, 1.25).unwrap();
        let mut check = |app: &mut App, armed, live| {
            app.paint(&mut canvas, None);
            let r = hit(app, &Action::Record);
            let red = |dy: f32| {
                let x = (r.cx() * canvas.scale) as u32;
                let y = ((r.cy() + dy * r.h / 26.0) * canvas.scale) as u32;
                let p = canvas.pixmap.pixel(x, y).unwrap();
                (p.red(), p.green(), p.blue()) == (255, 128, 120)
            };
            assert_eq!(red(0.), armed);
            assert_eq!(red(12.8), live);
            r
        };
        app.state.rec.armed = false;
        let target = check(&mut app, false, false);
        app.state.rec.armed = true;
        assert_eq!(check(&mut app, true, false), target);
        use crate::app::Shown;
        app.show_playback(Shown { playing: true, ..Shown::default() });
        app.state.rec.waiting = true;
        check(&mut app, true, false);
        app.state.rec.waiting = false;
        app.state.rec.preroll = Some(192);
        check(&mut app, true, false);
        app.state.rec.preroll = None;
        assert_eq!(check(&mut app, true, true), target);
        app.show_playback(Shown { playing: true, paused: true, ..Shown::default() });
        check(&mut app, true, false);
        app.show_playback(Shown::default());
        app.state.rec.armed = true;
        check(&mut app, true, false);
    }

    fn twice(r: Rect) -> Rect {
        Rect::new(r.x * 2.0, r.y * 2.0, r.w * 2.0, r.h * 2.0)
    }

    /// Toolbars scaling (spec: ui/ui-scaling.md §1), chosen on the settings page: at 200 % on a 100 % window the top band
    /// is twice as tall at once and its controls twice as big; the browser, the workspace and the windows in it keep
    /// their places below the band.
    #[test]
    fn toolbars_scaling_scales_the_top_band() {
        let Ok(mut c) = Canvas::new(4600, 1080, 1.0) else { return };
        let mut app = App::new(None);
        app.state.bar.layout = crate::toolbar::Layout::classic();
        app.state.show_browser = true;
        app.paint(&mut c, None);
        assert_eq!(choice(&TOOLBARS_SCALING), "Main");
        assert_eq!((crate::views::band_h(&app.state), app.state.work_rect().y), (83.0, 83.0));
        let (clock, tab) = (hit(&app, &Action::Clock), hit(&app, &Action::BrowserMenu));
        assert_eq!(app.state.win_rect(Win::Playlist).y, 83.0, "docked under the band");

        app.open_settings(crate::views::settings::GENERAL);
        app.state.settings.folded.insert("Display");
        app.paint(&mut c, None);
        let combo = app
            .hits
            .iter()
            .rev()
            .find(|h| matches!(&h.action, Action::Settings(crate::views::settings::SAct::Combo(l, ..)) if *l == TOOLBARS_SCALING.label))
            .map(|h| h.rect)
            .expect("the combo works");
        click(&mut app, &mut c, combo.cx(), combo.cy());
        let labels: Vec<String> = app.state.playlist.popup.as_ref().expect("its menu").items.iter().map(|it| it.label.to_string()).collect();
        assert_eq!(labels, TOOLBARS_SCALING.choices);
        let item = hit(&app, &Action::PlPopup(5));
        click(&mut app, &mut c, item.cx(), item.cy());
        assert_eq!((choice(&TOOLBARS_SCALING), app.state.message.as_deref()), ("200%", Some("Toolbars scaling: 200%")));
        app.state.settings.open = false;
        app.paint(&mut c, None);

        // The band: 166 px instead of 83, its controls doubled; the rest keeps its place under it.
        assert_eq!((crate::views::band_h(&app.state), app.state.work_rect().y), (166.0, 166.0));
        assert_eq!(hit(&app, &Action::Clock), twice(clock));
        let drag = app.hits.iter().find(|h| h.action == Action::DragWindow).map(|h| h.rect);
        assert_eq!(drag, Some(Rect::new(0.0, 0.0, 4600.0, 162.0)));
        assert_eq!(hit(&app, &Action::BrowserMenu), Rect { y: tab.y + 83.0, ..tab });
        assert_eq!(app.state.win_rect(Win::Playlist).y, 166.0, "docked under the band");
        // A floating window keeps its distance to the band when the band shrinks back.
        app.state.wins[0].maxed = false;
        app.state.wins[0].rect = Rect::new(400.0, 300.0, 900.0, 500.0);
        app.state.raise(Win::Playlist);
        app.paint(&mut c, None);
        assert_eq!(app.pref_choose(&TOOLBARS_SCALING, 0).as_deref(), Some("Toolbars scaling: Main"));
        app.paint(&mut c, None);
        assert_eq!((crate::views::band_h(&app.state), app.state.win_rect(Win::Playlist).y), (83.0, 217.0));
        assert_eq!(hit(&app, &Action::Clock), clock);
    }

    /// At 200 % the band's controls answer where they are drawn: the metronome, the menu bar (whose FILE menu keeps
    /// Pop-ups scaling, rows 19 px at Main on a 100 % window) and the tempo's digits; repaints cover the scaled panels.
    #[test]
    fn band_controls_are_hit_where_drawn() {
        let Ok(mut c) = Canvas::new(4600, 1080, 1.0) else { return };
        let mut app = App::new(None);
        app.state.bar.layout = crate::toolbar::Layout::classic();
        set_choice(&TOOLBARS_SCALING, 5);
        app.paint(&mut c, None);
        // The metronome (580, 4, 30 x 33 in the band's px), pressed near its bottom-right corner, where the Main layout
        // has another button.
        let m = hit(&app, &Action::Metronome);
        assert_eq!((m.w, m.h), (60.0, 66.0));
        let was = crate::metronome::on();
        click(&mut app, &mut c, m.right() - 4.0, m.bottom() - 4.0);
        assert_eq!(crate::metronome::on(), !was);
        // FILE opens its menu under its title, at Pop-ups scaling.
        let file = hit(&app, &Action::Menu(0));
        assert!(file.y >= 90.0 && file.h > 50.0, "{file:?}");
        click(&mut app, &mut c, file.cx(), file.cy());
        assert_eq!(app.state.menu_open, Some(0));
        let save = hit(&app, &Action::PlPopup(0));
        app.state.menu_open = None;
        app.state.playlist.popup = None;
        // Under its title, which moved: at Main the same menu opens 78 px higher (the bottom row ends at 78, not 156)
        // and 4 px further left (its left edge, 4 px, doubled); same rows, same width.
        set_choice(&TOOLBARS_SCALING, 0);
        app.paint(&mut c, None);
        let main = hit(&app, &Action::Menu(0));
        click(&mut app, &mut c, main.cx(), main.cy());
        let save0 = hit(&app, &Action::PlPopup(0));
        assert_eq!((save.h, save.w), (save0.h, save0.w), "menu rows use their own scale");
        assert!((save.y - file.bottom() - (save0.y - main.bottom())).abs() <= 1., "the menu stays anchored to the resized toolbar");
        app.state.menu_open = None;
        app.state.playlist.popup = None;
        set_choice(&TOOLBARS_SCALING, 5);
        app.paint(&mut c, None);
        // The tempo: the first decimal steps by 0.1.
        let tempo = hit(&app, &Action::Tempo);
        let digits = app.state.tempo_digits.get();
        assert!(digits[0].is_finite() && tempo.contains(2.0 * digits[0] + 2.0, tempo.cy()));
        app.mouse_move(2.0 * digits[0] + 2.0, tempo.cy());
        app.mouse_down();
        assert!(matches!(app.drag, Some(crate::app::Drag::Tempo { step, .. }) if step == 0.1));
        app.mouse_up();
        // A change in the hint panel repaints the panel where it is drawn.
        app.paint(&mut c, None);
        let _ = app.take_damage();
        app.damage_band(crate::app::HINT_RECT);
        let panel = crate::views::band_rect(&app.state, crate::app::HINT_RECT);
        let damage = app.take_damage().flatten().expect("rects");
        assert!(damage.iter().any(|r| r.contains(panel.x, panel.y) && r.contains(panel.right() - 1.0, panel.bottom() - 1.0)), "{damage:?}");
        set_choice(&TOOLBARS_SCALING, 0);
    }

    #[test]
    fn toolbar_logo_stays_clear_of_caption_buttons_on_4k() {
        let mut app = App::new(None);
        app.state.toolbar.hint_bar = true;
        app.state.bar.layout.logo = true;
        let about = Action::MenuItem(super::menus::HELP_MENU, super::menus::HELP_ABOUT);
        for design in os_theme::Design::ALL {
            app.set_design(design, false);
            // The Studio skin has a control bar of its own.
            if app.studio_skin() { continue; }
            for scale in [1.0, 1.5, 2.0, 2.5] {
                let mut canvas = Canvas::new(3840, 900, scale).unwrap();
                app.paint(&mut canvas, None);
                let hint = app.hits.iter().find(|h| h.hint == "Hint bar").unwrap().rect;
                let minimize = hit(&app, &Action::Minimize);
                assert!(hint.intersect(&minimize).is_empty(), "{design:?} at {scale}: {hint:?}, {minimize:?}");
                if scale <= 1.5 {
                    assert!(has(&app, &about), "{design:?} at {scale}");
                }
                if has(&app, &about) {
                    let logo = hit(&app, &about);
                    assert!(logo.intersect(&hint).is_empty() && logo.intersect(&minimize).is_empty(),
                        "{design:?} at {scale}: {logo:?}, {hint:?}, {minimize:?}");
                }
            }
        }
    }

    #[test]
    fn window_buttons_stay_clickable_after_resizing() {
        let mut app = App::new(None);
        let windows = [Win::Playlist, Win::PianoRoll, Win::ChannelRack, Win::Mixer, Win::Browser];
        app.state.toolbar.hint_bar = true;
        app.state.bar.layout.logo = true;
        for (width, scale) in [(2400, 1.0), (2400, 2.0), (1440, 2.0), (800, 1.0), (2400, 1.0)] {
            let mut canvas = Canvas::new(width, 1000, scale).unwrap();
            app.paint(&mut canvas, None);
            let ratio = crate::views::band_k(&app.state);
            let preferred = crate::views::toolbar_scale(scale) / scale;
            assert!(ratio >= preferred * 0.8 && ratio <= preferred);
            if width == 800 {
                assert!((ratio - preferred * 0.8).abs() < 0.001);
                assert!(super::display_layout(&app.state).rows.len() > 1);
            }
            for action in [Action::Minimize, Action::Maximize, Action::Close] {
                let rect = hit(&app, &action);
                assert_eq!(app.top_hit(rect.cx(), rect.cy()).map(|h| &h.action), Some(&action),
                    "window control covered at width {width}, scale {scale}");
            }
            let hint = app.hits.iter().find(|h| h.hint == "Hint bar").unwrap().rect;
            let (update, report) = (hit(&app, &Action::Updates), hit(&app, &Action::ReportBug));
            assert!(hint.intersect(&update).is_empty() && hint.right() <= hit(&app, &Action::Minimize).x);
            assert!(hint.x >= report.right());
            assert!(!has(&app, &Action::MenuItem(super::menus::OPTIONS_MENU, super::menus::OPT_INFO)));
            let mut last_right = 0.0;
            for win in windows {
                let button = hit(&app, &Action::ToggleWin(win));
                assert!(button.x >= last_right && button.right() <= app.state.screen.0);
                assert!(button.w > 0.0 && button.bottom() <= crate::views::band_h(&app.state));
                last_right = button.right();
            }
            let browser = hit(&app, &Action::ToggleWin(Win::Browser));
            let was_open = app.state.show_browser;
            click(&mut app, &mut canvas, browser.cx(), browser.cy());
            assert_ne!(app.state.show_browser, was_open);
        }
    }

    #[test]
    fn score_editor_shortcut_is_opt_in_and_hides_independently() {
        if !crate::notation::available() { return; }
        let key = crate::notation::SHORTCUT_VISIBILITY;
        let prior = crate::settings_file::get(key);
        crate::settings_file::write(key, "");
        assert!(!crate::workspace_visibility::shown(key));
        let action = Action::ToggleWin(Win::Score);
        let mut app = App::new(None);
        app.state.startup_layout_pending = false;
        let mut canvas = Canvas::new(1920, 850, 1.).unwrap();
        app.paint(&mut canvas, None);
        assert!(!has(&app, &action));
        crate::workspace_visibility::toggle(key);
        assert!(crate::notation::shortcut_shown());
        app.paint(&mut canvas, None);
        let button = hit(&app, &action);
        assert!(button.x >= hit(&app, &Action::ToggleWin(Win::Browser)).right());
        click(&mut app, &mut canvas, button.cx(), button.cy());
        assert!(app.state.shown(Win::Score));
        assert!(super::window_shortcut_open(&app.state, &action));
        app.state.vintage_2005 = true;
        app.paint(&mut canvas, None);
        assert!(has(&app, &action));
        crate::workspace_visibility::toggle(key);
        app.paint(&mut canvas, None);
        assert!(!has(&app, &action));
        assert!(app.state.shown(Win::Score));
        crate::settings_file::write(key, prior.as_deref().unwrap_or(""));
    }

    #[test]
    fn open_window_shortcuts_render_independently_and_visibility_keeps_windows() {
        fn pixels(canvas:&Canvas,r:Rect)->Vec<u8> {
            let k=canvas.scale;
            let mut bytes=Vec::new();
            for y in (r.y*k).ceil() as u32..(r.bottom()*k).floor() as u32 {
                let start=((y*canvas.pixmap.width()+(r.x*k).ceil() as u32)*4) as usize;
                let end=((y*canvas.pixmap.width()+(r.right()*k).floor() as u32)*4) as usize;
                bytes.extend_from_slice(&canvas.pixmap.data()[start..end]);
            }
            bytes
        }
        let wins=[Win::Playlist,Win::PianoRoll,Win::ChannelRack,Win::Mixer,Win::Browser];
        crate::settings_file::set_flag(super::OPEN_HIGHLIGHTS,true);
        for design in os_theme::Design::ALL {
            for flat in [false,true] {
                let mut app=App::new(None);
                app.set_design(design,false);
                // The Studio skin has a control bar of its own.
                if app.studio_skin() { continue; }
                app.state.toolbar.flat=flat;
                app.state.startup_layout_pending=false;
                app.mouse=(-1.,-1.);
                let mut canvas=Canvas::new(2400,1000,1.).unwrap();
                for w in wins {app.state.hide(w);}
                app.paint(&mut canvas,None);
                let off:Vec<_>=wins.iter().map(|w|pixels(&canvas,hit(&app,&Action::ToggleWin(*w)))).collect();
                for w in wins {app.state.raise(w);}
                // Open Playlist and Mixer remain lit even behind other windows and
                // on a separate monitor. Rendering here creates no native windows.
                app.state.native_detached=vec![Win::Mixer];
                app.paint(&mut canvas,None);
                let on:Vec<_>=wins.iter().map(|w|pixels(&canvas,hit(&app,&Action::ToggleWin(*w)))).collect();
                for i in 0..wins.len(){assert_ne!(off[i],on[i],"{:?}, {design:?}, flat={flat}",wins[i]);}
                app.state.hide(Win::Mixer);
                app.paint(&mut canvas,None);
                assert_eq!(pixels(&canvas,hit(&app,&Action::ToggleWin(Win::Mixer))),off[3]);
                assert_eq!(pixels(&canvas,hit(&app,&Action::ToggleWin(Win::Playlist))),on[0]);
                crate::settings_file::set_flag(super::OPEN_HIGHLIGHTS,false);
                app.paint(&mut canvas,None);
                for i in 0..wins.len(){assert_eq!(pixels(&canvas,hit(&app,&Action::ToggleWin(wins[i]))),off[i]);}
                assert!(app.state.shown(Win::Playlist));
                assert!(!app.state.shown(Win::Mixer));
                assert!(app.state.native_detached.contains(&Win::Mixer));
                crate::settings_file::set_flag(super::OPEN_HIGHLIGHTS,true);
                if let Ok(path)=std::env::var("LEMON_WINDOW_HIGHLIGHT_SHOT") {
                    app.state.raise(Win::Mixer);app.paint(&mut canvas,None);
                    canvas.pixmap.save_png(format!("{path}-{design:?}-{flat}.png")).unwrap();
                }
                for w in [Win::Tapper,Win::Touch] {
                    app.state.raise(w);assert!(super::window_shortcut_open(&app.state,&Action::ToggleWin(w)));
                    app.state.hide(w);assert!(!super::window_shortcut_open(&app.state,&Action::ToggleWin(w)));
                }
                app.open_project_picker((10.,100.));
                assert!(super::window_shortcut_open(&app.state,&Action::ProjectPicker));
                app.state.playlist.popup=None;
                assert!(!super::window_shortcut_open(&app.state,&Action::ProjectPicker));
                app.state.plugin_picker.open=true;
                assert!(super::window_shortcut_open(&app.state,&Action::PickerOpen));
                app.state.plugin_picker.open=false;
                assert!(!super::window_shortcut_open(&app.state,&Action::PickerOpen));
            }
        }
    }

}
