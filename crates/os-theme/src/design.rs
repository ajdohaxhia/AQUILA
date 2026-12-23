// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Skins: the shapes and base colours of a look over the same layout. A theme (`.flstheme`) colours whichever skin is
//! in use.
//!
//! `Citrus` (formerly Classic) is the measured default look. `Lemon` is AQUILA's own look: neutral greys, one
//! blue brand colour and rounded-square controls (knobs stay round). It re-colours every token and every
//! role-mapped literal (`Palette::s/a/h/tx/led`) through a `DesignMap` (a neutral lightness ramp plus key colours), sets
//! the tokens the map can't get right outright, and tells the widget kit which shape language to draw (`Style`). A
//! theme other than the stock Dark one is laid over Lemon's colours by a `Retint`.
// spec: ui/lemon-design.md

// This code is a part of L e m o n S t u d i o.

use crate::fl::{self, FlTheme};
use crate::{Color, Palette};

/// A skin: the look's shapes and base colours (Settings > Theme > Skins).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Design {
    /// The measured default look (named Classic before 2026-10-17).
    #[default]
    Citrus,
    /// AQUILA's own look: blue on neutral greys, rounded squares.
    Lemon,
}

impl Design {
    /// In the order Settings > Theme > Skins shows them.
    pub const ALL: [Design; 2] = [Design::Lemon, Design::Citrus];

    pub fn name(self) -> &'static str {
        match self {
            Design::Citrus => "Console",
            Design::Lemon => "Studio",
        }
    }

    /// Stable identifier used by saved profiles and portable theme files.
    pub fn key(self) -> &'static str {
        match self {
            Design::Citrus => "Citrus",
            Design::Lemon => "Lemon",
        }
    }

    /// Accept display names, stable identifiers and the original Classic name.
    pub fn parse(s: &str) -> Option<Design> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("classic") {
            return Some(Design::Citrus);
        }
        Design::ALL.into_iter().find(|d| {
            d.name().eq_ignore_ascii_case(s) || d.key().eq_ignore_ascii_case(s)
        })
    }

    pub fn next(self) -> Design {
        let i = Design::ALL.iter().position(|d| *d == self).unwrap_or(0);
        Design::ALL[(i + 1) % Design::ALL.len()]
    }

    pub fn style(self) -> Style {
        match self {
            Design::Citrus => Style::CITRUS,
            Design::Lemon => Style::LEMON,
        }
    }
}

/// Profile-wide 3036 shadow grading and the extra lift on header surfaces.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NeonBackground {
    pub tint: Option<Color>,
    pub brightness: u8,
    pub headers: u8,
}

impl NeonBackground {
    pub const ORIGINAL: Self = Self { tint: None, brightness: 0, headers: 0 };

    pub fn header(self, face: Color) -> Color {
        let lift = u16::from(self.headers.min(100)) * 44 / 100;
        let add = |v: u8| v.saturating_add(lift as u8);
        Color { r: add(face.r), g: add(face.g), b: add(face.b), ..face }
    }
}

/// Display-only settings passed to the bundled editor renderers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StockEditorLook {
    pub inks: [Color; 3],
    pub glow: u8,
    pub spread: u8,
    pub background: NeonBackground,
}

/// Shape language of a design. Sizes that affect layout are not here: the layout never changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub design: Design,
    /// Fixed vintage appearance overlay.
    pub vintage_2005: bool,
    pub neon_3036: bool,
    pub graphite: bool,
    pub ml_smooth: bool,
    pub ml_clear: bool,
    pub fl_aero: bool,
    pub smooth_editors: bool,
    pub background: NeonBackground,
    pub stock_editor: Option<StockEditorLook>,
    /// Corner radius of buttons, boxes and combos.
    pub radius: f32,
    /// Corner radius of small parts (steps, slots, LEDs, notes).
    pub radius_small: f32,
    /// Corner radius of panels, popups and floating windows.
    pub radius_panel: f32,
}

impl Style {
    pub const CITRUS: Style = Style { design: Design::Citrus, vintage_2005: false, neon_3036: false, graphite: false, ml_smooth: false, ml_clear: false, fl_aero: false, smooth_editors: false, background: NeonBackground::ORIGINAL, stock_editor: None, radius: 3.0, radius_small: 2.5, radius_panel: 4.0 };
    pub const LEMON: Style = Style { design: Design::Lemon, vintage_2005: false, neon_3036: false, graphite: false, ml_smooth: false, ml_clear: false, fl_aero: false, smooth_editors: false, background: NeonBackground::ORIGINAL, stock_editor: None, radius: 6.0, radius_small: 4.0, radius_panel: 10.0 };

    pub fn is(&self, d: Design) -> bool {
        self.design == d
    }

    pub fn lemon(&self) -> bool {
        self.design == Design::Lemon
    }
}

impl Default for Style {
    fn default() -> Self {
        Style::CITRUS
    }
}

/// How a design re-colours the measured (Classic) colours, by role.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DesignMap {
    /// Surface lightness: (classic lightness, design lightness) points, ascending input.
    pub ramp: &'static [(f32, f32)],
    /// Hue (degrees) and saturation of the design's neutrals.
    pub tint: (f32, f32),
    /// Classic key colours -> design key colours.
    pub accent: Color,
    pub highlight: Color,
    pub mute: Color,
    /// Text: the design's text colour and the surface it is read on (dimmer classic text moves toward it).
    pub text: Color,
    pub text_bg: Color,
}

/// Classic text and its toolbar background (the reference for `DesignMap::text_of`).
const CLASSIC_TEXT_L: f32 = 0.85;
const CLASSIC_BG_L: f32 = 0.19;

impl DesignMap {
    fn ramp_l(&self, l: f32) -> f32 {
        let r = self.ramp;
        if l <= r[0].0 {
            return r[0].1;
        }
        for w in r.windows(2) {
            let ((a, fa), (b, fb)) = (w[0], w[1]);
            if l <= b {
                let t = if b > a { (l - a) / (b - a) } else { 1.0 };
                return fa + (fb - fa) * t;
            }
        }
        r[r.len() - 1].1
    }

    /// A classic surface colour in this design: lightness through the ramp, neutrals take the design's tint;
    /// clearly coloured surfaces keep their hue with reduced saturation.
    pub fn surface(&self, c: Color) -> Color {
        let (h, s, l) = c.hsl();
        let l2 = self.ramp_l(l).clamp(0.0, 1.0);
        let (th, ts) = self.tint;
        // Coloured = visible chroma (HSL saturation overrates the stock look's blue-tinted dark greys).
        let chroma = f32::from(c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b)) / 255.0;
        let (h2, s2) = if chroma > 0.09 { (h, (s * 0.6).max(ts)) } else { (th, ts) };
        Color::from_hsl_pub(h2, s2.clamp(0.0, 1.0), l2, c.a)
    }

    pub fn accent_of(&self, c: Color) -> Color {
        fl::rekey(c, classic_keys().selected, self.accent)
    }
    pub fn highlight_of(&self, c: Color) -> Color {
        fl::rekey(c, classic_keys().highlight, self.highlight)
    }
    pub fn mute_of(&self, c: Color) -> Color {
        fl::rekey(c, classic_keys().mute, self.mute)
    }

    /// A classic text colour: its position between the classic background and text is kept between the
    /// design's text background and text colour (so dim text stays dim).
    pub fn text_of(&self, c: Color) -> Color {
        let (_, s, l) = c.hsl();
        let t = ((l - CLASSIC_BG_L) / (CLASSIC_TEXT_L - CLASSIC_BG_L)).clamp(-0.2, 1.25);
        let (th, ts, tl) = self.text.hsl();
        let bl = self.text_bg.hsl().2;
        let l2 = (bl + (tl - bl) * t).clamp(0.0, 1.0);
        Color::from_hsl_pub(th, if s > 0.25 { s * 0.6 } else { ts }, l2, c.a)
    }
}

