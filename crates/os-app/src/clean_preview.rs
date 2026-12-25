// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Approved ML Clean defaults and opt-in native appearance previews for Development.
use std::{
    collections::BTreeMap,
    io::Read,
    path::PathBuf,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

use os_theme::{Color, Palette};
use serde::Deserialize;

use crate::app::{App, State, Win};

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PreviewMixerLayout {
    Full,
    Traditional,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Design {
    colors: BTreeMap<String, String>,
    mixer_layout: Option<PreviewMixerLayout>,
    piano_roll: bool,
    pub mixer_strip_width: Option<f32>,
    pub mixer_stereo_knob_radius: Option<f32>,
    pub mixer_header_font: Option<u16>,
    pub consistent_typography: Option<bool>,
    pub playlist_header_width: Option<f32>,
    pub playlist_header_flush: bool,
    mixer_fraction: Option<f32>,
}

impl Design {
    fn build_palette(&self) -> Result<Palette, String> {
        if self.mixer_strip_width.is_some_and(|v| !(36.0..=132.0).contains(&v))
            || self.mixer_stereo_knob_radius.is_some_and(|v| !(5.0..=13.0).contains(&v))
            || self.mixer_header_font.is_some_and(|v| !(8..=18).contains(&v))
            || self.playlist_header_width.is_some_and(|v| !(98.0..=240.0).contains(&v))
            || self.mixer_fraction.is_some_and(|v| !(0.3..=0.7).contains(&v))
        {
            return Err("A preview dimension is out of range".into());
        }

        let mut palette = graphite_palette().clone();
        for (name, value) in &self.colors {
            let token = palette.get_mut(name).ok_or_else(|| format!("Unknown color: {name}"))?;
            *token = Color::parse(value).ok_or_else(|| format!("Invalid color for {name}: {value}"))?;
        }
        Ok(palette)
    }

    fn fraction(&self) -> f32 {
        self.mixer_fraction.unwrap_or(0.5)
    }
}

pub(crate) const COLOR_KEYS: [&str; 2] = ["appearance_clean_highlight", "appearance_clean_skin"];
pub(crate) const COLOR_LABELS: [&str; 2] = ["Highlight color", "Skin color"];
pub(crate) const COLORS_VISIBLE: &str = "visible_clean_colors";

pub(crate) fn profile_palette(base: &Palette) -> Arc<Palette> {
    let [highlight, skin] = COLOR_KEYS.map(|key| crate::settings_file::get(key).and_then(|s| Color::parse(&s)));
    let mut p = os_theme::design::graphite_colors(base, highlight, skin);
    if let Some(ink) = highlight {
        let text = crate::theme_library::track_label_ink(base.active_button_text, ink);
        for c in [&mut p.active_button_text, &mut p.on_glyph, &mut p.pill_text,
                  &mut p.settings_tab_selected_text, &mut p.playlist_bar_selected_text,
                  &mut p.mixer_channel_number_selected, &mut p.note_text, &mut p.note_sel_text] { *c = text; }
    }
    Arc::new(p)
}

impl App {
    pub(crate) fn refresh_clean_colors(&mut self) {
        let base = self.state.clean_preview.as_ref().map(|p| p.palette.as_ref()).unwrap_or(graphite_palette());
        self.state.clean_colors = profile_palette(base);
        if self.state.graphite && !self.state.ml_smooth && !self.state.ml_clear && !self.state.fl_aero { os_theme::set_current(&self.state.clean_colors); }
        self.invalidate();
    }

    pub(crate) fn set_clean_color(&mut self, i: usize, color: Option<Color>) {
        let value = color.map(|c| format!("#{:02x}{:02x}{:02x}", c.r,c.g,c.b)).unwrap_or_default();
        crate::settings_file::write(COLOR_KEYS[i], &value);
        self.refresh_clean_colors();
    }
}

pub(crate) struct Preview {
    path: PathBuf,
    next_check: Instant,
    last_text: Option<String>,
    design: Design,
    pub palette: Arc<Palette>,
    layout_pending: bool,
}

impl Preview {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            next_check: Instant::now(),
            last_text: None,
            design: Design::default(),
            palette: Arc::new(graphite_palette().clone()),
            layout_pending: true,
        }
    }

    fn read(&mut self) -> Option<Result<(), String>> {
        const MAX_BYTES: u64 = 32 * 1024;
        let mut text = String::new();
        std::fs::File::open(&self.path).ok()?.take(MAX_BYTES + 1).read_to_string(&mut text).ok()?;
        if self.last_text.as_ref() == Some(&text) {
            return None;
        }
        let result = if text.len() as u64 > MAX_BYTES {
            Err("The live design exceeds 32 KiB".into())
        } else {
            self.update(text.trim_start_matches('\u{feff}'))
        };
        self.last_text = Some(text);
        Some(result)
    }

    fn update(&mut self, text: &str) -> Result<(), String> {
        let design: Design = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let palette = design.build_palette()?;
        self.layout_pending |= self.design.fraction() != design.fraction() || self.design.piano_roll != design.piano_roll;
        self.design = design;
        self.palette = Arc::new(palette);
        Ok(())
    }
}

