// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Group, Row, SAct, TileList, combo, g, gf, txt};
use crate::advanced_theme::{self as theme, Area, Row as Edit};
use crate::app::{Action, State, Ui};
use crate::{prefs, vintage, workspace_visibility as visibility};
use os_ui::{Font, Rect};

pub const HEADER: f32 = 76.0;
pub const FOOTER: f32 = 42.0;
pub const STANDARD: &str = "Use standard theme";

fn button(ui: &mut Ui, r: Rect, label: &str, action: SAct, selected: bool) {
    if ui.t.style.studio() {
        let words = crate::prefs::language::Language::current().text(label);
        return crate::views::pane::wide(ui, Rect::new(r.x, r.cy() - r.h.min(22.0) / 2.0, r.w, r.h.min(22.0)), words, Action::Settings(action), "", selected);
    }
    let hover = ui.hit(r, Action::Settings(action), label.to_owned());
    let t = ui.t;
    let face = if selected { t.accent } else if hover { t.button_hi } else { t.button };
    let ink = if selected { os_ui::kit::lemon::ink_on(face) } else { os_ui::kit::button_ink_on(face, t.text) };
    ui.c.fill_rrect(r, 4.0, face);
    ui.c.text_center(Font::new(13), r, ink, label);
}

pub fn reset_slider(ui: &mut Ui, bounds: Rect, label: &'static str) {
    button(ui, bounds, "Reset", SAct::ResetAppearanceSlider(label), false);
}

pub fn header(ui: &mut Ui, s: &State, r: Rect) {
    let search = Rect::new(r.x, r.y + 7.0, r.w - if ui.t.style.studio() { 0.0 } else { 184.0 }, 29.0);
    theme::paint_search(ui, s, search);
    let scope = if s.fl_aero { vintage::AERO_LABEL } else if s.ml_clear { vintage::CLEAR_LABEL } else if s.ml_smooth { vintage::SMOOTH_LABEL } else if s.graphite { vintage::GRAPHITE_LABEL } else if s.neon_3036 { vintage::NEON_LABEL }
        else if s.vintage_2005 { vintage::LABEL } else { "Standard theme" };
    let label = format!("Editing · {scope}");
    let studio = ui.t.style.studio();
    if !studio { ui.c.text_center(Font::new(12), Rect::new(search.right() + 6.0, search.y, 178.0, search.h), ui.t.text, &label); }
    let edit = s.settings.advanced_theme.as_ref();
    let searching = edit.is_some_and(|e| !e.query.text.is_empty() || e.target.is_some());
    if studio {
        use crate::views::pane;
        let language = crate::prefs::language::Language::current();
        pane::words_in(ui, Rect::new(r.x, r.y + 44.0, r.w, 22.0), Area::ALL.into_iter().map(|area| pane::Word {
            name: language.text(area.label()), action: Action::Settings(SAct::AppearanceArea(area)), hint: "",
            on: !searching && s.settings.appearance_area == area,
        }).collect());
        return;
    }
    let mut x = r.x;
    for (area, width) in Area::ALL.into_iter().zip([76., 58., 64., 75., 93., 67., 69., 78.]) {
        let b = Rect::new(x, r.y + 43.0, width, 25.0);
        button(ui, b, area.label(), SAct::AppearanceArea(area), !searching && s.settings.appearance_area == area);
        x += width + 4.0;
    }
}