/// Key colours of the stock look (Classic was measured with them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keys {
    pub selected: Color,
    pub highlight: Color,
    pub text: Color,
    pub mute: Color,
}

pub fn classic_keys() -> Keys {
    // Key remapping runs per indicator, including the Playlist's track LEDs.
    // These are the fixed reference keys, independent of the selected skin.
    static KEYS: std::sync::LazyLock<Keys> = std::sync::LazyLock::new(|| {
        let d = FlTheme::dark();
        Keys {
            selected: d.selected.unwrap_or(Color::rgb(0xa8e44a)),
            highlight: d.highlight.unwrap_or(Color::rgb(0xfb9244)),
            text: d.text_color.unwrap_or(Color::rgb(0xc9d0d3)),
            mute: d.mute.unwrap_or(Color::rgb(0x78d008)),
        }
    });
    *KEYS
}

/// The Studio skin's palette (keyed `lemon`): macOS' dark appearance, one blue for what is on, and the in-between
/// shades derived from it.
pub mod lemon {
    use crate::Color;
    /// Main colour (blue): "on" controls, selection, the playhead, lit steps.
    pub const MAIN: Color = Color::rgb(0x0a84ff);
    /// Highlight: hover on lit controls, curves, selected notes.
    pub const HIGHLIGHT: Color = Color::rgb(0x64acff);
    /// Dark: the main surface (toolbar).
    pub const DARK: Color = Color::rgb(0x2a2a2c);
    /// Dark highlight: raised faces on hover, hairlines, knob tracks.
    pub const DARK_HIGHLIGHT: Color = Color::rgb(0x636366);
    /// Coloured dark: unlit LEDs, selected rows and text selections, ink on bright faces.
    pub const COLORED_DARK: Color = Color::rgb(0x0b2f57);
    /// In-between: a deeper blue for edges of lit controls and meter bodies.
    pub const DEEP: Color = Color::rgb(0x0060c7);
    /// Text on the greys.
    pub const TEXT: Color = Color::rgb(0xf2f2f4);
    /// Text and glyphs on the main colour.
    pub const ON_MAIN: Color = Color::rgb(0xffffff);

    // What a lit control means, the same under every theme: playing, recording, cycling, clicking, muted, soloed.
    pub const PLAY: Color = Color::rgb(0x2fb14c);
    pub const RECORD: Color = Color::rgb(0xe5433a);
    pub const CYCLE: Color = Color::rgb(0xe3b11c);
    pub const CLICK: Color = Color::rgb(0x8e5ce0);
    pub const MUTE: Color = Color::rgb(0x2ea6c9);
    pub const SOLO: Color = Color::rgb(0xe8c229);
}

/// Lemon: Classic lightness -> Studio lightness. Classic's toolbar (0.19) lands on DARK and the 0.33 raised greys on
/// #48484a; the near-black lists and rulers on about #161617.
const LEMON_RAMP: &[(f32, f32)] = &[
    (0.0, 0.055),
    (0.03, 0.066),
    (0.06, 0.080),
    (0.10, 0.100),
    (0.13, 0.118),
    (0.155, 0.140),
    (0.19, 0.169),
    (0.23, 0.205),
    (0.27, 0.240),
    (0.33, 0.290),
    (0.5, 0.480),
    (0.8, 0.840),
    (1.0, 1.000),
];

fn map_of(d: Design) -> Option<DesignMap> {// This code is a part of L e m o n S t u d i o.
    match d {
        Design::Citrus => None,
        Design::Lemon => Some(DesignMap {
            ramp: LEMON_RAMP,
            tint: (240.0, 0.02),
            accent: lemon::MAIN,
            highlight: lemon::MAIN,
            mute: lemon::MAIN,
            text: lemon::TEXT,
            text_bg: lemon::DARK,
        }),
    }
}