static DEVELOPMENT_CLEAN: LazyLock<Option<(Design, Palette)>> = LazyLock::new(|| {
    os_paths::is_development_build().then(|| {
        let design = Design { playlist_header_flush: true, ..Design::default() };
        (design, clean_palette())
    })
});

/// Shared by the installed theme and the live preview, before profile color overrides.
fn clean_palette() -> Palette {
    let header = Color::rgb(0x494642);
    let panel = Color::rgb(0x393735);
    let strip = Color::rgb(0x3f3d3b);
    let sidebar = Color::rgb(0x323130);
    let inset = Color::rgb(0x2d2c2b);
    let rim = Color::rgb(0x1d1c1c);
    let well = Color::rgb(0x242323);
    let control = Color::rgb(0x504d4a);
    let hover = Color::rgb(0x696560);
    let upper_edge = Color::rgb(0x595653);
    Palette {
        toolbar: header,
        menu_panel: header,
        window_title: header,
        window_title_float: header,
        playlist_bar_face: header,
        playlist_bar_divider: header,
        mixer_channel_header: header,
        track_header: header,
        window_body: panel,
        rack_inset: panel,
        settings_group_face: panel,
        news_panel: panel,
        mixer_strip: strip,
        mixer_plate: strip,
        browser_list: sidebar,
        picker: sidebar,
        mixer_panel: sidebar,
        inspector_panel: sidebar,
        menu_drop: sidebar,
        menu_pop: sidebar,
        mixer_bg: sidebar,
        browser_tabs: inset,
        browser_footer: inset,
        ruler: inset,
        sunken: inset,
        time_panel: inset,
        rack_row_box: inset,
        mixer_strip_dark: inset,
        slot: inset,
        workspace: rim,
        window_border: rim,
        rack_control_border: rim,
        splitter_dark: rim,
        knob_track: rim,
        grid: well,
        trad_meter_well: well,
        button: control,
        playlist_bar_button: control,
        name_button_sel: hover,
        button_hi: hover,
        playlist_bar_hover: hover,
        window_title_hi: upper_edge,
        browser_title: upper_edge,
        toolbar_edge: upper_edge,
        name_button: Color::rgb(0x4c4946),
        grid_alt: Color::rgb(0x292828),
        grid_gap: Color::rgb(0x202020),
        grid_bar: Color::rgb(0x343232),
        pr_row: Color::rgb(0x302e2e),
        pr_row_black: Color::rgb(0x282727),
        pr_bar: Color::rgb(0x4c4948),
        trad_meter_ticks: Color::rgb(0x423f3e),
        overview: Color::rgb(0x423f3e),
        fader_handle: Color::rgb(0xadaaa5),
        ..os_theme::design::graphite().clone()
    }
}

pub(crate) fn graphite_palette() -> &'static Palette {
    DEVELOPMENT_CLEAN.as_ref().map_or_else(os_theme::design::graphite, |(_, palette)| palette)
}

pub(crate) fn design(s: &State) -> Option<&Design> {
    static SMOOTH: LazyLock<Design> = LazyLock::new(|| Design {
        playlist_header_flush: true,
        playlist_header_width: Some(170.0),
        mixer_header_font: Some(12),
        mixer_stereo_knob_radius: Some(9.0),
        ..Design::default()
    });
    static CLEAR: LazyLock<Design> = LazyLock::new(|| Design {
        playlist_header_flush: true,
        playlist_header_width: Some(156.0),
        mixer_header_font: Some(12),
        mixer_stereo_knob_radius: Some(8.5),
        consistent_typography: Some(true),
        ..Design::default()
    });
    if s.ml_clear || s.fl_aero { return Some(&CLEAR); }
    if s.ml_smooth { return Some(&SMOOTH); }
    if !s.graphite {
        return None;
    }
    s.clean_preview.as_ref().map(|preview| &preview.design)
        .or_else(|| DEVELOPMENT_CLEAN.as_ref().map(|(design, _)| design))
}