pub fn footer(ui: &mut Ui, s: &State, r: Rect) {
    let edit = s.settings.advanced_theme.is_some();
    let mut x = r.x;
    for (label, width) in [(theme::APPLY, 84.), (theme::CANCEL, 89.),
        (super::THEME_UNDO, 56.), (super::THEME_REDO, 56.)] {
        if edit || matches!(label, super::THEME_UNDO | super::THEME_REDO) {
            button(ui, Rect::new(x, r.y + 7.0, width, 28.0), label, SAct::Button(label), label == theme::APPLY);
            x += width + 6.0;
        }
    }
    if !s.vintage_2005 && !s.graphite {
        let label = if s.neon_3036 { theme::SAVE_BASE } else { theme::SAVE_NEW };
        button(ui, Rect::new(x, r.y + 7.0, 155.0, 28.0), label, SAct::Button(label), false);
        x += 161.0;
        if visibility::shown(crate::shared_themes::VISIBLE) {
            let label = crate::shared_themes::SHARE;
            button(ui, Rect::new(x, r.y + 7.0, 110.0, 28.0), label, SAct::Button(label), false);
            x += 116.0;
        }
    }
    if edit && s.neon_3036 && r.right() - x >= 130. {
        ui.c.text_right(Font::new(12), r.right(), r.y + 13.0, ui.t.text_dim, "3036 profile settings");
    }
}

fn grid_controls(area: Area, query: &str) -> Option<Group> {
    use crate::playlist_grid::{Kind, SECTION, STYLE, VISIBILITY};
    if !visibility::shown(VISIBILITY) {
        return None;
    }
    let matches = |label, words| {
        if query.is_empty() { area == Area::Playlist }
        else { theme::search_matches(query, label, words, SECTION) }
    };
    let style_matches = matches(STYLE.label, "fine standard thin lines timeline playlist");
    let colors_match = matches("Grid line colors", "colour bars beats subdivisions tracks separators");
    let widths = Kind::ALL.map(Kind::width);
    let matching_widths = widths.into_iter().filter(|width| matches(width.label, "line weight thin thick pixels"));
    let show_custom = prefs::index(&STYLE) == 1;
    let mut rows: Vec<_> = matching_widths.map(|width| combo(prefs::choice(width), 104.0, width.label)).collect();
    if !style_matches && !colors_match && rows.is_empty() { return None; }
    if !show_custom { rows.clear(); }
    else if colors_match { rows.push(Row::GridLineColors); }
    rows.insert(0, combo(prefs::choice(&STYLE), 126.0, STYLE.label));
    rows.insert(0, Row::ThemeEditor(Edit::AreaPreview(Area::Playlist)));
    Some(g(SECTION, rows))
}

