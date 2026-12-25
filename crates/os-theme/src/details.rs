// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Standard appearance settings. All transformations happen at theme load.
use crate::{Color, FlTheme, Palette};

#[derive(Debug, Default, PartialEq, Clone, Copy)]
pub struct Details {
    pub focus: Option<f32>,
    pub shadow: Option<f32>,
    pub head_width: [Option<f32>; 2],
    pub head_alpha: [Option<u8>; 2],
    pub ghost_alpha: Option<u8>,
    pub velocity_alpha: Option<u8>,
    pub ghost_width: Option<f32>,
    pub ghost_fill: bool,
    pub wallpaper_fit: bool,
    pub wallpaper_light: Option<f32>,
    pub wallpaper_alpha: Option<f32>,
    pub wallpaper_tint: Option<f32>,
    pub rows: Option<u8>,
    pub selection: Option<u8>,
    pub hover: Option<f32>,
    pub disabled: Option<f32>,
    flags: u16,
}

impl Details {
    pub(crate) fn parse(get: &impl Fn(&str) -> Option<String>) -> Self {
        let n = |key, lo, hi| {
            get(key)?
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(lo, hi))
        };
        let amount = |key| n(key, 0., 100.).map(|v| v / 100.);
        let alpha = |key| amount(key).map(|v| (v * 255.).round() as u8);
        Self {
            focus: amount("focus-intensity"),
            shadow: amount("shadow-strength"),
            head_width: [
                n("playlist-head-width", 1., 4.),
                n("piano-head-width", 1., 4.),
            ],
            head_alpha: [alpha("playlist-head-opacity"), alpha("piano-head-opacity")],
            ghost_alpha: alpha("ghost-opacity"),
            velocity_alpha: alpha("velocity-opacity"),
            ghost_width: n("ghost-width", 0.5, 3.),
            ghost_fill: get("ghost-face").as_deref() == Some("Filled"),
            wallpaper_fit: get("picture-mode").as_deref() == Some("Fit"),
            wallpaper_light: n("picture-brightness", 0., 200.).map(|v| v / 100.),
            wallpaper_alpha: amount("picture-opacity"),
            wallpaper_tint: amount("picture-tint"),
            rows: alpha("row-opacity"),
            selection: alpha("selection-opacity"),
            hover: n("hover-strength", 0., 200.).map(|v| v / 100.),
            disabled: amount("disabled-brightness"),
            ..Default::default()
        }
    }

    pub(crate) fn accents(
        &mut self,
        colors: &[(&'static str, Color)],
    ) -> Option<Vec<(&'static str, Color)>> {
        let mut result = Vec::new();
        for &(name, color) in colors {
            let targets: &[&str] = match name {
                "detail_primary" => &[
                    "accent",
                    "active_button_face",
                    "indicator_on",
                    "playlist_bar_selected",
                    "settings_tab_selected_face",
                    "mixer_channel_header_selected",
                    "browser_tab_outline",
                    "on_top",
                    "on_bottom",
                ],
                "detail_secondary" => &[
                    "pill",
                    "browser_search",
                    "add_hover",
                    "mixer_action_hover",
                    "playlist_bar_hover",
                ],
                _ => continue,
            };
            for &target in targets {
                if !colors.iter().any(|(key, _)| *key == target) {
                    result.push((target, color));
                }
            }
        }
        if result.is_empty() {
            return None;
        }
        result.extend_from_slice(colors);
        Some(result)
    }
    pub fn head(self, p: &Palette, piano: bool, width: f32) -> (Color, f32) {
        let i = usize::from(piano);
        let c = if piano && self.enabled("detail_piano_head") {
            p.detail_piano_head
        } else if !piano && self.enabled("detail_playlist_head") {
            p.detail_playlist_head
        } else {
            p.playhead
        };
        (
            c.with_alpha(self.head_alpha[i].unwrap_or(c.a)),
            self.head_width[i].unwrap_or(width),
        )
    }
    pub fn selection_colors(
        self,
        p: &Palette,
        fill: Color,
        edge: Color,
        alpha: u8,
    ) -> (Color, Color) {
        let fill = if self.enabled("detail_marquee") {
            p.detail_marquee
        } else {
            fill
        };
        let edge = if self.enabled("detail_edge") {
            p.detail_edge
        } else {
            edge
        };
        (fill.with_alpha(self.selection.unwrap_or(alpha)), edge)
    }
    pub fn enabled(self, key: &str) -> bool {
        self.flags & bit(key) != 0
    }
}

fn bit(key: &str) -> u16 {
    match key {
        "detail_primary" => 1 << 0,
        "detail_secondary" => 1 << 1,
        "detail_focus_title" => 1 << 2,
        "detail_focus_edge" => 1 << 3,
        "detail_playlist_head" => 1 << 4,
        "detail_piano_head" => 1 << 5,
        "detail_ghost" => 1 << 6,
        "detail_ghost_velocity" => 1 << 7,
        "detail_wallpaper" => 1 << 8,
        "detail_row" => 1 << 9,
        "detail_marquee" => 1 << 10,
        "detail_edge" => 1 << 11,
        _ => 0,
    }
}

pub(crate) fn finish(p: &mut Palette, theme: &FlTheme) {
    for &(key, _) in theme.color_overrides.iter().chain(&theme.locked) {
        p.appearance.details.flags |= bit(key);
    }
    let d = p.appearance.details;
    if let Some(v) = d.hover {
        let lift = |base: Color, hi: Color| {
            if v <= 1. {
                base.mix(hi, v)
            } else {
                hi.shade((v - 1.) * 0.24)
            }
        };
        p.button_hi = lift(p.button, p.button_hi);
        p.menu_drop_hi = lift(p.menu_drop, p.menu_drop_hi);
        p.menu_pop_hi = lift(p.menu_pop, p.menu_pop_hi);
        p.playlist_bar_hover = lift(p.playlist_bar_face, p.playlist_bar_hover);
        p.mixer_action_hover = lift(p.mixer_action_face, p.mixer_action_hover);
        for key in ["playlist_bar_hover", "mixer_action_hover"] {
            if let Some(role) = crate::chrome::Chrome::for_key(key) {
                p.appearance.chrome_overrides |= role.bit();
            }
        }
    }
    if let Some(v) = d.disabled {
        p.glyph_dim = p.button.mix(p.glyph, v);
        p.button_disabled = p.sunken.mix(p.button, v);
        p.menu_drop_disabled = p.menu_drop.mix(p.menu_drop_text, v);
        p.menu_pop_dim = p.menu_pop.mix(p.menu_pop_text, v);
    }
    // A pin captures the displayed shade after area adjustments, not the input swatch.
    for &(key, value) in &theme.locked {
        if let Some(slot) = p.get_mut(key) {
            *slot = value;
        }
        if let Some(role) = crate::chrome::Chrome::for_key(key) {
            p.appearance.chrome_overrides |= role.bit();
        }
    }
}