/// Keep the highlight distinct even when the original note or clip already uses the accent.
pub(crate) fn selection_face(accent: Color, base: Color) -> Color {
    let highlight = accent.mix(Color::rgb(0xffffff), 0.52);
    os_theme::fl::readable(highlight, base, 0.32)
}

/// Keep a selected clip recognizable by its track hue, including pale custom colors.
pub(crate) fn selected_clip_face(base: Color) -> Color {
    let (hue, saturation, lightness) = base.hsl();
    let selected = if lightness <= 0.72 { lightness + 0.25 } else { lightness - 0.30 };
    Color::from_hsl_pub(hue, saturation * 0.88, selected, base.a)
}

pub(crate) fn start_from_environment(app: &mut App) {
    if !os_paths::is_development_build() {
        return;
    }
    let Some(path) = std::env::var_os("ML_STUDIO_LIVE_PREVIEW_DESIGN").map(PathBuf::from) else { return };
    app.start_clean_preview(path);
}

impl App {
    fn start_clean_preview(&mut self, path: PathBuf) {
        use crate::views::settings::SAct;
        if !self.state.graphite || self.state.ml_smooth || self.state.ml_clear || self.state.fl_aero {
            self.act(crate::app::Action::Settings(SAct::Check(crate::vintage::GRAPHITE_LABEL)));
        }
        self.state.clean_preview = Some(Box::new(Preview::new(path)));
        self.state.native_detached.retain(|win| !matches!(win, Win::Mixer | Win::Playlist));
        self.state.playlist.attached = None;
        let layout = crate::mixer::TRADITIONAL + self.state.mixer.traditional_layout;
        crate::mixer::set_regular_layout(&mut self.state, layout);
        poll(self, Instant::now());
    }
}

pub(crate) fn poll(app: &mut App, now: Instant) {
    let Some(preview) = app.state.clean_preview.as_mut() else { return };
    if now < preview.next_check {
        return;
    }
    preview.next_check = now + Duration::from_millis(250);
    let previous_layout = preview.design.mixer_layout;
    let Some(result) = preview.read() else { return };
    let status = match result {
        Ok(()) => {
            app.state.clean_colors = profile_palette(&preview.palette);
            if app.state.graphite && !app.state.ml_smooth && !app.state.ml_clear && !app.state.fl_aero { os_theme::set_current(&app.state.clean_colors); }
            let layout = preview.design.mixer_layout;
            if layout != previous_layout {
                let mode = match layout.unwrap_or(PreviewMixerLayout::Traditional) {
                    PreviewMixerLayout::Full => crate::mixer::WIDE,
                    PreviewMixerLayout::Traditional => crate::mixer::TRADITIONAL + app.state.mixer.traditional_layout,
                };
                crate::mixer::set_regular_layout(&mut app.state, mode);
            }
            app.invalidate();
            "applied".to_owned()
        }
        Err(error) => format!("Retained the previous design: {error}"),
    };
    if let Some(path) = os_paths::user_file("live-preview-status.txt") {
        let _ = std::fs::write(path, format!("pid={}\n{status}\n", std::process::id()));
    }
}