fn profile(s: &State, area: Area, query: &str) -> Vec<Group> {
    use Row::{BackgroundTints, Buttons, Check, NeonInks, Slider, ThemeSteps};
    let allow = |area_ok: bool, label, aliases, group| {
        if query.is_empty() { area_ok } else { theme::search_matches(query, label, aliases, group) }
    };
    let mut groups = Vec::new();
    #[cfg(target_os = "linux")]
    if allow(area == Area::Overview, crate::desktop_appearance::LABEL, "system linux gnome kde plasma color scheme light dark accent", "Desktop") {
        groups.push(g("Desktop", vec![Check(crate::desktop_appearance::LABEL, crate::desktop_appearance::enabled())]));
    }
    let mut rows = Vec::new();
    if allow(area == Area::Overview, "Featured appearance", "skin look preset vintage neon ml clean graphite flat gray blue logic ml smooth ml clear neutral flat ml aero fl aero frutiger glass", "Appearance") {
        let clean = s.graphite && !s.ml_smooth && !s.ml_clear && !s.fl_aero;
        let mut left = Some((vintage::LABEL, s.vintage_2005));
        for (label, active, key) in [
            (vintage::NEON_LABEL, s.neon_3036, vintage::NEON_VISIBILITY),
            (vintage::GRAPHITE_LABEL, clean, vintage::GRAPHITE_VISIBILITY),
            (vintage::SMOOTH_LABEL, s.ml_smooth, vintage::SMOOTH_VISIBILITY),
            (vintage::CLEAR_LABEL, s.ml_clear, vintage::CLEAR_VISIBILITY),
            (vintage::AERO_LABEL, s.fl_aero, vintage::AERO_VISIBILITY),
        ] {
            if !active && !visibility::shown(key) { continue; }
            if let Some((first, on)) = left.take() {
                rows.push(Row::Check2(first, on, label, active));
            } else {
                left = Some((label, active));
            }
        }
        if let Some((label, active)) = left {
            rows.push(Check(label, active));
        }
    }
    if s.fl_aero && visibility::shown(vintage::AERO_ACCENT_VISIBLE)
        && allow(matches!(area, Area::Overview | Area::Interface), vintage::AERO_ACCENT,
            "custom green yellow highlights glass", "Featured appearance")
    {
        rows.push(Row::AeroAccent);
    }
    if s.ml_clear {
        use crate::views::smooth_bar as bar;
        if allow(matches!(area, Area::Overview | Area::Toolbar), bar::CLEAR_CUSTOM, "ML Clear transport default layout", "ML Clear") {
            groups.push(g("ML Clear workspace", vec![Check(bar::CLEAR_CUSTOM, bar::enabled(bar::CLEAR_CUSTOM))]));
        }
    }
    if s.ml_smooth {
        use crate::views::smooth_bar as bar;
        let mut options = Vec::new();
        for (page, option) in [(Area::Mixer, &prefs::SMOOTH_STRIP), (Area::Piano, &prefs::SMOOTH_GRID)] {
            if allow(area == Area::Overview || area == page, option.label, "ML Smooth clean modern piano grid contrast", "ML Smooth") {
                options.push(combo(prefs::choice(option), 150., option.label));
            }
        }
        if allow(matches!(area, Area::Overview | Area::Interface), bar::EDITORS, "instruments effects plugins", "ML Smooth") {
            options.push(Check(bar::EDITORS, bar::enabled(bar::EDITORS)));
        }
        for label in [bar::INSPECTOR, bar::LABELS, bar::CUSTOM] {
            if allow(matches!(area, Area::Overview | Area::Toolbar), label, "ML Smooth transport LCD buttons", "ML Smooth") {
                options.push(Check(label, bar::enabled(label)));
            }
        }
        if !options.is_empty() { groups.push(g("ML Smooth workspace", options)); }
    }
    if s.graphite && !s.ml_smooth && !s.ml_clear && !s.fl_aero && visibility::shown(crate::clean_preview::COLORS_VISIBLE)
        && allow(matches!(area, Area::Overview | Area::Interface), "ML Clean colors", "accent highlights skin color tint", "Appearance") {
        rows.push(Row::CleanColors);
    }
    if s.neon_3036 {
        for (slider, visible, words) in [
            (&prefs::NEON_GLOW, prefs::NEON_GLOW_VISIBILITY, "neon intensity text lighting"),
            (&prefs::NEON_SPREAD, prefs::NEON_SPREAD_VISIBILITY, "neon blur halo"),
        ] {
            if visibility::shown(visible) && allow(area == Area::Overview, slider.label, words, "3036") {
                rows.push(Slider(slider.label, 0.0));
            }
        }
        if visibility::shown(vintage::INKS_VISIBILITY)
            && allow(area == Area::Overview, "Main colors", "accent structure highlights neon", "3036") {
            rows.push(NeonInks);
        }
        if visibility::shown(crate::synthwave::VISIBILITY) {
            if allow(area == Area::Overview, prefs::SYNTHWAVE.label, "playback pulse glow", "3036") {
                rows.push(Check(prefs::SYNTHWAVE.label, false));
            }
            if (s.synthwave.enabled || !query.is_empty())
                && allow(area == Area::Overview, prefs::SYNTHWAVE_SENSITIVITY.label, "playback pulse", "3036") {
                rows.push(Slider(prefs::SYNTHWAVE_SENSITIVITY.label, 0.0));
            }
        }
    }
    if !rows.is_empty() {
        groups.push(g("Featured appearance", rows));
    }
    if s.neon_3036 && visibility::shown(vintage::BACKGROUND_VISIBILITY) {
        let mut rows = Vec::new();
        let backgrounds = area == Area::Overview;
        if allow(backgrounds, vintage::BACKGROUND_TINT, "workspace panel tint color", "3036") {
            rows.push(BackgroundTints);
        }
        if allow(backgrounds || area == Area::Playlist, prefs::BACKGROUND_LIGHT.label,
            "playlist grid darken workspace panel color", "3036") {
            rows.push(Slider(prefs::BACKGROUND_LIGHT.label, 0.0));
        }
        if allow(backgrounds || area == Area::Toolbar, prefs::HEADER_LIGHT.label,
            "toolbar background lighter title bar", "3036") {
            rows.push(Slider(prefs::HEADER_LIGHT.label, 0.0));
        }
        if !rows.is_empty() {
            rows.push(txt("Applies to 3036 throughout the workspace."));
            if backgrounds && query.is_empty() { rows.push(Buttons(vec![(vintage::RESET_BACKGROUNDS, 154.0)])); }
            groups.push(g("3036 backgrounds", rows));
        }
    }
    if !s.vintage_2005 && visibility::shown(crate::rack_step_colors::VISIBILITY)
        && allow(area == Area::Rack, "Enabled step colors", "active lit on odd even beat sequencer", "Channel Rack") {
        groups.push(g("Enabled step colors", vec![Row::EnabledStepColors]));
    }
    if s.neon_3036 && allow(matches!(area, Area::Overview | Area::Rack), "Step colors", "even odd channel rack", "3036") {
        groups.push(g("Channel Rack steps", vec![ThemeSteps]));
    }
    let mut shared = Vec::new();
    if visibility::shown(prefs::PLAYLIST_SCROLLBAR_STYLE_VISIBILITY)
        && allow(area == Area::Playlist, prefs::PLAYLIST_SCROLLBAR_STYLE.label, "overview scrollbar", "Playlist") {
        let style = &prefs::PLAYLIST_SCROLLBAR_STYLE;
        shared.push(combo(prefs::choice(style), 154.0, style.label));
    }
    if visibility::shown(crate::theme_adjust::PLAYLIST_BRIGHTNESS_VISIBILITY)
        && allow(area == Area::Playlist, "Playlist clip brightness", "darken clips", "Playlist") {
        shared.push(Row::PlaylistBrightness);
    }
    if !shared.is_empty() { groups.push(g("Playlist display", shared)); }
    if s.featured_palette().is_none()
        && allow(area == Area::Mixer, prefs::MIXER_STYLE.label, "finish original clean modern analog", "Mixer")
    {
        groups.push(g("Mixer style", vec![mixer_style(s)]));
    }
    let separator_width = &prefs::MIXER_SEPARATOR_WIDTH;
    if !s.vintage_2005 && visibility::shown(prefs::MIXER_SEPARATOR_WIDTH_VISIBILITY)
        && allow(area == Area::Mixer, separator_width.label, "section divider compact thickness width", "Mixer separators")
    {
        groups.push(g("Mixer separators", vec![
            combo(prefs::choice(separator_width), 145.0, separator_width.label),
            Slider(prefs::SEPARATOR_EXTRA.label, 0.0),
        ]));
    }
    if visibility::shown(crate::mixer::HEADER_APPEARANCE_VISIBILITY) {
        let rows: Vec<_> = [&prefs::MIXER_PLAYLIST_BUTTON, &prefs::MIXER_ASSISTANT_BUTTON, &prefs::MIXER_CONSOLE_BUTTON]
            .into_iter()
            .filter(|option| allow(area == Area::Mixer, option.label, "label icon header", "Mixer buttons"))
            .map(|option| combo(prefs::choice(option), 130.0, option.label))
            .collect();
        if !rows.is_empty() { groups.push(g("Mixer buttons", rows)); }
    }
    use crate::mixer::{CONSOLE_ACTIVITY_VISIBILITY, meter_appearance as meters};
    let section = meters::SECTION;
    let mut rows = Vec::new();
    for (label, key, words) in [
        ("Full Mixer fader peak meters", meters::FADER_PEAK, "stereo level fader show hide"),
        ("Console activity indicators", CONSOLE_ACTIVITY_VISIBILITY, "console more activity light amber orange show hide"),
    ] {
        if allow(area == Area::Mixer, label, words, section) {
            rows.push(Row::VisibilityToggle(label, key));
        }
    }
    for option in [&meters::FULL_STYLE, &meters::TRADITIONAL_STYLE] {
        if allow(area == Area::Mixer, option.label, "console activity mini meter dot LEDs", section) {
            rows.push(combo(prefs::choice(option), 145.0, option.label));
        }
    }
    if allow(area == Area::Mixer, "Console activity color", "full traditional color amber orange lights", section) {
        rows.push(Row::ConsoleActivityColors);
    }
    if !rows.is_empty() { groups.push(g(section, rows)); }
    groups
}

