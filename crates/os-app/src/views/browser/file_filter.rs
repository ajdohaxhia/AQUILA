// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Item, Row};

pub(crate) const VISIBILITY: &str = "visible_browser-file-filters";
const PREF: &str = "browser_file_filters";
pub(crate) const AUDIO_EXTENSIONS: &[&str] = &["wav", "mp3", "ogg", "flac", "aif", "aiff", "m4a", "wv", "rx2", "rex", "rcy"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Audio,
    Video,
    Midi,
    NativePreset,
    Vst3Preset,
    Vst2Preset,
    Project,
    Archive,
    Document,
    Other,
}

impl Kind {
    pub(crate) const CHOICES: [(Self, &'static str); 10] = [
        (Self::Audio, "Audio"),
        (Self::Video, "Video"),
        (Self::Midi, "MIDI"),
        (Self::NativePreset, "AQUILA presets"),
        (Self::Vst3Preset, "VST3 presets"),
        (Self::Vst2Preset, "VST2 presets and banks"),
        (Self::Project, "Projects"),
        (Self::Archive, "Archives"),
        (Self::Document, "Documents"),
        (Self::Other, "Other files"),
    ];

    fn from_path(path: &Path) -> Self {
        let ext = path.extension();
        let is = |known: &str| ext.is_some_and(|ext| ext.eq_ignore_ascii_case(known));
        if AUDIO_EXTENSIONS.iter().any(|known| is(known)) {
            Self::Audio
        } else if crate::scoring::video::EXTENSIONS.iter().any(|known| is(known)) {
            Self::Video
        } else if crate::midi_file::is_midi_path(path) {
            Self::Midi
        } else if crate::presets::is_preset_file(path) {
            if is("vstpreset") { Self::Vst3Preset }
            else if is(crate::presets::EXT) { Self::NativePreset }
            else { Self::Vst2Preset }
        } else if crate::project_files::is_project(path) || crate::project_files::is_exchange_project_path(path) {
            Self::Project
        } else if ["zip", "rar", "7z", "tar", "gz"].iter().any(|known| is(known)) {
            Self::Archive
        } else if ["txt", "url", "pdf", "nfo", "rtf", "htm", "html", "md", "doc", "docx"]
            .iter().any(|known| is(known))
        {
            Self::Document
        } else {
            Self::Other
        }
    }

    fn supported(self) -> bool {
        matches!(self, Self::Audio | Self::Video | Self::Midi | Self::NativePreset | Self::Vst3Preset | Self::Vst2Preset | Self::Project)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extensions {
    Show,
    Hide,
}

impl Extensions {
    pub(crate) fn label(self) -> &'static str {
        match self { Self::Show => "Show extensions", Self::Hide => "Hide extensions" }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub(crate) supported_only: bool,
    pub(crate) custom: bool,
    hidden: Vec<Kind>,
    show: Vec<String>,
    hide: Vec<String>,
}

impl Filter {
    pub(crate) fn load() -> Self {
        crate::prefs::text(PREF).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub(crate) fn save(&self) {
        if let Ok(text) = serde_json::to_string(self) {
            crate::prefs::set_text(PREF, &text);
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.supported_only || self.custom
    }

    pub(crate) fn shown(&self, kind: Kind) -> bool {
        !self.hidden.contains(&kind)
    }

    pub(crate) fn toggle(&mut self, kind: Kind) {
        if self.shown(kind) { self.hidden.push(kind); }
        else { self.hidden.retain(|&hidden| hidden != kind); }
        self.custom = true;
        self.supported_only = false;
    }

    pub(crate) fn extensions(&self, target: Extensions) -> &[String] {
        match target { Extensions::Show => &self.show, Extensions::Hide => &self.hide }
    }

    pub(crate) fn set_extensions(&mut self, target: Extensions, text: &str) -> Result<(), &'static str> {
        let mut extensions = Vec::new();
        for entry in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|s| !s.is_empty()) {
            let ext = entry.strip_prefix("*.").or_else(|| entry.strip_prefix('.')).unwrap_or(entry);
            if ext.is_empty() || !ext.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') {
                return Err("Enter file extensions separated by commas, such as wav, flac");
            }
            extensions.push(ext.to_ascii_lowercase());
        }
        extensions.sort_unstable();
        extensions.dedup();
        match target { Extensions::Show => self.show = extensions, Extensions::Hide => self.hide = extensions }
        self.custom = true;
        self.supported_only = false;
        Ok(())
    }

    pub(crate) fn reset_custom(&mut self) {
        self.custom = false;
        self.hidden.clear();
        self.show.clear();
        self.hide.clear();
    }

    pub(crate) fn allows_path(&self, path: &Path) -> bool {
        self.allows(Kind::from_path(path), Some(path))
    }

    fn allows(&self, kind: Kind, path: Option<&Path>) -> bool {
        if self.supported_only { return kind.supported(); }
        if !self.custom { return true; }
        let ext = path.and_then(Path::extension);
        let contains = |rules: &[String]| ext.is_some_and(|ext| rules.iter().any(|rule| ext.eq_ignore_ascii_case(rule)));
        !contains(&self.hide) && (self.shown(kind) || contains(&self.show))
    }

    pub(super) fn allows_row(&self, row: &Row) -> bool {
        if row.open.is_some() { return true; }
        if let Some(path) = &row.path {
            return self.allows_path(path);
        }
        if matches!(row.item, Item::Preset(_)) {
            return self.allows(Kind::NativePreset, Some(Path::new("factory.ospreset")));
        }
        true
    }
}
