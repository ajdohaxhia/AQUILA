// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Opt-in styling for the Standard theme. Copy colors only, never workspace
//! modes, project content, assets, toolbar layouts or transport preferences.
use crate::{Color, Palette, design, regions};

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub enum Look {
    #[default]
    Inherit,
    Clean,
    Smooth,
    Clear,
    Neon,
    Vintage,
}

impl Look {
    pub const CHOICES: &[&str] = &["Inherit", "Clean", "Smooth", "Clear", "3036", "2005"];

    fn parse(value: Option<String>) -> Self {
        match value.as_deref() {
            Some("Clean") => Self::Clean,
            Some("Smooth") => Self::Smooth,
            Some("Clear") => Self::Clear,
            Some("3036") => Self::Neon,
            Some("2005") => Self::Vintage,
            _ => Self::Inherit,
        }
    }

    pub fn palette(self) -> Option<&'static Palette> {
        Some(match self {
            Self::Inherit => return None,
            Self::Clean => design::graphite(),
            Self::Smooth => crate::ml_smooth::palette(),
            Self::Clear => crate::ml_clear::palette(),
            Self::Neon => design::neon_3036(),
            Self::Vintage => design::vintage_2005(),
        })
    }
}

pub const SIZE: &[&str] = &["Inherit", "-2", "-1", "0", "+1", "+2", "+3"];
pub const WEIGHT: &[&str] = &["Inherit", "Bold", "Italic", "Bold italic"];

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub struct Labels {
    pub delta: i8,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub struct Custom {
    pub bar: Look,
    pub frame: Look,
    pub controls: Look,
    pub shapes: Look,
    pub title_size: Option<u16>,
    pub labels: Labels,
    pub browser: Labels,
    pub toolbar: Labels,
    pub playlist: Labels,
    pub rack: Labels,
    pub mixer: Labels,
    pub piano: Labels,
    blend: [Option<u8>; regions::SECTIONS.len()],
    colors: [Look; regions::SECTIONS.len()],
}

impl Custom {
    pub fn rack_colors(&self) -> bool {
        self.colors[regions::SECTIONS
            .iter()
            .position(|(id, _, _)| *id == "rack")
            .unwrap()]
            != Look::Inherit
    }

    pub(crate) fn parse(get: &impl Fn(&str) -> Option<String>) -> Self {
        let look = |key| Look::parse(get(key));
        let size = |key| {
            get(key)?
                .parse::<i8>()
                .ok()
                .filter(|v| (-2..=3).contains(v))
        };
        let weight = get("labels-weight");
        let labels = Labels {
            delta: size("labels-size").unwrap_or_default(),
            bold: matches!(weight.as_deref(), Some("Bold" | "Bold italic")),
            italic: matches!(weight.as_deref(), Some("Italic" | "Bold italic")),
        };
        let local = |key| Labels {
            delta: size(key).unwrap_or(labels.delta),
            ..labels
        };
        let base = look("mix-base");
        let mut blend = [None; regions::SECTIONS.len()];
        let colors = std::array::from_fn(|i| {
            let id = regions::SECTIONS[i].0;
            let key = match id {
                "frames" => "mix-frames",
                "browser" => "mix-browser",
                "toolbar" => "mix-toolbar",
                "menus" | "settings-colors" => "mix-menus",
                "playlist" | "playlist-bar" => "mix-playlist",
                "mixer" | "mixer-labels" | "inspector" => "mix-mixer",
                "rack" => "mix-rack",
                "piano" => "mix-piano",
                "workspace" => "mix-workspace",
                "finishes" | "dials" => "mix-controls",
                // Leave dedicated per-channel note colors, insert artwork and
                // calibrated peak meter stops alone.
                _ => return Look::Inherit,
            };
            blend[i] = get(&format!("blend-{}", &key[4..]))
                .and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite())
                .map(|v| v.clamp(0.,100.).round() as u8);
            if blend[i] == Some(0) { return Look::Inherit; }
            match look(key) {
                Look::Inherit => base,
                chosen => chosen,
            }
        });
        Self {
            bar: look("window-bar"),
            frame: look("window-frame"),
            controls: look("window-controls"),
            shapes: look("window-shapes"),
            title_size: get("window-size")
                .and_then(|v| v.parse().ok())
                .filter(|v| (11..=18).contains(v)),
            labels,
            browser: local("labels-browser"),
            toolbar: local("labels-toolbar"),
            playlist: local("labels-playlist"),
            rack: local("labels-rack"),
            mixer: local("labels-mixer"),
            piano: local("labels-piano"),
            colors, blend,
        }
    }

    // Only at palette construction time. Explicit swatches win, followed
    // by the existing area adjustments. Inherit always uses the source theme.
    pub(crate) fn borrowed(
        &self,
        base: &Palette,
        explicit: &[(&'static str, Color)],
    ) -> Option<Vec<(&'static str, Color)>> {
        if self.colors.iter().all(|look| *look == Look::Inherit) {
            return None;
        }
        let sources = self.colors.map(Look::palette);
        let mut result = Vec::with_capacity(Palette::NAMES.len());
        for &name in Palette::NAMES {
            let area = regions::section(name);
            if let Some(i) = regions::SECTIONS
                .iter()
                .position(|(_, title, _)| area == *title)
                && let Some(source) = sources[i]
                && !explicit.iter().any(|(key, _)| *key == name)
                && crate::appearance::note_group_edge(name).is_none_or(|(group, side)| {
                    source.appearance.note_group_edges[side] & (1 << group) != 0
                })
                && let Some(color) = source.get(name)
            {
                let amount = self.blend[i].unwrap_or(100);
                let mixed = if amount == 100 { color } else {
                    base.get(name).unwrap_or(color).mix(color, f32::from(amount) / 100.)
                };
                result.push((name, mixed));
            }
        }
        result.extend_from_slice(explicit);
        Some(result)
    }
}
