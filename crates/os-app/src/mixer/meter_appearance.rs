// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Profile-owned display options for the Mixer meters.

use crate::{prefs::Combo, settings_file};
use os_theme::Color;

pub(crate) const FADER_PEAK: &str = "visible_mixer-full-fader-peak";
pub(crate) const SECTION: &str = "Mixer meters";
const STYLES: &[&str] = &["Original", "Mini meter", "Dot LEDs"];
const AMBER: Color = Color::rgb(0xffbd55);

pub(crate) const FULL_STYLE: Combo = Combo {
    key: "mixer_full_activity_style", label: "Full Mixer activity style", choices: STYLES, default: 0,
};
pub(crate) const TRADITIONAL_STYLE: Combo = Combo {
    key: "mixer_traditional_activity_style", label: "Traditional Mixer activity style", choices: STYLES, default: 0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    Full,
    Traditional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Original,
    MiniMeter,
    DotLeds,
}

impl Surface {
    pub(crate) const ALL: [Self; 2] = [Self::Full, Self::Traditional];

    pub(crate) const fn color_key(self) -> &'static str {
        match self {
            Self::Full => "mixer_full_activity_color",
            Self::Traditional => "mixer_traditional_activity_color",
        }
    }

    pub(crate) fn from_color_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|surface| surface.color_key() == key)
    }

    pub(crate) const fn color_label(self) -> &'static str {
        match self {
            Self::Full => "Full Mixer color",
            Self::Traditional => "Traditional Mixer color",
        }
    }

    pub(crate) fn custom_color(self) -> Option<Color> {
        settings_file::read(|st| st.get(self.color_key()).and_then(Color::parse))
    }

    pub(crate) fn set_color(self, color: Option<Color>) {
        let value = color.map(|c| format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)).unwrap_or_default();
        settings_file::write(self.color_key(), &value);
    }

    pub(crate) fn look(self) -> (Style, Color) {
        let combo = match self {
            Self::Full => FULL_STYLE,
            Self::Traditional => TRADITIONAL_STYLE,
        };
        settings_file::read(|st| {
            let style = match st.get(combo.key) {
                Some("Mini meter") => Style::MiniMeter,
                Some("Dot LEDs") => Style::DotLeds,
                _ => Style::Original,
            };
            (style, st.get(self.color_key()).and_then(Color::parse).unwrap_or(AMBER))
        })
    }
}