fn edits(rows: impl IntoIterator<Item = Edit>) -> Vec<Row> {
    rows.into_iter().map(Row::ThemeEditor).collect()
}

fn section_rows(title: &str, rows: impl IntoIterator<Item = Edit>) -> Vec<Row> {
    let note = match title {
        theme::TYPE => "Sizes add or subtract pixels. Inherit follows Workspace. Choose 0 for the original size.",
        theme::WINDOWS => "Mix window details without changing your layout. Inherit keeps your existing style.",
        theme::MIX => "Blend from 0% (base) to 100% (featured). Your own swatches take priority.",
        theme::DETAILS => "Enter percentages from 0 to 100. Hover and wallpaper brightness go up to 200%.",
        _ => return edits(rows),
    };
    std::iter::once(txt(note)).chain(edits(rows)).collect()
}

fn skin_tiles(s: &State) -> Group {
    g("Skins", vec![Row::Tiles(TileList::Skins, os_theme::Design::ALL.iter().map(|d| d.name().into()).collect(), s.settings.skin)])
}

fn theme_tiles(s: &State) -> Group {
    let st = &s.settings;
    g("Themes", vec![Row::Tiles(TileList::Themes, st.themes.iter().map(|(name, _)| name.clone()).collect(), st.preset)])
}