/// Tokens a design sets outright (the ones the role map can't get right: signal colours, notes, keys, steps).
fn overrides(d: Design) -> Vec<(&'static str, Color)> {
    let c = Color::rgb;
    use lemon::*;
    match d {
        Design::Citrus => vec![],
        Design::Lemon => vec![
            ("toolbar", DARK),
            ("toolbar_line", c(0x1c1c1e)),
            ("toolbar_edge", c(0x3a3a3c)),
            ("sunken", c(0x1e1e20)),
            ("sunken_dark", c(0x18181a)),
            ("time_panel", c(0x1c1c1e)),
            ("menu_panel", c(0x2a2a2c)),
            ("menu_text", TEXT),
            ("news_panel", c(0x2a2a2c)),
            ("button", c(0x39393c)),
            ("button_hi", c(0x48484a)),
            ("glyph", c(0xe5e5ea)),
            ("glyph_dim", c(0x8e8e93)),
            ("text", TEXT),
            ("text_dim", c(0xa1a1a6)),
            ("text_faint", c(0x75757a)),
            ("on_top", MAIN),
            ("on_bottom", MAIN),
            ("on_glyph", ON_MAIN),
            ("pill", MAIN),
            ("pill_text", ON_MAIN),
            ("record", c(0xff453a)),
            ("tempo_box", c(0x1c1c1e)),
            ("accent", MAIN),
            ("accent_dim", COLORED_DARK),
            ("workspace", c(0x161617)),
            ("watermark", c(0x1f1f21)),
            ("version_text", c(0x55555a)),
            ("browser_title", c(0x232325)),
            ("browser_tabs", c(0x232325)),
            ("browser_tab_outline", MAIN),
            ("browser_list", c(0x1c1c1e)),
            ("browser_row_hi", c(0x323234)),
            ("browser_folder", c(0xe5e5ea)),
            ("browser_footer", c(0x232325)),
            ("browser_search", MAIN),
            ("cat_project", MAIN),
<<<<<<< HEAD
            ("cat_recent", c(0x86d993)),
            ("cat_plugin_db", c(0x8fc7f5)),
            ("cat_plugin_presets", c(0xf5a3c7)),
            ("cat_channel_presets", c(0xcfa5f2)),
            ("cat_mixer_presets", c(0xa9a8f7)),
            ("splitter", c(0x161617)),
            ("splitter_dark", c(0x111112)),
            ("window_title", c(0x28282a)),
            ("window_title_float", c(0x28282a)),
            ("window_title_hi", c(0x2e2e30)),
            ("window_body", c(0x232325)),
            ("window_border", c(0x0f0f10)),
            ("picker", c(0x1e1e20)),
            ("track_header", c(0x2e2e30)),
            ("overview", c(0x48484a)),
            ("ruler", c(0x1c1c1e)),
            ("ruler_text", c(0x98989d)),
            ("grid", c(0x1b1b1d)),
            ("grid_alt", c(0x1f1f21)),
            ("grid_gap", c(0x111112)),
            ("grid_bar", c(0x333336)),
            ("scrollbar", c(0x1c1c1e)),
||||||| 1e1823b5
            ("cat_recent", c(0xc8e3a6)),
            ("cat_plugin_db", c(0xa9cbe6)),
            ("cat_plugin_presets", c(0xe6b3cf)),
            ("cat_channel_presets", c(0xd4bce8)),
            ("cat_mixer_presets", c(0xbcc2ec)),
            ("splitter", c(0x2c2c2c)),
            ("splitter_dark", c(0x1c1c1c)),
            ("window_title", c(0x383838)),
            ("window_title_float", c(0x383838)),
            ("window_title_hi", c(0x3d3d3d)),
            ("window_body", c(0x343434)),
            ("window_border", c(0x1a1a1a)),
            ("picker", c(0x303030)),
            ("track_header", c(0x383838)),
            ("overview", c(0x5a5a5a)),
            ("ruler", c(0x282828)),
            ("ruler_text", c(0x9e9e9e)),
            ("grid", c(0x282828)),
            ("grid_alt", c(0x2d2d2d)),
            ("grid_gap", c(0x202020)),
            ("grid_bar", c(0x161616)),
            ("scrollbar", c(0x303030)),
=======
            ("cat_recent", c(0xc8e3a6)),
            ("cat_plugin_db", c(0xa9cbe6)),
            ("cat_plugin_presets", c(0xe6b3cf)),
            ("cat_channel_presets", c(0xd4bce8)),
            ("cat_mixer_presets", c(0xbcc2ec)),
            ("splitter", c(0x2c2c2c)),
            ("splitter_dark", c(0x1c1c1c)),
            ("window_title", c(0x383838)),
            ("window_title_float", c(0x383838)),
            ("window_title_hi", c(0x3d3d3d)),
            ("window_body", c(0x343434)),
            ("window_border", c(0x1a1a1a)),
            ("picker", c(0x303030)),
            ("track_header", c(0x383838)),
            ("overview", c(0x5a5a5a)),
            ("ruler", c(0x282828)),
            ("ruler_text", c(0x9e9e9e)),
            ("grid", c(0x282828)),
            ("grid_alt", c(0x363636)),
            ("grid_gap", c(0x202020)),
            ("grid_bar", c(0x161616)),
            ("scrollbar", c(0x303030)),
>>>>>>> ml-new
            ("playhead", MAIN),
            ("mixer_bg", c(0x161617)),
            ("mixer_strip", c(0x242426)),
            ("mixer_strip_dark", c(0x19191b)),
            ("mixer_panel", c(0x28282a)),
            ("slot", c(0x1e1e20)),
            ("slot_text", c(0x6e6e73)),
            ("slot_text_used", c(0xe5e5ea)),
            ("fader_handle", c(0x5a5a5e)),
            ("meter_low", c(0x30d158)),
            ("meter_high", c(0xffd60a)),
            ("meter_clip", c(0xff453a)),
            ("rack_row_box", c(0x2a2a2c)),
            ("name_button", c(0x39393c)),
            ("name_button_sel", c(0x4c4c50)),
            ("name_text", c(0xe9e9ee)),
            ("rack_inset", c(0x28282a)),
            ("rack_inset_border", c(0x1c1c1e)),
            ("rack_control_border", c(0x161617)),
            ("step_a", c(0x434347)),
            ("step_b", c(0x333337)),
            ("step_dim_a", c(0x2b2b2e)),
            ("step_dim_b", c(0x242427)),
            ("step_dim_border", c(0x242426)),
            ("step_on", MAIN),
            ("add_hover", MAIN),
            ("menu_drop", c(0x2a2a2c)),
            ("menu_drop_hi", c(0x3f3f42)),
            ("menu_drop_text", TEXT),
            ("menu_drop_disabled", c(0x75757a)),
            ("menu_pop", c(0x2a2a2c)),
            ("menu_pop_border", c(0x48484a)),
            ("menu_pop_hi", MAIN),
            ("menu_pop_text", TEXT),
            ("menu_pop_shortcut", c(0x98989d)),
            ("menu_pop_dim", c(0x75757a)),
            ("menu_pop_head", c(0x232325)),
            ("menu_pop_head_text", c(0x98989d)),
            ("clip", c(0x3d6fa5)),
            ("pr_row", c(0x232325)),
            ("pr_row_black", c(0x1b1b1d)),
            ("pr_row_sel", c(0x1f2c3b)),
            ("pr_row_black_sel", c(0x192635)),
            ("pr_bar", c(0x3c3c40)),
            ("note_top", MAIN),
            ("note_bottom", c(0x0a78ea)),
            ("note_rim", c(0x0a4d94)),
            ("note_text", ON_MAIN),
            ("note_sel_top", c(0xffffff)),
            ("note_sel_bottom", HIGHLIGHT),
            ("note_sel_rim", c(0x0a4d94)),
            ("note_sel_text", COLORED_DARK),
            ("key_white", c(0xf2f2f4)),
            ("key_white_left", c(0xdcdce0)),
            ("key_black", c(0x2c2c2e)),
            ("key_black_left", c(0x1c1c1e)),
            ("key_c", c(0xe3e3e8)),
            ("key_label", c(0x55555a)),
            ("key_lit", HIGHLIGHT),
            ("key_lit_left", MAIN),
            ("key_lit_edge", DEEP),
            ("key_black_lit", MAIN),
            ("key_black_lit_left", DEEP),
            ("velocity", MAIN),
            ("velocity_dot", ON_MAIN),
        ],
    }
}

/// The palette of skin `design` coloured by `theme` (a `.flstheme`). The stock Dark theme (whatever its options), or
/// none, leaves a skin its own colours: Citrus the measured look, Lemon the brand palette; any other theme colours
/// Citrus through `fl::palette` and is laid over Lemon's colours by a `Retint`. The theme's workspace picture goes with
/// it on either skin, also where it keeps the skin's own colours (spec: ui/flstheme.md §3).
pub fn palette(design: Design, theme: Option<&FlTheme>) -> Palette {
    let mut p = skin_palette(design, theme);
    p.wallpaper = theme.and_then(fl::wallpaper);
    trad_meters(&mut p, theme);
    if let Some(theme) = theme {
        theme.appearance.apply(&mut p, &theme.color_overrides);
        crate::regions::apply(&mut p, &theme.area_tones);
    }
    p
}

/// The Traditional meter's colours: its stock painter's, in the palette's accent and surfaces, then the theme's own
/// meter colours (`FlTheme::meters`). The FL theme palette (`fl::palette`) uses it too, so a skin's palette and the
/// theme's agree.
pub(crate) fn trad_meters(p: &mut Palette, theme: Option<&FlTheme>) {
    p.trad_meter_low_bottom = p.a(0xb6db4d);
    p.trad_meter_low_top = p.a(0xa0db40);
    p.trad_meter_hot_bottom = Color::rgb(0xfac050);
    p.trad_meter_hot_top = Color::rgb(0xeec757);
    p.trad_meter_clip_bottom = p.meter_clip;
    p.trad_meter_clip_top = p.meter_clip;
    p.trad_meter_well = p.s(0x232729);
    p.trad_meter_frame = p.s(0x191d1e);
    p.trad_meter_ticks = p.s(0x111315);
    p.trad_meter_hold = p.h(0xe16e2f);
    p.trad_meter_cap = p.s(0x181c1e);
    p.trad_meter_scale_bg = p.s(0x222527);
    p.trad_meter_scale_text = p.s(0x7f8a90);
    if let Some(theme) = theme {
        for (slot, &color) in [
            &mut p.trad_meter_low_bottom, &mut p.trad_meter_low_top,
            &mut p.trad_meter_hot_bottom, &mut p.trad_meter_hot_top,
            &mut p.trad_meter_clip_bottom, &mut p.trad_meter_clip_top,
        ].into_iter().zip(&theme.meters) {
            *slot = color;
        }
    }
<<<<<<< HEAD
||||||| 1e1823b5
    if let Some(theme) = theme {
        theme.appearance.apply(&mut p, &theme.color_overrides);
        crate::regions::apply(&mut p, &theme.area_tones);
    }
    p
=======
    if let Some(theme) = theme {
        theme.appearance.apply(&mut p, &theme.color_overrides);
        crate::regions::apply(&mut p, &theme.area_tones);
        crate::details::finish(&mut p, theme);
    }
    p
>>>>>>> ml-new
}

