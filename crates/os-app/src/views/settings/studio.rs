// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The settings in the Studio skin: the pages down the left side, each with its picture, and on the right the page's
//! cards, where every line has its name at the left and its switch, list or slider at the right.

use super::*;
use crate::icons::{self, Icon};
use crate::views::{dialog, pane};

pub(super) const SIDEBAR: f32 = 204.0;
/// Over the page: its name and, where there are two, the choice of the simple or the full view.
pub(super) const TOP: f32 = 50.0;
const ITEM_H: f32 = 28.0;
/// A folded group: a card of one line that opens it.
pub(super) const CLOSED: f32 = 36.0;
const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);
const TEXT: Font = Font::new(15);
/// A line's ends in its card.
pub(in crate::views) const PAD: f32 = 14.0;

pub(in crate::views) fn on(ui: &Ui) -> bool { ui.t.style.studio() }

fn picture(tab: usize) -> (Icon, u32) {
    match tab {
        GENERAL => (Icon::Gear, 0x8e8e93),
        AUDIO => (Icon::Speaker, 0x3b82f0),
        RECORDING => (Icon::Mic, 0xf0524b),
        FILE => (Icon::Folder, 0x35a7e0),
        MIDI => (Icon::TypingKeyboard, 0x9b62d8),
        PLUGINS => (Icon::Plug, 0xf08a35),
        THEME => (Icon::Brush, 0x5a5fe0),
        DEBUG => (Icon::Wrench, 0x6d6d73),
        PROJECT => (Icon::Project, 0xe0a92e),
        VISIBILITY => (Icon::Page, 0x3fae7f),
        MENUS => (Icon::Playlist, 0x8a7a68),
        CONTROLS => (Icon::Select, 0x6d6d73),
        INFO => (Icon::FileText, 0x4c94c9),
        _ => (Icon::Info, 0x3b82f0),
    }
}

/// The sheet, the pages' list and the open page's name.
pub(super) fn frame(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let st = &s.settings;
    let language = Language::current();
    crate::views::sheet(ui, r);
    // The list's side is a shade darker, rounded where the sheet is.
    let side = Rect::new(r.x + px, r.y + px, SIDEBAR, r.h - 2.0 * px);
    ui.c.push_clip(side);
    ui.c.fill_rrect(Rect::new(side.x, side.y, side.w + 20.0, side.h), 12.0, BLACK.with_alpha(38));
    ui.c.pop_clip();
    ui.c.fill_cell(Rect::new(side.right(), side.y, px, side.h), BLACK.with_alpha(110));
    dialog::studio::close(ui, Rect::new(r.x + 8.0, r.y + 8.0, 24.0, 22.0), Action::Settings(SAct::Close));

    let mut y = r.y + 40.0;
    let mut group = None;
    for tab in TAB_ORDER.into_iter().filter(|&i| tab_shown(i)) {
        let (label, title, of) = TABS[tab];
        if group.is_some_and(|g| g != of) { y += 10.0; }
        group = Some(of);
        let place = Rect::new(r.x + 10.0, y, SIDEBAR - 20.0, ITEM_H);
        let open = tab == st.tab;
        let hot = ui.hit(place, Action::Settings(SAct::Tab(tab)), language.text(title));
        if open { ui.c.fill_rrect(place, 6.0, t.main()); } else if hot { ui.c.fill_rrect(place, 6.0, WHITE.with_alpha(16)); }
        let (icon, color) = picture(tab);
        let tile = Rect::new(place.x + 7.0, place.cy() - 10.0, 20.0, 20.0);
        let color = Color::rgb(color);
        ui.c.fill_rect_gradient(tile, color.mix(WHITE, 0.16), color.mix(BLACK, 0.10), 5.0);
        icons::draw(ui.c, icon, tile.inset(3.5), WHITE);
        let ink = if open { os_theme::design::ink_on(t.main()) } else { t.text };
        let ty = place.cy() - ui.c.line_height(TEXT) / 2.0;
        ui.c.text_clip(TEXT, tile.right() + 8.0, ty, place.right() - tile.right() - 12.0, ink, language.text(label));
        y += ITEM_H + 1.0;
    }

    let (label, ..) = TABS[st.tab.min(TABS.len() - 1)];
    let font = Font::new(20).bold();
    let ty = r.y + TOP / 2.0 + 2.0 - ui.c.line_height(font) / 2.0;
    ui.c.text(font, r.x + SIDEBAR + GX, ty, t.text, language.text(label));
}