/// The Mixer style combo: the finish of the applied theme, else the program setting as the mixer shows it.
fn mixer_style(s: &State) -> Row {
    let text = s.fl_text.as_deref().and_then(|text| os_theme::fl::get_key(text, crate::mixer_skin::FINISH))
        .filter(|value| crate::mixer_skin::Scope::ALL.iter().any(|scope| scope.label() == *value))
        .unwrap_or_else(|| prefs::MIXER_STYLE.choices[crate::views::mixer::style_index(s.studio)]);
    combo(text, 170.0, prefs::MIXER_STYLE.label)
}

/// The four Standard section buttons, at the top of the Overview.
fn standard_customize(s: &State) -> Option<Group> {
    visibility::shown(theme::CUSTOM_VISIBILITY).then(|| {
        g("Customize Standard", vec![
            Row::Buttons(vec![(theme::WINDOWS, 132.), (theme::TYPE, 143.), (theme::MIX, 130.), (theme::DETAILS, 132.)]),
        ])
    })
}

/// The skins, the themes, the editors, the mixer's look and the quick adjustments.
fn first(s: &State) -> Vec<Group> {
    let mut groups = vec![skin_tiles(s), theme_tiles(s)];
    // The editors are always reachable. Some of their sections are optional
    // and can be hidden from the Visibility page, but the buttons that open
    // them must not disappear with those sections.
    let mut editors = vec![Row::Buttons(vec![
        (theme::OPEN, 160.0),
        (crate::mixer_skin::OPEN, 166.0),
        (crate::theme_identity::OPEN, 120.0),
        (theme::EXPORT, 110.0),
    ])];
    if visibility::shown(theme::QUICK_COLORS_VISIBILITY) {
        editors.push(Row::Buttons(vec![
            (theme::MIXER_COLORS_OPEN, 176.0),
            (theme::PLAYLIST_COLORS_OPEN, 150.0),
            (theme::SETTINGS_COLORS_OPEN, 134.0),
        ]));
    }
    let traditional: Vec<_> = [(theme::INSERT_VISIBILITY, theme::INSERT_OPEN),
        (theme::METER_VISIBILITY, theme::METER_OPEN)]
        .into_iter().filter(|(shown, _)| visibility::shown(shown))
        .map(|(_, open)| (open, 186.0)).collect();
    if !traditional.is_empty() { editors.push(Row::Buttons(traditional)); }
    if visibility::shown(theme::RECORD_LIGHT_VISIBILITY) {
        editors.push(Row::Buttons(vec![
            (theme::PLAYLIST_RECORD_OPEN, 219.0),
            (theme::MIXER_RECORD_OPEN, 266.0),
        ]));
    }
    editors.push(Row::Buttons(vec![
        ("Load theme...", 112.0), ("Reset", 74.0),
        (super::SAVE_PRESET, 112.0),
    ]));
    groups.push(g("Customize", editors));
    groups.extend(standard_customize(s));
    let mut looks = vec![mixer_style(s)];
    if visibility::shown(prefs::PLAYLIST_SCROLLBAR_STYLE_VISIBILITY) {
        let style = &prefs::PLAYLIST_SCROLLBAR_STYLE;
        looks.push(combo(prefs::choice(style), 154.0, style.label));
    }
    groups.push(g("Mixer and Playlist", looks));
    groups.push(gf("Adjustments", false, vec![Row::ThemeKnobs]));
    groups
}