fn skin_palette(design: Design, theme: Option<&FlTheme>) -> Palette {
    // The Lemon and Citrus themes (`skin_text`): the Lemon theme on Citrus is Lemon's colours with Citrus's shapes; the
    // Citrus theme on Lemon is the stock Dark theme laid over Lemon (stock Dark without the key counts as Lemon's own);
    // Citrus with the Citrus theme is the stock Dark theme, as usual.
    match (design, theme.and_then(|t| t.colors)) {
        (Design::Lemon, Some(Design::Lemon)) => return palette(design, None),
        (Design::Citrus, Some(Design::Lemon)) => {
            let mut p = palette(Design::Lemon, None);
            p.style = Design::Citrus.style();
            return p;
        }
        (Design::Lemon, Some(Design::Citrus)) => {
            let mut p = palette(Design::Lemon, None);
            retint(&mut p, &FlTheme { colors: None, ..theme.expect("a theme").clone() });
            return p;
        }
        _ => {}
    }
    let Some(map) = map_of(design) else {
        return match theme {
            Some(th) => fl::palette(th),
            None => Palette::default(),
        };
    };
    let mut p = mapped_palette(map);
    for (name, c) in overrides(design) {
        if let Some(slot) = p.get_mut(name) {
            *slot = c;
        }
    }
    p.style = design.style();
    if let Some(th) = theme.filter(|t| !t.is_stock()) {
        static LEMON_DEFAULT: std::sync::OnceLock<FlTheme> = std::sync::OnceLock::new();
        let base = LEMON_DEFAULT.get_or_init(|| FlTheme::parse(&default_text(Design::Lemon)));
        let own_colours = th.same_colours(&FlTheme {
            appearance: th.appearance,
            area_tones: th.area_tones,
            locked: th.locked.clone(),
            color_overrides: th.color_overrides.clone(),
            ..base.clone()
        });
        if !own_colours {
            retint(&mut p, th);
        }
    }
    p
}

pub(crate) fn mapped_palette(map: DesignMap) -> Palette {
    let classic = Palette::default();
    let mut p = classic.clone();
    for name in Palette::NAMES {
        let c = classic.get(name).expect("token");
        let v = match fl::role(name) {
            fl::Role::Surface | fl::Role::StepEven | fl::Role::StepOdd | fl::Role::Fixed => map.surface(c),
            fl::Role::Accent => map.accent_of(c),
            fl::Role::Highlight => map.highlight_of(c),
            fl::Role::Text => map.text_of(c),
            fl::Role::Mute => map.mute_of(c),
        };
        *p.get_mut(name).expect("token") = v;
    }
    p.xf = fl::Xform { design: Some(map), ..fl::Xform::default() };
    p
}

/// Apply the two profile colors over the approved palette or the current live preview.
pub fn graphite_colors(base: &Palette, highlight: Option<Color>, skin: Option<Color>) -> Palette {
    let mut p = base.clone();
    let blue = lemon::MAIN;
    for &name in Palette::NAMES {
        let c = p.get_mut(name).expect("palette token");
        if let Some(ink) = highlight {
            if *c == blue { *c = ink; continue; }
            if *c == blue.shade(0.20) { *c = ink.shade(0.20); continue; }
            if matches!(fl::role(name), fl::Role::Accent | fl::Role::Highlight) && c.b > c.r && c.b > c.g {
                *c = fl::rekey(*c, blue, ink);
                continue;
            }
        }
        // Tint neutral panel and control surfaces while retaining their brightness hierarchy.
        if let Some(tint) = skin
            && c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b) <= 8 && c.r.max(c.g).max(c.b) <= 120
            && !matches!(fl::role(name), fl::Role::Text)
            && !name.starts_with("key_") {
            let (h, s, l) = tint.hsl();
            let level = c.hsl().2;
            let gain = (l / (73.0 / 255.0)).clamp(0.52, 1.48);
            *c = Color::from_hsl_pub(h, s.min(0.82), (level * gain).min(0.46), c.a);
        }
    }
    if let Some(map) = &mut p.xf.design {
        if let Some(ink) = highlight { map.accent = ink; map.highlight = ink; }
        if let Some(tint) = skin {
            let (h,s,_) = tint.hsl();
            map.tint = (h,s.min(0.82));
        }
    }
    p
}