/// Two views of a page beside each other, the open one lit.
pub(in crate::views) fn segments(ui: &mut Ui, right: f32, cy: f32, choices: &[(&'static str, bool, SAct)]) {
    let language = Language::current();
    let font = Font::new(13);
    let widths: Vec<f32> = choices.iter().map(|(label, ..)| ui.c.text_width(font, language.text(label)).ceil() + 24.0).collect();
    let whole = Rect::new(right - widths.iter().sum::<f32>(), cy - 11.0, widths.iter().sum(), 22.0);
    ui.c.fill_rrect(whole, 6.0, ui.t.sunken_dark);
    let mut x = whole.x;
    for ((label, open, action), w) in choices.iter().zip(widths) {
        let place = Rect::new(x, whole.y, w, whole.h);
        let hot = !open && ui.hit(place, Action::Settings(action.clone()), language.text(label));
        if *open {
            pane::face(ui, place.inset(1.5), ui.t.main());
        }
        let ink = if *open {
            os_theme::design::ink_on(ui.t.main())
        } else if hot {
            ui.t.glyph
        } else {
            ui.t.text_dim
        };
        ui.c.text_center(font, place, ink, language.text(label));
        x += w;
    }
}

/// How tall a line of the page is.
pub(super) fn row_h(row: &Row) -> Option<f32> {
    Some(match row {
        Row::Check(..) | Row::VisibilityToggle(..) | Row::Off(..) => 30.0,
        // What stands beside each other elsewhere has a line of its own here.
        Row::Check2(..) => 60.0,
        Row::Combo(..) | Row::Value(..) | Row::ValueR(..) | Row::Prefer(_) => 34.0,
        Row::Buttons(..) => 40.0,
        Row::Slider(..) | Row::PlaylistBrightness => 34.0,
        Row::Pair(a, b) => super::row_h(a, true) + super::row_h(b, true),
        _ => return None,
    })
}

/// A part of the page: its name, and under it the card that `group_h` leaves room for.
pub(super) fn group(ui: &mut Ui, gr: &Group, r: Rect, open: bool, clip: Rect) {
    let t = ui.t;
    let language = Language::current();
    let head = if gr.title.is_empty() { 0.0 } else { 26.0 };
    use os_theme::chrome::Chrome;
    let (face, edge) = (Chrome::SettingsGroup.get(t), Chrome::SettingsGroupEdge.get(t));
    if !open {
        dialog::studio::card_in(ui, r, face, edge);
        let hot = clip.contains(r.cx(), r.cy()) && ui.hit(r, Action::Settings(SAct::Group(gr.title)), "");
        if hot { ui.c.fill_rrect(r, 9.0, WHITE.with_alpha(10)); }
        name(ui, r.x + PAD, r.cy(), r.right() - 40.0, language.text(gr.title), hot);
        crate::views::glyphs::draw(ui, &crate::views::glyphs::RIGHT, Rect::new(r.right() - 26.0, r.y, 14.0, r.h), 12.0, if hot { t.glyph } else { t.text_dim });
        return;
    }
    if head > 0.0 {
        let font = TEXT.bold();
        let y = r.y + 5.0;
        let mut x = r.x + 4.0;
        if gr.fold {
            let bar = Rect::new(r.x, r.y, r.w, head);
            let hot = clip.contains(bar.cx(), bar.cy()) && ui.hit(bar, Action::Settings(SAct::Group(gr.title)), "");
            crate::views::glyphs::draw(ui, &crate::views::glyphs::DOWN,
                Rect::new(x - 4.0, r.y + 2.0, 14.0, head - 4.0), 11.0, if hot { t.glyph } else { t.text_dim });
            x += 14.0;
        }
        x += ui.c.text(font, x, y, Chrome::SettingsHeading.or(t, t.text), language.text(gr.title));
        if !gr.note.is_empty() { ui.c.text(TEXT, x + 6.0, y, t.text_dim, language.text(gr.note)); }
    }
    if r.h > head + 8.0 { dialog::studio::card_in(ui, Rect::new(r.x, r.y + head, r.w, r.h - head), face, edge); }
}

/// The hairline between two lines of a card.
pub(super) fn divider(ui: &mut Ui, g: Rect, y: f32) {
    ui.c.fill_cell(Rect::new(g.x + PAD, y, g.w - PAD, 1.0 / ui.c.scale), WHITE.with_alpha(15));
}

/// Whether a line is one of those that dividers part.
pub(super) fn parted(row: &Row) -> bool { row_h(row).is_some() && !matches!(row, Row::Buttons(..)) }

/// A switch, on or off.
pub(crate) fn switch(ui: &mut Ui, r: Rect, on: bool, hover: bool) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let lane = if on { t.main() } else { t.sunken_dark.mix(WHITE, 0.16) };
    let lane = if hover { lane.mix(WHITE, 0.08) } else { lane };
    ui.c.fill_rrect(r.outset(px), r.h / 2.0 + px, BLACK.with_alpha(80));
    ui.c.fill_rrect(r, r.h / 2.0, lane);
    let d = r.h - 3.0;
    let x = if on { r.right() - 1.5 - d } else { r.x + 1.5 };
    ui.c.fill_circle(x + d / 2.0, r.cy() + 0.75, d / 2.0, BLACK.with_alpha(70));
    ui.c.fill_circle(x + d / 2.0, r.cy(), d / 2.0, Color::rgb(0xf4f4f6));
}

/// The name at a line's left. Returns where its control may begin.
fn name(ui: &mut Ui, x: f32, cy: f32, right: f32, label: &str, hot: bool) {
    let y = cy - ui.c.line_height(TEXT) / 2.0;
    let font = ui.c.fit_font(TEXT, label, (right - x).max(24.0));
    ui.c.text_clip(font, x, y, (right - x).max(0.0), if hot { ui.t.glyph } else { ui.t.text }, label);
}

/// A line that is on or off. Without an `action` it is greyed out, `why` in its hint.
pub(in crate::views) fn toggle(ui: &mut Ui, x: f32, right: f32, cy: f32, label: &str, on: bool, action: Option<SAct>, hint: &str) {
    let lane = Rect::new(right - 30.0, cy - 9.0, 30.0, 18.0);
    let whole = Rect::span(x - 6.0, right + 4.0, cy - 14.0, cy + 14.0);
    let live = action.is_some();
    let hot = match action {
        Some(action) => ui.hit(whole, Action::Settings(action), hint.to_owned()),
        None => { ui.hit(whole, Action::Settings(SAct::Body), hint.to_owned()); false }
    };
    name(ui, x, cy, lane.x - 10.0, label, hot);
    switch(ui, lane, on, hot);
    if !live { dim(ui, whole); }
}

/// Greys out what stands in `r` on a card.
pub(super) fn dim(ui: &mut Ui, r: Rect) {
    let face = ui.t.menu_panel.mix(WHITE, 0.035);
    ui.veil(r, face);
}

/// A line with a list to choose from: `key` opens it.
pub(in crate::views) fn choice(ui: &mut Ui, g: Rect, cy: f32, label: &str, value: &str, key: &'static str, hint: &'static str) {
    let (x, right) = (g.x + PAD, g.right() - PAD);
    let w = (ui.c.text_width(TEXT, value) + 34.0).clamp(90.0, (right - x) * 0.62);
    let b = Rect::new(right - w, cy - 11.0, w, 22.0);
    let hot = ui.hit(b, Action::Settings(SAct::Combo(key, b.x, b.bottom() + 3.0)), hint);
    kit::combo(ui.c, ui.t, b, value, TEXT, kit::State::hover(hot));
    name(ui, x, cy, b.x - 10.0, label, hot);
}

/// A field with a value that the wheel or a drag changes.
fn value(ui: &mut Ui, r: Rect, text: &str) {
    dialog::studio::well(ui, r, false);
    ui.c.text_center(TEXT, r, ui.t.text, text);
}

/// Draws the lines that have a name and a control. Returns false for the page's other parts.
#[allow(clippy::too_many_arguments)]
pub(super) fn row(ui: &mut Ui, s: &State, group: &'static str, row: &Row, g: Rect, y: f32, h: f32, dx: f32) -> bool {
    let language = Language::current();
    let t = ui.t;
    let (x, right) = (g.x + PAD + dx, g.right() - PAD);
    let cy = y + h / 2.0;
    // A check declared in `crate::prefs` shows its state (the row's is its default).
    let checked = |key: &str, default: bool| crate::prefs::find_check(key).map_or(default, crate::prefs::check);
    let check = |ui: &mut Ui, cy: f32, key: &'static str, default: bool, on: bool| {
        let live = on && live(key);
        let hint = if key == crate::prefs::ASIO_CALLBACK_MIX.label {
            language.text("Lower ASIO monitoring latency. If you hear crackles, turn this off or increase the buffer.").to_owned()
        } else if live { String::new() } else { crate::app::off_text(key).to_string() };
        toggle(ui, x, right, cy, language.text(key), checked(key, default), live.then_some(SAct::Check(key)), &hint);
    };
    let button = Rect::new(0.0, cy - 11.0, 0.0, 22.0);
    match row {
        Row::Check(k, _) if *k == crate::prefs::THICK_LINES.label && !thick_lines_live(ui.c.scale) =>
            toggle(ui, x, right, cy, language.text(k), checked(k, false), None, "Thick lines: from 200 % scaling"),
        #[cfg(not(windows))]
        Row::Check(k, _) if *k == ASSOCIATE_CHECK => toggle(ui, x, right, cy, language.text(k), checked(k, false), None, ASSOCIATE_ELSEWHERE),
        Row::Check(k, d) => check(ui, cy, k, *d, true),
        Row::Off(k, d) => check(ui, cy, k, *d, false),
        Row::VisibilityToggle(label, key) => toggle(ui, x, right, cy, language.text(label), crate::views::toolbar::visibility_checked(s, key),
            Some(SAct::VisibilityToggle(key)), ""),
        Row::Check2(a, da, b, db) => {
            check(ui, y + h * 0.25, a, *da, true);
            divider(ui, g, cy);
            check(ui, y + h * 0.75, b, *db, true);
        }
        Row::Pair(a, b) => {
            let first = super::row_h(a, true);
            paint_row_at(ui, s, group, a, g, y, first, dx);
            if parted(a) && parted(b) { divider(ui, g, y + first); }
            paint_row_at(ui, s, group, b, g, y + first, h - first, dx);
        }
        Row::Combo(v, w, label) => {
            let known = live_combo(label) || crate::prefs::find_combo(label).is_some();
            let driver = *label == MODE && s.settings.audio.asio_driver().is_some();
            // A combo declared in `crate::prefs` shows its choice.
            let v = match crate::prefs::find_combo(label) {
                _ if !known || driver => v.as_str(),
                Some(c) if c.key == crate::prefs::CONTROLLER_TYPE.key => v.as_str(),
                // The Studio skin has a default of its own (`mixer::style_index`).
                Some(c) if c.key == crate::prefs::MIXER_STYLE.key => language.text(v),
                Some(c) if c.key != crate::prefs::INTERFACE_LANGUAGE.key => language.text(crate::prefs::choice(c)),
                Some(c) => crate::prefs::choice(c),
                None if *label == OUTPUT_DEVICE => v,
                None => language.text(v),
            };
            let w = (*w).max(ui.c.text_width(TEXT, v) + 34.0).min((right - x) * if *label == SET_AS { 1.0 } else { 0.62 });
            let b = Rect { x: right - w, w, ..button };
            let hot = if driver {
                ui.hit(b, Action::Settings(SAct::Body), MODE_ASIO);
                false
            } else if !known {
                ui.off(b, name_of(label, group));
                false
            } else if *label == NUMERATOR {
                ui.hit(Rect::new(b.x, b.y, b.w - 22.0, b.h), Action::Settings(SAct::ProjectNumerator), "Type the numerator");
                ui.hit(Rect::new(b.right() - 22.0, b.y, 22.0, b.h), Action::Settings(SAct::Combo(label, b.x, b.bottom() + 3.0)), "")
            } else {
                ui.hit(b, Action::Settings(SAct::Combo(label, b.x, b.bottom() + 3.0)), "")
            };
            kit::combo(ui.c, t, b, v, TEXT, kit::State::hover(hot));
            // Project's "Set as" combo has no name beside it.
            if *label != SET_AS { name(ui, x, cy, b.x - 10.0, language.text(label), hot); }
            if driver || !known { dim(ui, Rect::span(x, right, y, y + h)); }
        }
        Row::Value(v, label) | Row::ValueR(label, v) => {
            let b = Rect { x: right - 46.0, w: 46.0, ..button };
            let known = number_range(label).is_some();
            let hot = if known { ui.hit(b, Action::Settings(SAct::Number(label)), "") } else { ui.off(b, name_of(label, group)); false };
            value(ui, b, v);
            name(ui, x, cy, b.x - 10.0, language.text(label), hot);
            if !known { dim(ui, Rect::span(x, right, y, y + h)); }
        }
        Row::Prefer(now) => {
            use crate::plugin_db::Prefer;
            let act = |p| (p, SAct::Plug(Plug::Prefer(p)));
            let formats = [act(Prefer::Vst3), act(Prefer::Clap), act(Prefer::Vst2), act(Prefer::AudioUnit)];
            let shown = if cfg!(target_os = "macos") { 4 } else { 3 };
            let choices: Vec<_> = formats[..shown].iter().map(|(p, act)| (p.label(), p == now, act.clone())).collect();
            segments(ui, right, cy, &choices);
            name(ui, x, cy, right - 220.0, language.text("Preferred format"), false);
        }
        Row::Text(text, small) => {
            let font = if *small { Font::new(13) } else { TEXT };
            let ink = if *small { t.text_dim } else { t.text };
            let y = cy - ui.c.line_height(font) / 2.0;
            let font = ui.c.fit_font(font, language.text(text), right - x);
            ui.c.text_clip(font, x, y, right - x, ink, language.text(text));
        }
        Row::Slider(..) | Row::PlaylistBrightness => slider(ui, s, group, row, (x, right), cy),
        Row::Buttons(list) => {
            let mut x = x;
            for &(label, w) in list {
                let text = language.text(label);
                let w = w.max(ui.c.text_width(TEXT, text) + 24.0).min(right - x);
                let b = Rect { x, w, ..button };
                // Show ASIO panel works while an ASIO driver is open.
                let waits = label == SHOW_ASIO_PANEL && !s.settings.asio_open;
                let works = live(label) && !waits;
                let action = Action::Settings(SAct::Button(label));
                let hot = works && ui.hit(b, action.clone(), "");
                if waits { ui.hit(b, Action::Settings(SAct::Body), PANEL_WAITS); }
                else if label == UPDATE_SCRIPTS { ui.hit(b, Action::Settings(SAct::Body), NO_SCRIPTS); }
                else if !works { ui.off(b, text); }
                pane::face(ui, b, if works && ui.down(b, &action) { t.button.shade(-0.05) } else if hot { t.button_hi } else { t.button });
                let font = ui.c.fit_font(TEXT, text, b.w - 12.0);
                ui.c.text_center(font, b, t.text, text);
                if !works { dim(ui, b); }
                x += w + 8.0;
            }
        }
        _ => return false,
    }
    true
}