fn available(s: &State, row: Edit) -> bool {
    if s.vintage_2005 || s.graphite { return false; }
    !s.neon_3036 || matches!(row, Edit::Color("mixer_separator"))
}

fn common(s: &State, area: Area) -> Vec<Edit> {
    if !visibility::shown(theme::QUICK_COLORS_VISIBILITY) { return Vec::new(); }
    area.common().iter().copied().filter(|&key| theme::color_shown(key))
        .map(Edit::Color).filter(|&row| available(s, row)).collect()
}

pub fn page(s: &State) -> Vec<Group> {
    let st = &s.settings;
    let area = st.appearance_area;
    let edit = st.advanced_theme.as_ref();
    let query = edit.map_or("", |edit| edit.query.text.trim());
    if let Some(key) = edit.and_then(|edit| edit.target) {
        let controls = if area == Area::Playlist { grid_controls(area, "") } else { None };
        let rows = if controls.is_some() { edits([Edit::Color(key)]) }
            else { edits([Edit::AreaPreview(area), Edit::Color(key)]) };
        return controls.into_iter().chain([g(area.label(), rows)]).collect();
    }
    let grid = grid_controls(area, query);
    let has_grid = grid.is_some();
    let mut groups: Vec<_> = grid.into_iter().chain(profile(s, area, query)).collect();
    let featured = s.featured_palette().is_some();
    if theme::tools::visible(s) && (if query.is_empty() { area == Area::Overview }
        else { theme::search_matches(query,"Favorites quick slots compare before after contrast", "copy paste lock colors",theme::TOOLS) }) {
        groups.insert(0,g(theme::TOOLS,edits([Edit::Tools])));
    }
    if visibility::shown(prefs::CONTROL_SPEED_VISIBILITY)
        && ((query.is_empty() && matches!(area, Area::Overview | Area::Interface))
            || (!query.is_empty() && theme::search_matches(query, "Control sensitivity drag wheel speed",
                "knobs faders sliders mouse turning", "Interface")))
    {
        groups.insert(0, g("Control sensitivity", vec![
            Row::Slider(prefs::CONTROL_DRAG.label, 0.0),
            Row::Slider(prefs::CONTROL_WHEEL.label, 0.0),
        ]));
    }
    if !query.is_empty() {
        let edit = edit.expect("search session");
        let mut inactive = false;
        for (title, rows) in &edit.groups {
            let controls: Vec<_> = rows.iter().copied().filter(|&row| available(s, row)).collect();
            if !controls.is_empty() { groups.push(g(title, section_rows(title, controls))); }
            inactive |= featured && rows.iter().any(|&row| matches!(row, Edit::Color(_) | Edit::Style(_)) && !available(s, row));
        }
        if !featured && theme::search_matches(query, "Interface font icons cursors", "typography text pointer", "Interface") {
            groups.push(g("Interface", vec![Row::Buttons(vec![(crate::theme_identity::OPEN, 138.0)])]));
        }
        if !featured && theme::search_matches(query, "Mixer skin designer", "custom artwork fader knobs buttons meters", "Mixer") {
            groups.push(g("Mixer Skin Designer", vec![Row::Buttons(vec![(crate::mixer_skin::OPEN, 166.0)])]));
        }
        if !featured && theme::search_matches(query, "Import export save theme", "load flstheme preset file", "Theme files") {
            groups.push(files());
        }
        if inactive {
            groups.push(g("Standard theme settings", vec![txt("The featured appearance supplies these colors and styles."), Row::Buttons(vec![(STANDARD, 148.0)])]));
        }
        if groups.is_empty() {
            groups.push(g("Search", vec![txt("No settings match. Try an area or control name.")]));
        }
        return groups;
    }
    if area == Area::Overview {
        if !featured {
            // Skins and themes stay at the top; editor buttons and adjustments follow them.
            groups.splice(0..0, first(s));
        }
        let colors = common(s, area);
        if !colors.is_empty() {
            groups.push(g("Common changes", edits(std::iter::once(Edit::Preview).chain(colors))));
        }
        if s.settings.unreadable.is_some() {
            groups.push(g("", vec![Row::ThemeWarn]));
        }
        return groups;
    }
    if area == Area::Files {
        if featured {
            groups.push(g("Standard themes", vec![txt("Theme files store the standard appearance."), Row::Buttons(vec![(STANDARD, 148.0)])]));
        } else {
            groups.insert(0, files());
            groups.push(skin_tiles(s));
            groups.push(theme_tiles(s));
        }
        return groups;
    }
    let colors = common(s, area);
    let mut rows = if colors.is_empty() { Vec::new() }
        else { edits((!has_grid).then_some(Edit::AreaPreview(area)).into_iter().chain(colors.iter().copied())) };
    if area == Area::Mixer && !featured {
        rows.push(Row::Buttons(vec![(crate::mixer_skin::OPEN, 166.0)]));
    }
    if area == Area::Interface && !featured {
        rows.push(Row::Buttons(vec![(crate::theme_identity::OPEN, 138.0)]));
    }
    if !rows.is_empty() {
        groups.push(g(area.label(), rows));
    }
    if featured {
        groups.push(g("Standard theme settings", vec![txt("The featured appearance supplies this area's other colors and styles."),
            Row::Buttons(vec![(STANDARD, 148.0)])]));
    } else {
        let all;
        let source = if let Some(edit) = edit { &edit.groups } else {
            all = theme::groups("");
            &all
        };
        for (title, rows) in source.iter().filter(|(title, _)| area.includes(title)) {
            let rows = rows.iter().copied().filter(|row| !matches!(row, Edit::Color(key)
                if colors.iter().any(|color| matches!(color, Edit::Color(common) if common == key))));
            let title = if *title == area.label() { "Advanced" } else { title };
            groups.push(gf(title, !theme::CUSTOM_SECTIONS.contains(&title), section_rows(title, rows)));
        }
        if area == Area::Playlist {
            groups.push(gf("Clip color options", true, vec![Row::Check(super::NOTE_COLORS_CHECK, s.fl_theme().override_clips)]));
        }
    }
    groups
}

fn files() -> Group {
    g("Theme files", vec![Row::Buttons(vec![("Load theme...", 112.0), (theme::EXPORT, 116.0),
        (theme::WALLPAPER, 140.0), (theme::CLEAR_WALLPAPER, 112.0)]),
        Row::Buttons(vec![("Reset", 74.0)])])
}