/// Flat workspace chrome with project colors reserved for clips and track markers.
pub fn graphite() -> &'static Palette {
    use crate::appearance::{Finish, Indicator, Knob, Mixer, PeakMeterFill};
    static PALETTE: std::sync::OnceLock<Palette> = std::sync::OnceLock::new();
    PALETTE.get_or_init(|| {
        let rgb = Color::rgb;
        let mut p = mapped_palette(DesignMap {
            ramp: &[(0.0, 0.075), (0.10, 0.13), (0.20, 0.26), (0.36, 0.39), (0.75, 0.77), (1.0, 0.97)],
            tint: (0.0, 0.0), accent: lemon::MAIN, highlight: lemon::MAIN,
            mute: rgb(0x83ba76), text: rgb(0xe8e8e8), text_bg: rgb(0x424242),
        });
        p.style = Style { graphite: true, radius: 0.0, radius_small: 0.0, radius_panel: 0.0, ..Style::CITRUS };
        p.toolbar = rgb(0x494949);
        p.menu_panel = rgb(0x494949);
        p.window_title = rgb(0x494949);
        p.window_title_float = rgb(0x494949);
        p.playlist_bar_face = rgb(0x494949);
        p.mixer_channel_header = rgb(0x494949);
        p.window_body = rgb(0x424242);
        p.rack_inset = rgb(0x424242);
        p.mixer_strip = rgb(0x494949);
        p.settings_group_face = rgb(0x424242);
        p.news_panel = rgb(0x424242);
        p.track_header = rgb(0x494949);
        p.name_button = rgb(0x4c4c4c);
        p.browser_list = rgb(0x3b3b3b);
        p.picker = rgb(0x3b3b3b);
        p.mixer_panel = rgb(0x3b3b3b);
        p.inspector_panel = rgb(0x3b3b3b);
        p.menu_drop = rgb(0x3b3b3b);
        p.menu_pop = rgb(0x3b3b3b);
        p.mixer_bg = rgb(0x3b3b3b);
        p.browser_tabs = rgb(0x323232);
        p.browser_footer = rgb(0x323232);
        p.ruler = rgb(0x323232);
        p.sunken = rgb(0x323232);
        p.time_panel = rgb(0x323232);
        p.rack_row_box = rgb(0x323232);
        p.mixer_strip_dark = rgb(0x323232);
        p.slot = rgb(0x323232);
        p.workspace = rgb(0x202020);
        p.grid = rgb(0x262626);
        p.window_border = rgb(0x202020);
        p.button_border = rgb(0x292929);
        p.rack_control_border = rgb(0x202020);
        p.playlist_bar_divider = rgb(0x202020);
        p.menu_pop_border = rgb(0x202020);
        p.splitter_dark = rgb(0x202020);
        p.knob_track = rgb(0x202020);
        p.grid_alt = rgb(0x2e2e2e);
        p.pr_row_black = rgb(0x343434);
        p.grid_gap = rgb(0x212121);
        p.pr_row = rgb(0x393939);
        p.scrollbar = rgb(0x2c2c2c);
        p.grid_bar = rgb(0x191919);
        p.pr_bar = rgb(0x555555);
        p.overview = rgb(0x444444);
        p.key_white = rgb(0xbdbdbd);
        p.key_white_left = rgb(0xa6a6a6);
        p.key_black = rgb(0x484848);
        p.key_black_left = p.key_black;
        p.key_c = rgb(0xcacaca);
        p.key_label = rgb(0x363636);
        p.key_black_lit = lemon::MAIN;
        p.mixer_plate = rgb(0x454545);
        p.trad_meter_frame = rgb(0x303030);
        p.trad_meter_well = rgb(0x282828);
        p.trad_meter_ticks = rgb(0x3c3c3c);
        p.pr_row_sel = rgb(0x2d353c);
        p.pr_row_black_sel = rgb(0x2d353c);
        p.button = rgb(0x5c5c5c);
        p.playlist_bar_button = rgb(0x5c5c5c);
        p.browser_row_hi = rgb(0x5c5c5c);
        p.step_b = rgb(0x59494a);
        p.menu_drop_hi = rgb(0x5c5c5c);
        p.button_hi = rgb(0x696969);
        p.playlist_bar_hover = rgb(0x696969);
        p.step_a = rgb(0x515a60);
        p.name_button_sel = rgb(0x696969);
        p.step_dim_a = rgb(0x373737);
        p.step_dim_b = rgb(0x373737);
        p.step_dim_border = rgb(0x292929);
        p.splitter = rgb(0x292929);
        p.toolbar_line = rgb(0x292929);
        p.rack_inset_border = rgb(0x292929);
        p.mixer_separator = rgb(0x292929);
        p.accent = lemon::MAIN;
        p.pill = lemon::MAIN;
        p.playhead = lemon::MAIN;
        p.on_top = lemon::MAIN;
        p.on_bottom = lemon::MAIN;
        p.indicator_on = lemon::MAIN;
        p.active_button_face = lemon::MAIN;
        p.playlist_bar_selected = lemon::MAIN;
        p.settings_tab_selected_face = lemon::MAIN;
        p.mixer_channel_header_selected = lemon::MAIN;
        p.mixer_action_face = rgb(0x535353);
        p.mixer_action_hover = rgb(0x626262);
        p.step_on = lemon::MAIN;
        p.browser_tab_outline = lemon::MAIN;
        p.knob_ring = lemon::MAIN;
        p.playlist_key_white_active = lemon::MAIN;
        p.playlist_key_black_active = lemon::MAIN;
        p.playlist_waveform_active = lemon::MAIN;
        p.key_lit = lemon::MAIN;
        p.velocity = lemon::MAIN;
        p.note_top = lemon::MAIN;
        p.note_bottom = lemon::MAIN;
        p.note_sel_bottom = lemon::MAIN.shade(0.20);
        p.note_sel_top = lemon::MAIN.shade(0.20);
        p.mixer_action_pressed = lemon::MAIN.shade(0.20);
        p.active_button_text = rgb(0x101923);
        p.on_glyph = rgb(0x101923);
        p.pill_text = rgb(0x101923);
        p.settings_tab_selected_text = rgb(0x101923);
        p.playlist_bar_selected_text = rgb(0x101923);
        p.mixer_channel_number_selected = rgb(0x101923);
        p.mixer_action_text = rgb(0xededed);
        p.note_text = rgb(0x101923);
        p.note_sel_text = rgb(0x101923);
        p.text = rgb(0xe8e8e8);
        p.menu_text = rgb(0xe8e8e8);
        p.glyph = rgb(0xe8e8e8);
        p.menu_drop_text = rgb(0xe8e8e8);
        p.menu_pop_text = rgb(0xe8e8e8);
        p.settings_tab_text = rgb(0xe8e8e8);
        p.settings_group_title = rgb(0xe8e8e8);
        p.playlist_bar_text = rgb(0xe8e8e8);
        p.mixer_channel_name = rgb(0xe8e8e8);
        p.name_text = rgb(0xe8e8e8);
        p.slot_text_used = rgb(0xe8e8e8);
        p.text_dim = rgb(0xbcbcbc);
        p.text_faint = rgb(0xbcbcbc);
        p.glyph_dim = rgb(0xbcbcbc);
        p.browser_folder = rgb(0xbcbcbc);
        p.ruler_text = rgb(0xbcbcbc);
        p.mixer_channel_number = rgb(0xbcbcbc);
        p.slot_text = rgb(0xa1a1a1);
        p.toolbar_edge = rgb(0x555555);
        p.window_title_hi = rgb(0x555555);
        p.browser_title = rgb(0x555555);
        p.settings_tab_face = rgb(0x313131);
        p.playlist_overview_track = rgb(0x313131);
        p.playlist_overview_thumb = rgb(0xa3a3a3);
        p.playlist_overview_thumb_edge = rgb(0xa3a3a3);
        p.fader_handle = rgb(0xa3a3a3);
        p.meter_low = rgb(0x6dbb63);
        p.trad_meter_low_bottom = rgb(0x6dbb63);
        p.trad_meter_low_top = rgb(0x6dbb63);
        p.meter_high = rgb(0xe8ae47);
        p.trad_meter_hot_bottom = rgb(0xe8ae47);
        p.trad_meter_hot_top = rgb(0xe8ae47);
        let a = &mut p.appearance;
        a.buttons = Some(Finish::Flat);
        a.panels = Some(Finish::Flat);
        a.rack_steps = Some(Finish::Flat);
        a.playlist_buttons = Some(Finish::Flat);
        a.piano_buttons = Some(Finish::Flat);
        a.mixer_buttons = Some(Finish::Flat);
        a.mixer = Some(Mixer::Theme);
        a.knob = Some(Knob::Ring);
        a.indicator = Some(Indicator::Square);
        a.traditional_meter.fill = Some(PeakMeterFill::Solid);
        a.traditional_meter.radius = Some(0.0);
        a.themed_buttons = true;
        a.chrome_overrides = !crate::chrome::Chrome::Text.bit();
        p
    })
}

/// Main colour families of the 3036 surface, controls and signal artwork.
pub const NEON_INKS: [Color;3] = [Color::rgb(0x37ffea), Color::rgb(0xa839fb), Color::rgb(0xfa41d8)];

pub fn neon_with_inks(inks:[Color;3]) -> Palette {
    let base=neon_3036();
    if inks==NEON_INKS { return base.clone(); }
    let recolor=|c:Color| {
        let (h,s,l)=c.hsl();
        if s < 0.035 {return c;}
        // Dark violet glass, bright pink outlines and cyan controls have separate owners.
        let family=if (150.0..225.0).contains(&h) {0}
            else if (225.0..295.0).contains(&h) || (l<0.19 && (285.0..330.0).contains(&h)) {1}
            else if (295.0..347.0).contains(&h) {2} else {return c;};
        if inks[family]==NEON_INKS[family] {return c;}
        let (bh,bs,bl)=NEON_INKS[family].hsl();
        let (nh,ns,nl)=inks[family].hsl();
        Color::from_hsl_pub(h+nh-bh,(s*ns/bs).clamp(0.,1.),(l+(nl-bl)*2.*l.min(1.-l)*0.80).clamp(0.,1.),c.a)
    };
    let mut p=base.map(recolor);
    p.waves.iter_mut().for_each(|(_,c)| *c=recolor(*c));
    p.appearance.icon_color=p.appearance.icon_color.map(recolor);
    p.appearance.cursor_color=p.appearance.cursor_color.map(recolor);
    if let Some(m)=&mut p.xf.design {
        let neutral=recolor(Color::from_hsl_pub(m.tint.0,m.tint.1,0.12,255)).hsl();
        m.tint=(neutral.0,neutral.1);
        m.accent=recolor(m.accent); m.highlight=recolor(m.highlight);
        m.text=recolor(m.text); m.text_bg=recolor(m.text_bg);
    }
    p
}