fn slider(ui: &mut Ui, s: &State, group: &'static str, row: &Row, (x, right): (f32, f32), cy: f32) {
    let language = Language::current();
    let rail = Rect::new(right - 160.0, cy - 2.0, 160.0, 4.0);
    let area = Rect::span(rail.x - 9.0, rail.right() + 9.0, cy - 10.0, cy + 10.0);
    let (label, text, at, action, hint, changed) = match row {
        Row::PlaylistBrightness => {
            let value = s.playlist_brightness();
            (crate::theme_adjust::PLAYLIST_BRIGHTNESS, format!("{:.0}%", value * 100.0), value, Some(SAct::PlaylistBrightness(rail.x, rail.w)),
                "Brightens Playlist clips in this theme", false)
        }
        Row::Slider(label, v) => match crate::prefs::find_slider(label) {
            Some(sl) => {
                let value = crate::prefs::slider(sl);
                let at = f32::from(value) / f32::from(sl.max.max(1));
                let text = if *sl == crate::prefs::SEPARATOR_EXTRA { format!("+{value} px") }
                    else if crate::prefs::is_control_speed(sl) { format!("{value}%") }
                    else { format!("{:.0}%", at * 100.0) };
                let resets = s.settings.tab == THEME && (crate::prefs::is_appearance_slider(sl) || crate::prefs::is_control_speed(sl));
                (*label, text, at, Some(SAct::Slider(label, rail.x, rail.w)), "", resets && value != sl.default)
            }
            None => (*label, String::new(), *v, None, "", false),
        },
        _ => return,
    };
    let live = action.is_some();
    let hot = match action { Some(action) => ui.hit(area, Action::Settings(action), hint), None => { ui.off(area, name_of(label, group)); false } };
    slider_track(ui, rail, cy, at);
    let tx = rail.x - 14.0;
    let y = cy - ui.c.line_height(TEXT) / 2.0;
    ui.c.text_right(TEXT, tx, y, ui.t.text_dim, &text);
    let mut end = tx - ui.c.text_width(TEXT, &text) - 10.0;
    if changed {
        appearance::reset_slider(ui, Rect::new(end - 52.0, cy - 10.0, 52.0, 20.0), label);
        end -= 60.0;
    }
    name(ui, x, cy, end, language.text(label), hot);
    if !live { dim(ui, Rect::span(x, right, cy - 14.0, cy + 14.0)); }
}