pub(crate) fn apply_layout(state: &mut State) {
    if state.ml_smooth || state.ml_clear || state.fl_aero || state.native_view.is_some() || !state.clean_preview.as_ref().is_some_and(|p| p.layout_pending) {
        return;
    }
    let work = state.work_rect();
    if work.w <= 0.0 || work.h <= 0.0 {
        return;
    }
    let Some(preview) = state.clean_preview.as_mut() else { return };
    let fraction = preview.design.fraction();
    let piano_roll = preview.design.piano_roll;
    preview.layout_pending = false;
    state.hide(Win::ChannelRack);
    crate::layout::apply_mixer_playlist_geometry(state, work, false, fraction);
    if piano_roll {
        state.native_detached.retain(|win| *win != Win::PianoRoll);
        let pane = &mut state.wins[Win::PianoRoll.slot().unwrap()];
        pane.maxed = true;
        pane.mini = false;
        state.raise(Win::PianoRoll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_pitch_labels_default_off_and_toggle_from_view() {
        use crate::{piano_tools::{self, NCmd}, views::piano::{PITCH_LABELS_VISIBILITY, pitch_labels_shown}};
        let mut app = App::new(None);
        let path = std::env::temp_dir().join(format!("ml-clean-note-labels-{}.json", std::process::id()));
        std::fs::write(&path, "{}").unwrap();
        app.start_clean_preview(path.clone());
        app.state.graphite = true;
        assert!(design(&app.state).is_some());
        let labels_in_view = |app: &App| {
            piano_tools::default_options_menu(&app.state, 0., 0.).items.into_iter()
                .find(|item| item.label == "View").unwrap().children.into_iter()
                .find(|item| item.label == "Pitch labels inside notes").unwrap().mark
        };
        assert!(!pitch_labels_shown(&app.state));
        assert_eq!(labels_in_view(&app), crate::playlist::Mark::Check(false));
        piano_tools::run(&mut app, NCmd::View(PITCH_LABELS_VISIBILITY));
        assert!(pitch_labels_shown(&app.state));
        assert_eq!(labels_in_view(&app), crate::playlist::Mark::Check(true));
        piano_tools::run(&mut app, NCmd::View(PITCH_LABELS_VISIBILITY));
        assert!(!pitch_labels_shown(&app.state));
        app.state.graphite = false;
        assert!(pitch_labels_shown(&app.state));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn clean_selection_distinguishes_dark_light_and_accent_faces() {
        let accent = Color::rgb(0x398ed1);
        for base in [Color::rgb(0x282828), Color::rgb(0xf4d872), accent] {
            let selected = selection_face(accent, base);
            assert!((selected.hsl().2 - base.hsl().2).abs() >= 0.31);
        }
    }

    #[test]
    fn clean_clip_selection_retains_the_track_hue() {
        for base in [0x254930, 0x84bf78, 0x65a9d8, 0xd98099, 0xf1dfb8].map(Color::rgb) {
            let (hue, _, lightness) = base.hsl();
            let (selected_hue, _, selected_lightness) = selected_clip_face(base).hsl();
            assert!((selected_lightness - lightness).abs() >= 0.24);
            assert!((selected_hue - hue).abs() < 3.0);
        }
    }

    #[test]
    fn approved_clean_uses_the_normal_development_theme_path() {
        use crate::{app::Action, views::settings::SAct};
        let mut app = App::new(None);
        assert!(app.state.clean_preview.is_none());
        app.state.graphite = false;
        app.act(Action::Settings(SAct::Check(crate::vintage::GRAPHITE_LABEL)));
        let mut canvas = os_ui::Canvas::new(1920, 1080, 1.25).unwrap();
        app.paint(&mut canvas, None);
        assert!(canvas.graphite);
        assert!(app.state.clean_preview.is_none());
        let approved = design(&app.state);
        let development = os_paths::is_development_build();
        assert_eq!(approved.is_some(), development);
        if let Some(design) = approved {
            assert!(design.playlist_header_flush);
            let palette = app.state.featured_palette().unwrap();
            assert_eq!(palette.playlist_bar_divider, palette.playlist_bar_face);
            assert!(palette.grid.hsl().2 < palette.mixer_strip.hsl().2);
            assert!(palette.mixer_strip.hsl().2 < palette.window_title.hsl().2);
            assert_ne!(canvas.text_width(os_ui::Font::new(12), "Arrangement"), 0.0);
            assert_eq!(canvas.text_width(os_ui::Font::new(11), "Arrangement"),
                canvas.text_width(os_ui::Font::new(12), "Arrangement"));
        }
        app.act(Action::Settings(SAct::Check(crate::vintage::GRAPHITE_LABEL)));
        assert!(design(&app.state).is_none());
    }

    #[test]
    fn native_preview_reloads_palette_and_geometry_without_restarting() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("live-design.json");
        std::fs::write(&path, "{}").unwrap();
        let mut app = App::new(None);
        app.state.graphite = true;
        app.start_clean_preview(path.clone());
        let mut canvas = os_ui::Canvas::new(1920, 1080, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let work = app.state.work_rect();
        let mixer = app.state.win_rect(Win::Mixer);
        let playlist = app.state.win_rect(Win::Playlist);
        assert!(crate::mixer::traditional(&app.state));
        assert!((mixer.y - work.y).abs() < 0.01);
        assert!((mixer.bottom() - playlist.y).abs() < 0.01);
        assert!((playlist.bottom() - work.bottom()).abs() < 0.01);
        assert!((mixer.h - playlist.h).abs() <= 1.0);
        for window in [Win::Mixer, Win::Playlist] {
            assert!(app.hits.iter().any(|hit| hit.win == Some(window)));
        }
        let stock_width = crate::views::mixer::strip_width(&app.state);
        let stock_grid = app.state.featured_palette().unwrap().grid;
        let _ = app.take_damage();

        let changed = r##"{"colors":{"grid":"#305842"},"mixer_strip_width":58,"mixer_header_font":14,"playlist_header_width":160,"mixer_fraction":0.55}"##;
        std::fs::write(&path, changed).unwrap();
        let now = Instant::now() + Duration::from_secs(1);
        poll(&mut app, now);
        assert!(matches!(app.take_damage(), Some(None)));
        app.paint(&mut canvas, None);
        assert_eq!(app.state.featured_palette().unwrap().grid, Color::rgb(0x305842));
        assert_eq!(crate::views::mixer::strip_width(&app.state), 58.0);
        assert_eq!(design(&app.state).unwrap().mixer_header_font, Some(14));
        assert_eq!(app.state.win_rect(Win::Mixer).h, (work.h * 0.55).round());

        std::fs::write(&path, r#"{"mixer_strip_width":900}"#).unwrap();
        poll(&mut app, now + Duration::from_secs(1));
        assert_eq!(crate::views::mixer::strip_width(&app.state), 58.0);
        assert_eq!(app.state.featured_palette().unwrap().grid, Color::rgb(0x305842));

        std::fs::write(&path, "{}").unwrap();
        poll(&mut app, now + Duration::from_secs(2));
        app.paint(&mut canvas, None);
        assert_eq!(crate::views::mixer::strip_width(&app.state), stock_width);
        assert_eq!(app.state.featured_palette().unwrap().grid, stock_grid);
        assert_eq!(app.state.win_rect(Win::Mixer), mixer);
    }

    #[test]
    fn playlist_header_flush_joins_regions_and_keeps_track_height_drag() {
        use crate::app::Action;
        use crate::views::playlist;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("live-design.json");
        std::fs::write(&path, r#"{"playlist_header_flush":true}"#).unwrap();
        let mut app = App::new(None);
        app.state.graphite = true;
        app.start_clean_preview(path);
        let mut canvas = os_ui::Canvas::new(2400, 1350, 1.25).unwrap();
        for small in [false, true] {
            crate::prefs::set_check(&crate::prefs::SMALL_SCROLLBARS, small);
            app.paint(&mut canvas, None);
            let grid = playlist::grid_of(&app.state).unwrap();
            let parts = playlist::scroll_parts(&app.state, grid);
            let zoom = app.hits.iter().find(|hit| hit.action == Action::PlTrackZoom).unwrap().rect;
            let near = |a: f32, b: f32| (a - b).abs() < 0.01;
            assert!(near(parts.overview.bottom(), parts.ruler.y));
            let timeline_bottom = parts.lane.or(parts.scoring).map_or(grid.y, |lane| lane.y);
            assert!(near(parts.ruler.bottom(), timeline_bottom));
            assert!(near(parts.overview.right(), zoom.x));
            assert!(near(parts.overview.y, zoom.y));
            assert!(near(parts.ruler.bottom(), zoom.bottom()));
            let old = app.state.playlist.row_h;
            app.mouse_move(zoom.cx(), zoom.y + 3.0);
            assert_eq!(app.cursor(), crate::app::Cursor::NsResize);
            app.mouse_down();
            app.mouse_move(zoom.cx(), zoom.y - 32.0);
            app.mouse_up();
            assert!(app.state.playlist.row_h > old);
        }
    }


    #[test]
    fn full_preview_centers_meter_frames_and_reloads_the_mixer_layout() {
        use crate::{app::Action, mixer::MHit};

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("live-design.json");
        std::fs::write(&path, r#"{"mixer_layout":"full"}"#).unwrap();
        let mut app = App::new(None);
        app.state.graphite = true;
        app.start_clean_preview(path.clone());
        assert_eq!(crate::mixer::view(&app.state), crate::mixer::WIDE);
        let frame = app.state.featured_palette().unwrap().splitter_dark;

        for scale in [1.0, 1.25, 1.5] {
            let mut canvas = os_ui::Canvas::new(2400, 1400, scale).unwrap();
            app.paint(&mut canvas, None);
            let meter = app.hits.iter().find(|hit| hit.action == Action::Mix(MHit::Meter(0))).unwrap().rect;
            let left = (meter.x * scale).round() as usize;
            let right = (meter.right() * scale).round() as usize - 1;
            let top = (meter.y * scale).round() as usize;
            let pixel = |x, y| {
                let offset = (y * 2400 + x) * 4;
                &canvas.pixmap.data()[offset..offset + 3]
            };
            let ink = [frame.r, frame.g, frame.b];
            assert_eq!(pixel(left, top + 2), ink);
            assert_eq!(pixel(right, top + 2), ink);
            assert_eq!(pixel(left + 1, top + 2), pixel(right - 1, top + 2));
            assert_ne!(pixel(left + 1, top + 2), ink);
        }

        std::fs::write(path, r#"{"mixer_layout":"traditional"}"#).unwrap();
        poll(&mut app, Instant::now() + Duration::from_secs(1));
        assert!(crate::mixer::traditional(&app.state));
    }


    #[test]
    fn clean_piano_scrollbar_has_one_outer_pixel_at_each_display_scale() {
        use crate::app::Scroll;
        let mut app = App::new(None);
        let temp = tempfile::tempdir().unwrap();
        let design = temp.path().join("live-design.json");
        std::fs::write(&design, r#"{"piano_roll":true}"#).unwrap();
        app.start_clean_preview(design);
        for scale in [1., 1.25, 1.5, 2.] {
            let mut canvas = os_ui::Canvas::new((1400. * scale) as u32, (800. * scale) as u32, scale).unwrap();
            app.paint(&mut canvas, None);
            for maxed in [false, true] {
                let win = &mut app.state.wins[Win::PianoRoll.slot().unwrap()];
                win.maxed = maxed;
                win.rect = os_ui::Rect::new(240.5, 125.5, 680., 410.);
                app.paint(&mut canvas, None);
                let rail = app.bars.iter().find(|b| b.target == Scroll::PianoY).unwrap().track;
                let edge = (rail.right() * scale).round() as u32 - u32::from(maxed);
                let y = (rail.cy() * scale) as u32;
                let color = app.state.clean_colors.splitter_dark;
                let at = |x| {
                    let p = canvas.pixmap.pixel(x, y).unwrap();
                    (p.red(), p.green(), p.blue())
                };
                assert_eq!(at(edge), (color.r,color.g,color.b), "scale {scale}, maxed {maxed}");
                assert_ne!(at(edge-1), at(edge));
                if edge+1 < canvas.pixmap.width() { assert_ne!(at(edge+1), at(edge)); }
                assert!(rail.w >= 12.);
            }
        }
    }

    #[test]
    fn piano_preview_aligns_color_controls_and_keeps_note_hits() {
        use crate::{app::Action, piano, piano_tools::NCmd};

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("live-design.json");
        std::fs::write(&path, r#"{"piano_roll":true}"#).unwrap();
        let mut app = App::new(None);
        app.state.graphite = true;
        *app.state.project = crate::app::test_project();
        app.state.selected_channel = 0;
        app.start_clean_preview(path.clone());
        let mut canvas = os_ui::Canvas::new(1920, 1100, 1.25).unwrap();
        app.paint(&mut canvas, None);
        assert!(app.state.is_max(Win::PianoRoll));

        let grid = crate::views::piano::grid_rect(&app.state);
        let geom = piano::Geom::new(&app.state, grid);
        let (low, high) = geom.visible_keys();
        let note = piano::add_note(&mut app.state, 0, 0, (low + high) / 2);
        app.paint(&mut canvas, None);
        let hit = |action| app.hits.iter().find(|hit| hit.action == action).unwrap().rect;
        let color = hit(Action::PianoCommand(NCmd::NoteColorMenu));
        let porta = hit(Action::PianoCommand(NCmd::DrawPorta));
        let slide = hit(Action::PianoCommand(NCmd::DrawSlide));
        assert_eq!(color.y, porta.y);
        assert_eq!(color.h, porta.h);
        assert_eq!(porta.h, slide.h);
        assert!(color.right() < porta.x && porta.bottom() < slide.y);
        assert!(grid.contains(hit(Action::PianoNote(note)).cx(), hit(Action::PianoNote(note)).cy()));

        std::fs::write(path, r#"{"piano_roll":false}"#).unwrap();
        poll(&mut app, Instant::now() + Duration::from_secs(1));
        app.paint(&mut canvas, None);
        assert!(!app.state.shown(Win::PianoRoll));
    }

}