/// Fixed featured appearance. All dimensions remain in the normal logical coordinate space.
pub fn neon_3036() -> &'static Palette {
    use crate::appearance::{Knob, Mixer, PeakMeterFill};
    static PALETTE: std::sync::OnceLock<Palette> = std::sync::OnceLock::new();
    PALETTE.get_or_init(|| {
        let rgb = Color::rgb;
        let mut p = mapped_palette(DesignMap {
            ramp: &[(0.0, 0.01), (0.10, 0.032), (0.24, 0.095), (0.48, 0.28), (0.75, 0.72), (1.0, 0.98)],
            tint: (302.0, 0.52), accent: rgb(0x31f2ee), highlight: rgb(0xff48da),
            mute: rgb(0x58ffba), text: rgb(0xf5defa), text_bg: rgb(0x180a20),
        });
        p.style = Style { neon_3036: true, ..Style::LEMON };
        p.appearance.mixer = Some(Mixer::CleanModern);
        p.appearance.knob = Some(Knob::Ring);
        p.appearance.cursor_family = Some(0);
        p.appearance.icon_pack = 0;
        p.appearance.icon_color = Some(rgb(0xff91eb));
        p.appearance.cursor_color = Some(rgb(0x84fffc));
        p.appearance.chrome_overrides = u64::MAX;
        p.appearance.traditional_meter.fill = Some(PeakMeterFill::Segments);
        p.appearance.themed_buttons = true;
        p.waves = vec![(0.,rgb(0xdc28cc)), (0.5,rgb(0xff54e5)), (1.,rgb(0xffb6ff))];
        p.workspace = rgb(0x100815);
        p.grid = rgb(0x100815);
        p.mixer_bg = rgb(0x100815);
        p.grid_alt = rgb(0x190b20);
        p.window_body = rgb(0x190b20);
        p.mixer_strip = rgb(0x190b20);
        p.track_header = rgb(0x190b20);
        p.toolbar = rgb(0x280d2c);
        p.window_title = rgb(0x280d2c);
        p.window_title_float = rgb(0x280d2c);
        p.mixer_panel = rgb(0x280d2c);
        p.grid_bar = rgb(0x542252);
        p.rack_control_border = rgb(0x542252);
        p.grid_gap = rgb(0x27102c);
        p.mixer_strip_dark = rgb(0x27102c);
        p.button_border = rgb(0xa13794);
        p.window_border = rgb(0xa13794);
        p.toolbar_edge = rgb(0xa13794);
        p.playhead = rgb(0x37ffea);
        p.pill = rgb(0x39efef);
        p.pill_text = rgb(0x0a1721);
        p.time_panel = rgb(0x14091b);
        p.on_top = rgb(0x71fff0);
        p.on_bottom = rgb(0x27c7ca);
        p.on_glyph = rgb(0x11252a);
        p.record = rgb(0xff387b);
        p.mixer_action_face = rgb(0x2fcacb);
        p.mixer_action_hover = rgb(0x65f2e2);
        p.mixer_action_text = rgb(0x0b1d23);
        p.settings_group_title = rgb(0xf9c4ef);
        p.settings_tab_selected_face = rgb(0x37e5d8);
        p.settings_tab_selected_text = rgb(0x221022);
        p.accent = rgb(0x37ffea);
        p.playlist_key_white_active = rgb(0x37ffea);
        p.playlist_activity_halo = rgb(0x37ffea);
        p.active_button_face = rgb(0x37ffea);
        p.step_on = rgb(0x58ffb5);
        p.meter_low = rgb(0x58ffb5);
        p.playlist_waveform_active = rgb(0x58ffb5);
        p.meter_high = rgb(0xd980ff);
        p.note_top = rgb(0xd980ff);
        p.appearance.note_groups = u16::MAX;
        let group_colors = [0xda83ff,0xff62cb,0xc090ff,0x8b9cff,0x59c8ff,0x4ce8f3,0x53f5bd,0x99f187,
            0xe4e67d,0xffb271,0xff8e82,0xff809b,0xf89ce9,0xabaeff,0x82e2dc,0xe7d4a0];
        for (role, hex) in crate::appearance::NOTE_GROUPS.iter().zip(group_colors) {
            *p.get_mut(role).expect("note group token") = rgb(hex);
        }
        p.meter_clip = rgb(0xff3884);
        p.playlist_waveform = rgb(0xfa41d8);
        p.clip = rgb(0xfa41d8);
        p.note_bottom = rgb(0xa839fb);
        p.note_rim = rgb(0x8033ab);
        p.step_a = rgb(0x341135);
        p.button = rgb(0x341135);
        p.step_b = rgb(0x482049);
        p.ruler_text = rgb(0xe6afe7);
        p.trad_meter_low_bottom = rgb(0x21a590);
        p.trad_meter_low_top = rgb(0x58ffba);
        p.trad_meter_hot_bottom = rgb(0x72dfff);
        p.trad_meter_hot_top = rgb(0xe38cff);
        p.trad_meter_clip_bottom = rgb(0xf5409c);
        p.trad_meter_clip_top = rgb(0xff647d);
        p.trad_meter_well = rgb(0x13091c);
        p.trad_meter_frame = rgb(0x63346b);
        p.trad_meter_ticks = rgb(0x673669);
        p.trad_meter_hold = rgb(0xbbf9ff);
        p.trad_meter_cap = rgb(0x8cffe0);
        p.knob_cap = rgb(0x26142d);
        p.knob_ring = rgb(0x29f3e7);
        p.knob_pointer = rgb(0xfcd5ff);
        p.knob_track = rgb(0x4c284e);
        p.knob_rim = rgb(0x994c99);
        p.mixer_channel_header = rgb(0x311337);
        p.mixer_channel_header_selected = rgb(0x38e5db);
        p.mixer_channel_number_selected = rgb(0x190e24);
        p.playlist_overview_thumb_edge = rgb(0x72f9ed);
        p.fader_handle = rgb(0xc694dc);
        p.active_button_text = rgb(0x240d29);
        p.text = rgb(0xfce5ff);
        p.glyph = rgb(0xfce5ff);
        p.slot_text_used = rgb(0xfce5ff);
        p.text_dim = rgb(0xcfa8d6);
        p.slot_text = rgb(0xcfa8d6);
        p
    })
}

/// The fixed workspace palette. This is independent of imported themes and skin preferences.
pub fn vintage_2005() -> &'static Palette {
    use crate::appearance::{Finish, Indicator, Lettering};
    static PALETTE: std::sync::OnceLock<Palette> = std::sync::OnceLock::new();
    PALETTE.get_or_init(|| {
        let rgb = Color::rgb;
        let mut p = mapped_palette(DesignMap {
            ramp: &[(0.0, 0.0), (0.08, 0.075), (0.13, 0.19), (0.19, 0.295),
                (0.26, 0.39), (0.4, 0.53), (0.7, 0.74), (1.0, 1.0)],
            tint: (202.0, 0.12),
            accent: rgb(0xc7d49a),
            highlight: rgb(0xe5ae75),
            mute: rgb(0x9ab779),
            text: rgb(0xe0e5df),
            text_bg: rgb(0x424b51),
        });
        p.style = Style {
            vintage_2005: true,
            radius: 1.5,
            radius_small: 1.5,
            radius_panel: 1.0,
            ..Style::CITRUS
        };
        p.appearance.buttons = Some(Finish::Beveled);
        p.appearance.panels = Some(Finish::Beveled);
        p.appearance.bevel = Some(0.19);
        p.appearance.themed_buttons = true;
        p.appearance.indicator = Some(Indicator::Round);
        p.appearance.title_text = Some(Lettering::Bold);
        p.appearance.icon_pack = crate::appearance::VINTAGE_ICON_PACK;
        p.appearance.cursor_family = Some(crate::appearance::VINTAGE_CURSOR_PACK);
        p.appearance.ui_font = 2;
        for (name, hex) in [
            ("workspace", 0x252a30), ("toolbar", 0x5f686d), ("toolbar_edge", 0x929c9d),
            ("toolbar_line", 0x252b30), ("menu_panel", 0x5b6c6d), ("menu_text", 0xcde3e4),
            ("menu_pop", 0x9ba6a8), ("menu_pop_border", 0x263033),
            ("menu_pop_hi", 0xb7cebd), ("menu_pop_text", 0x182327),
            ("menu_pop_shortcut", 0x314447), ("menu_pop_dim", 0x465356),
            ("menu_pop_head", 0x66777c), ("menu_pop_head_text", 0xe1e9e7),
            ("sunken", 0x303b3d), ("sunken_dark", 0x20292c), ("time_panel", 0x263637),
            ("button", 0x566066), ("button_hi", 0x68747a), ("button_border", 0x20282c),
            ("button_pressed", 0x907655), ("button_disabled", 0x40494e),
            ("on_top", 0xe5b382), ("on_bottom", 0x9b6a4d), ("on_glyph", 0x292821),
            ("text", 0xc0d0d8), ("text_dim", 0xb0c0c8), ("glyph", 0xdce5e1),
            ("window_title", 0x606d70), ("window_body", 0x747b7d),
            ("window_border", 0x242b2f), ("splitter_dark", 0x232c31),
            ("browser_list", 0x101416), ("browser_folder", 0xc0cdd0),
            ("rack_inset", 0x6a7274), ("rack_inset_border", 0x1b2327),
            ("step_a", 0x7b8587), ("step_b", 0x8c7370), ("step_on", 0xf3e7cb),
            ("step_dim_a", 0x374044), ("step_dim_b", 0x43383b),
            ("grid", 0x30323f), ("grid_alt", 0x353744), ("grid_gap", 0x454653),
            ("grid_bar", 0x1f222e), ("clip", 0x6b8291),
            ("pr_row", 0x39414b), ("pr_row_black", 0x303742), ("pr_bar", 0x202831),
            ("mixer_bg", 0x39434a), ("mixer_strip", 0x747e82),
            ("mixer_strip_dark", 0x505c60), ("mixer_plate", 0x3f494e),
            ("mixer_panel", 0x465259), ("fader_handle", 0x788388),
            ("accent", 0xe4a452), ("track_header", 0x697274),
            ("browser_title", 0x5b686b), ("browser_tabs", 0x3f4b50),
            ("indicator_on", 0xe4a452), ("record", 0xeb7762),
        ] {
            *p.get_mut(name).expect("vintage palette token") = rgb(hex);
        }
        p
    })
}

/// FL's base palette toolbar (spec: ui/flstheme.md §5): its slight blue tint is what a theme's Hue and Saturation turn.
const BASE_TINT: Color = Color::rgb(0x434c51);

/// A theme laid over a skin's own colours: the theme's surface adjustment tints and lights the skin's greys (read as
/// stock Dark surfaces, given FL's base tint), its selection / highlight / mute colours take the place of the skin's
/// key colour, and its text colour the skin's text, keeping each text's place between the skin's background and text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Retint {
    /// The theme's surface adjustment.
    pub surface: fl::Surface,
    /// The skin's key colour (Lemon: Main) and the theme's keys (`None` = keep the skin's).
    pub key: Color,
    pub accent: Option<Color>,
    pub highlight: Option<Color>,
    pub mute: Option<Color>,
    /// (text, background) of the skin, and of the theme.
    pub text_from: (Color, Color),
    pub text_to: (Color, Color),
}

impl Retint {
    /// `th` over the Lemon skin.
    pub fn lemon(th: &FlTheme) -> Retint {
        let mut r = Retint {
            surface: th.surface,
            key: lemon::MAIN,
            accent: th.selected,
            highlight: th.highlight,
            mute: th.mute,
            text_from: (lemon::TEXT, lemon::DARK),
            text_to: (lemon::TEXT, lemon::DARK),
        };
        let bg = r.surface(lemon::DARK);
        let text = th.text_color.unwrap_or(if bg.hsl().2 > 0.5 { Color::rgb(0x1e1e1e) } else { lemon::TEXT });
        r.text_to = (fl::readable(text, bg, 0.38), bg);
        r
    }

    pub fn surface(&self, c: Color) -> Color {
        let l = fl::DARK.invert(c).hsl().2;
        let (h, s, _) = BASE_TINT.hsl();
        let (h2, s2, l2) = self.surface.apply(Color::from_hsl_pub(h, s, l, c.a)).hsl();
        // A coloured surface (Lemon's lemon-tinted wells and hovers) takes the theme's selection hue.
        let chroma = f32::from(c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b)) / 255.0;
        let (h2, s2) = if chroma > 0.09 {
            let (kh, ks, _) = self.accent(c).hsl();
            (kh, ks)
        } else {
            (h2, s2)
        };
        Color::from_hsl_pub(h2, s2, l2, c.a)
    }

    fn key(&self, c: Color, to: Option<Color>) -> Color {
        to.map_or(c, |t| fl::rekey(c, self.key, t))
    }
    pub fn accent(&self, c: Color) -> Color {
        self.key(c, self.accent)
    }
    pub fn highlight(&self, c: Color) -> Color {
        self.key(c, self.highlight)
    }
    pub fn mute(&self, c: Color) -> Color {
        self.key(c, self.mute)
    }

    pub fn text(&self, c: Color) -> Color {
        let (_, s, l) = c.hsl();
        let ((ft, fb), (tt, tb)) = (self.text_from, self.text_to);
        let (fl_, bl) = (ft.hsl().2, fb.hsl().2);
        let t = if (fl_ - bl).abs() > 1e-3 { ((l - bl) / (fl_ - bl)).clamp(-0.2, 1.25) } else { 1.0 };
        let (th, ts, tl) = tt.hsl();
        let l2 = (tb.hsl().2 + (tl - tb.hsl().2) * t).clamp(0.0, 1.0);
        // The text's own amount of colour, not its HSL saturation: that turns a pale blue's darker shades vivid.
        let room = |l: f32| (1.0 - (2.0 * l - 1.0).abs()).max(0.01);
        let s2 = (ts * room(tl) / room(l2)).min(ts);
        Color::from_hsl_pub(th, if s > 0.25 { s * 0.6 } else { s2 }, l2, c.a)
    }
}

/// A skin's own colours as theme text: where Settings ▸ Theme ▸ Adjustments start with no theme applied. Citrus: the
/// stock Dark theme. Lemon: the stock Dark surface with saturation at its lowest (Lemon's neutral greys), Lemon's Main
/// as selection, highlight and mute, Lemon's text, and no step colours, so it colours Lemon as Lemon is (spec:
/// ui/theme-presets.md §C).
pub fn default_text(d: Design) -> String {
    match d {
        Design::Citrus => fl::DARK_TEXT.to_string(),
        Design::Lemon => {
            let v = |key: &str, c: Color| format!("{key}={}\n", fl::colour_value(key, c));
            format!(
                "Hue=0\nSaturation=-256\nLightness=-153\nContrast=-8\nText=0\n{}{}{}{}BackMode=2\n",
                v("Selected", lemon::MAIN),
                v("Highlight", lemon::MAIN),
                v("Mute", lemon::MAIN),
                v("TextColor", lemon::TEXT)
            )
        }
    }
}

/// The Lemon and Citrus themes (Settings ▸ Theme ▸ Themes): skin `d`'s own colours as a theme file, marked with
/// `fl::COLORS_KEY` so either skin draws them exactly (spec: ui/theme-presets.md §B). The rest of the file is
/// `default_text(d)`, which is what FL reads.
pub fn skin_text(d: Design) -> String {
    format!("{}{}={}\n", default_text(d), fl::COLORS_KEY, d.key())
}

/// Lemon's palette `p` coloured by `th` (see `Retint`). Step faces are the theme's own (as Citrus draws them); the
/// fixed tokens drawn in the lemon key colour (lit steps, notes, key labels, the default clip, the project category)
/// follow the theme's selection colour; then what the theme colours directly (`fl::finish`).
fn retint(p: &mut Palette, th: &FlTheme) {
    let r = Retint::lemon(th);
    let citrus = fl::palette(th);
    let skin = p.clone();
    for name in Palette::NAMES {
        let c = skin.get(name).expect("token");
        let v = match fl::role(name) {
            fl::Role::Surface => r.surface(c),
            fl::Role::Accent => r.accent(c),
            fl::Role::Highlight => r.highlight(c),
            fl::Role::Text => r.text(c),
            fl::Role::Mute => r.mute(c),
            // A theme without step colours leaves the skin's own step faces (only re-greyed like its surfaces).
            fl::Role::StepEven if th.step_even.is_none() => r.surface(c),
            fl::Role::StepOdd if th.step_odd.is_none() => r.surface(c),
            fl::Role::StepEven | fl::Role::StepOdd => citrus.get(name).expect("token"),
            fl::Role::Fixed => match *name {
                "step_on" | "note_top" | "note_bottom" | "note_rim" | "note_text" | "note_sel_top" | "note_sel_bottom"
                | "note_sel_rim" | "note_sel_text" | "key_label" | "clip" | "cat_project" | "velocity" | "velocity_dot" => r.accent(c),
                "meter_low" | "meter_high" => r.highlight(c),
                _ => c,
            },
        };
        *p.get_mut(name).expect("token") = v;
    }
    fl::finish(p, th, skin.note_top, true);
    // White ink belongs to the skin's own blue: a theme's lit faces take the ink that reads on them.
    p.on_glyph = ink_on(p.on_bottom);
    p.pill_text = ink_on(p.pill);
    p.note_text = ink_on(p.note_top);
    p.note_sel_text = ink_on(p.note_sel_bottom);
    p.velocity_dot = ink_on(p.velocity);
    p.xf.retint = Some(r);
}

/// Text and glyphs on a coloured face: white while it stands out (relative luminance), else dark.
pub fn ink_on(face: Color) -> Color {
    let linear = |v: u8| (f32::from(v) / 255.0).powf(2.2);
    let light = 0.2126 * linear(face.r) + 0.7152 * linear(face.g) + 0.0722 * linear(face.b);
    // White at 2.6 : 1 or better, as macOS letters its own blue, red and purple buttons.
    if 1.05 / (light + 0.05) >= 2.6 { lemon::ON_MAIN } else { Color::rgb(0x10151b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color, b: Color) -> f32 {
        (a.hsl().2 - b.hsl().2).abs()
    }

    /// Adjustments start from the skin's own colours as a theme: Citrus's is the stock Dark theme; Lemon's colours
    /// Lemon as it is (within rounding), so the first knob turn changes only what it turns.
    #[test]
    fn default_text_is_the_skins_own_colours() {
        assert!(FlTheme::parse(&default_text(Design::Citrus)).is_stock());
        let own = palette(Design::Lemon, None);
        let th = FlTheme::parse(&default_text(Design::Lemon));
        assert!(!th.is_stock());
        let p = palette(Design::Lemon, Some(&th));
        let worst = Palette::NAMES
            .iter()
            .map(|n| {
                let (a, b) = (own.get(n).unwrap(), p.get(n).unwrap());
                let d = [a.r.abs_diff(b.r), a.g.abs_diff(b.g), a.b.abs_diff(b.b)].into_iter().max().unwrap();
                (d, *n)
            })
            .max()
            .unwrap();
        assert!(worst.0 <= 12, "{worst:?}");
        assert_eq!(p.a(0x2d7cd0), own.a(0x2d7cd0), "accents stay Lemon's Main");
    }

    #[test]
    fn standard_playlist_bar_groups_have_visible_contrast() {
        for design in Design::ALL {
            let p = palette(design, None);
            assert!((0.045..0.08).contains(&contrast(p.grid, p.grid_alt)), "{design:?}");
        }
    }

    #[test]
    fn classic_is_unchanged() {
        assert_eq!(palette(Design::Citrus, None), Palette::default());
        let th = FlTheme::parse("Hue=120\nSaturation=60\nLightness=-90\nContrast=0\nSelected=16744576\n");
        // The skin is the imported palette. The final pass also derives the
        // Traditional meter colors and honors explicit meter overrides.
        assert_eq!(skin_palette(Design::Citrus, Some(&th)), fl::palette(&th));
        let p = palette(Design::Citrus, Some(&th));
        assert_eq!(p.trad_meter_low_bottom, p.a(0xb6db4d));
        assert_eq!(p.trad_meter_hot_top, Color::rgb(0xeec757));
        assert_eq!(p.trad_meter_clip_top, p.meter_clip);
        let mut custom = th.clone();
        custom.meters = vec![Color::rgb(0x123456)];
        assert_eq!(palette(Design::Citrus, Some(&custom)).trad_meter_low_bottom, custom.meters[0]);
    }

    #[test]
    fn lemon_uses_the_brand_colours() {
        let p = palette(Design::Lemon, None);
        assert!(p.style.lemon());
        assert_eq!(p.toolbar, lemon::DARK);
        assert_eq!(p.pill, lemon::MAIN);
        assert_eq!(p.on_glyph, lemon::ON_MAIN);
        // Role-mapped literals follow the design: Classic's raised grey lands on the raised button's
        // (its blue a touch stronger), orange highlights on Main.
        let g = p.s(0x505355);
        assert!(g.r.abs_diff(p.button_hi.r) <= 6 && g.r == g.g && g.b.abs_diff(g.g) <= 4, "{g} vs {}", p.button_hi);
        let (h, s, _) = p.h(0xfb9244).hsl();
        assert!((h - lemon::MAIN.hsl().0).abs() < 4.0 && s > 0.8, "{}", p.h(0xfb9244));
        assert_eq!(p.a(0xa8e44a), lemon::MAIN);
    }

    #[test]
    fn lemon_text_is_readable() {
        let p = palette(Design::Lemon, None);
        for (fg, bg) in [
            (p.text, p.window_title),
            (p.text_dim, p.window_title),
            (p.glyph, p.toolbar),
            (p.menu_text, p.menu_panel),
            (p.browser_folder, p.browser_list),
            (p.pill_text, p.pill),
            (p.on_glyph, p.on_bottom),
            (p.menu_pop_text, p.menu_pop_hi),
            (p.name_text, p.name_button),
            (p.ruler_text, p.ruler),
            (p.slot_text_used, p.slot),
            (p.note_text, p.note_top),
        ] {
            assert!(contrast(fg, bg) >= 0.38, "{fg} on {bg}");
        }
    }

    /// A theme colours the Lemon skin (spec: ui/theme-presets.md "Skins"): Lemon's shapes stay, the theme's
    /// selection replaces Main, its surfaces are light where Citrus's clearly are, and text stays readable on them.
    #[test]
    fn themes_colour_lemon() {
        for (name, text) in crate::presets::PRESETS {
            let th = FlTheme::parse(text);
            let p = palette(Design::Lemon, Some(&th));
            assert!(p.style.lemon(), "{name}");
            assert_eq!(p.accent, th.selected.unwrap(), "{name}");
            assert_eq!(p.a(0xa8e44a), th.selected.unwrap(), "{name}");
            let citrus = palette(Design::Citrus, Some(&th));
            // Light where Citrus is clearly light, dark where it is clearly dark (a mid-grey theme may sit either side).
            let (l, cl) = (p.toolbar.hsl().2, citrus.toolbar.hsl().2);
            assert!(!(cl > 0.6 && l <= 0.5) && !(cl < 0.4 && l >= 0.5), "{name}: light like Citrus ({l} vs {cl})");
            for (fg, bg) in [(p.text, p.window_title), (p.glyph, p.toolbar), (p.menu_text, p.menu_panel), (p.name_text, p.name_button)] {
                assert!(contrast(fg, bg) >= 0.3, "{name}: {fg} on {bg}");
            }
        }
    }

    /// A theme's pale text colour stays as pale in the darker shades used for secondary text (Cobalt's turned vivid blue).
    #[test]
    fn secondary_text_is_no_more_vivid_than_the_themes_text() {
        let chroma = |c: Color| c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
        for (name, text) in crate::presets::PRESETS {
            let p = palette(Design::Lemon, Some(&FlTheme::parse(text)));
            let most = f32::from(chroma(p.text)).max(12.0) * 1.25;
            for c in [p.text_dim, p.text_faint] {
                assert!(f32::from(chroma(c)) <= most, "{name}: {c} against {}", p.text);
            }
        }
    }

    #[test]
    fn names_round_trip() {
        for d in Design::ALL {
            assert_eq!(Design::parse(d.name()), Some(d));
            assert_eq!(Design::parse(d.key()), Some(d));
            assert_eq!(FlTheme::parse(&skin_text(d)).colors, Some(d));
        }
        assert_eq!(Design::Lemon.next(), Design::Citrus);
        assert_eq!(Design::parse("Classic"), Some(Design::Citrus));
    }
}
