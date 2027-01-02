// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Simple mode: the program for somebody who begins. The menus, the bars and what a right click offers keep what a first
//! song needs; View > Simple mode brings the rest back. It only hides: a shortcut still works, the function search still
//! finds everything, and what was shown or hidden by hand (`workspace_visibility`) stays so. Whoever opens AQUILA for the
//! first time begins with it.

use std::collections::HashSet;
use std::sync::OnceLock;

use crate::prefs::Check;
use crate::views::menus::{ADD_MENU, HELP_MENU, OPTIONS_MENU, PATTERNS, TOOLS_MENU, VIEW};
use crate::workspace_visibility::GROUPS;

pub(crate) const MODE: Check = Check { key: "simple_mode", label: "Simple mode", default: false };

thread_local! { static WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

pub(crate) fn on() -> bool {
    !WHOLE.get() && crate::prefs::check(&MODE)
}

/// What `f` finds in the whole program, as with Simple mode off: the function search lists what the menus leave out.
pub(crate) fn whole<T>(f: impl FnOnce() -> T) -> T {
    let was = WHOLE.replace(true);
    let out = f();
    WHOLE.set(was);
    out
}

/// The first start of all.
pub(crate) fn begin() {
    crate::prefs::set_check(&MODE, true);
    crate::prefs::set_check(&crate::inspector::OPEN, false);
    crate::prefs::set_text("mixer_effects_panel_shown", "false");
}

/// What stays in the menus. EDIT has nothing to leave out.
const MENUS: [(usize, &[&str]); 7] = [
    (0, &["New", "New from template", "Open...", "Save", "Save as...", "Import", "Export audio...", "Export MP3...", "Restore backup...", "Exit"]),
    (ADD_MENU, &["More plugins...", "Sampler", "Audio clip", "Automation clip", "Effect", "Browse presets", "Manage plugins", "Pattern"]),
    (PATTERNS, &["New empty pattern...", "Rename and colour...", "Clone", "Delete", "Split by instrument", "Render to audio clip"]),
    (VIEW, &["Arranger", "Piano roll", "Instrument rack", "Mixer", "Browser", "Undo history", MODE.label]),
    (OPTIONS_MENU, &["MIDI settings", "Audio settings", "General settings", "Theme settings", "Manage plugins", "Project key and scale", "Project info",
        "Computer MIDI keyboard", crate::views::menus::METRONOME_LABEL, crate::views::menus::PRECOUNT_LABEL, crate::views::menus::LOOP_LABEL]),
    (TOOLS_MENU, &[crate::views::menus::ONE_CLICK_LABEL, "Chord progression tool...", "Stop sound"]),
    (HELP_MENU, &[crate::help::LABEL, "Tutorials", "Keyboard shortcuts", "Troubleshooting", "Report a bug", crate::change_log::LABEL, "Check for updates",
        "AQUILA website", "About...", "Support AQUILA"]),
];

/// Whether entry `label` of `menu` stays.
pub(crate) fn keeps(menu: usize, label: &str) -> bool {
    MENUS.iter().find(|m| m.0 == menu).is_none_or(|m| m.1.contains(&label))
}

/// What is left out elsewhere, as `workspace_visibility::GROUPS` names it; a group without names goes whole.
const HIDDEN: &[(&str, &[&str])] = &[
    ("Project import", &[]),
    ("Collaboration", &[]),
    ("Channel timing", &[]),
    ("Pattern tools", &["Score Editor", "Arrangement Score mode", "Pattern Score playhead and measure seeking", "Staff note entry", "Score export buttons",
        "Score notation tools", "MusicXML import", "Link instruments when grouping split patterns"]),
    ("Toolbar panels", &["Audio recording mode", "Automation recording mode", "Automation clip recording option"]),
    ("Input customization", &["Custom action buttons"]),
    ("Toolbar extras", &["AI control button when inactive", "Advanced AI editing and mix analysis tools", "Local Voice Assistant", "Create ARA shortcuts in Mixer",
        "Video soundtrack controls", "Video clip level control"]),
    ("Playlist", &["Bounce FX delta only", "Always display automation point values", "Tempo track and Time Warp", "Reference video track",
        "Extract reference video soundtrack", "Visuals lane", "Visual scene fade handles", "Visual scene automation controls", "Marker timebase controls",
        "Audio timing detection sensitivity", "Clip position lock", "Linked clip pitch", "Merge pattern and automation clips", "Bounce Master mix to Playlist",
        "Bounce routing preference", "Detailed grid settings", "Playlist regions", "Move slices to separate tracks", "Comping button",
        "Adjust clip gain in time selection", "Compound clip creation and brush", "Mix Prep", "Mix Prep routing options", "Vocal Align review markers"]),
    ("Piano Roll", &["Event panel ramps and note-property tilt gestures", "MIDI warp markers", "Stacked MIDI CC lanes", "Alt-drag pitch curves"]),
    ("Channel Rack", &["ML Hardware Synth in Add menus", "ML MIDI Out in Add menus and Edit MIDI shortcuts", "ML MIDI Out named CC maps",
        "ML MIDI Out tempo-synced LFO"]),
    ("Plugin windows", &["Plugin modulation sources", "Drag modulation target depth", "MIDI routing", "MIDI From and To on plug-ins", "Plug-in MIDI ports"]),
    ("Mixer", &["Align related tracks", "Analyze Mixer output in ARA", "Replace source playback in Mixer ARA", "SSL 360 Link in Channel Strip picker",
        "SSL 360 Link section pages", "Mapped controls in Channel Strip view", "Custom plug-in pages in Channel Strip Mixer", "Input delay compensation",
        "Mixer channel lock buttons", "Analog Console", "Console preamp controls", "Mixer hardware output selector"]),
    ("Settings tabs", &["Menus tab and customization shortcut", "Automation source in Link to controller", "Controls sequence editing tools"]),
];

/// What to do in an editor that has nothing in it yet, over the middle of `area`.
pub(crate) fn first_step(ui: &mut crate::app::Ui, area: os_ui::Rect, what: &'static str) {
    if !on() || area.w < 240.0 || area.h < 56.0 { return; }
    let what = crate::prefs::language::Language::current().text(what);
    let font = ui.c.fit_font(os_ui::Font::new(15), what, area.w - 60.0);
    let plate = os_ui::Rect::new(area.cx(), area.cy(), 0.0, 0.0).outset(17.0);
    let half = ui.c.text_width(font, what) / 2.0;
    let plate = os_ui::Rect::span(plate.x - half, plate.right() + half, plate.y, plate.bottom());
    ui.c.fill_rrect(plate, 8.0, ui.t.sunken_dark.with_alpha(215));
    ui.c.text_center(font, plate, ui.t.text, what);
}

fn keys_of(group: &str, names: &[&str]) -> Vec<&'static str> {
    GROUPS.iter().filter(|g| g.0 == group).flat_map(|g| g.1).filter(|row| names.is_empty() || names.contains(&row.0)).map(|row| row.1).collect()
}

/// Whether Simple mode leaves out what `key` shows.
pub(crate) fn hides(key: &str) -> bool {
    static KEYS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    on() && KEYS.get_or_init(|| HIDDEN.iter().flat_map(|(group, names)| keys_of(group, names)).collect()).contains(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::menus;

    /// Every name in the lists is one that the program has: a renamed entry would be left out, or come back, unseen.
    #[test]
    fn simple_mode_names_what_there_is() {
        for (group, names) in HIDDEN {
            let found = keys_of(group, names).len();
            assert!(found > 0 && (names.is_empty() || found == names.len()), "{group}: {found} of {}", names.len());
        }
        for (menu, names) in MENUS {
            let there: Vec<&str> = (0..).map_while(|i| menus::item_at(menu, i)).map(|item| item.label).collect();
            for name in names { assert!(there.contains(name), "{menu}: {name} not in {there:?}"); }
        }
    }

    /// It hides and changes nothing else: what was chosen by hand stays, and turned off everything is back.
    #[test]
    fn simple_mode_hides_and_brings_back() {
        use crate::workspace_visibility::shown;
        let app = crate::app::App::new(None);
        let rows = |app: &crate::app::App| menus::bar_model(&app.state).iter().map(|m| m.rows.len()).sum::<usize>();
        let (all, comp, lane) = (rows(&app), "visible_playlist-comp", crate::collaboration::VISIBLE);
        assert!(!on() && shown(comp) && shown(lane));
        begin();
        assert!(on() && !shown(comp) && !shown(lane) && !crate::prefs::check(&crate::inspector::OPEN) && !crate::mixer::effects_panel_shown());
        let few = rows(&app);
        assert!(few * 5 < all * 3, "{few} of {all}");
        assert!(menus::bar_model(&app.state)[menus::VIEW].rows.iter().any(|row| row.label == MODE.label && row.pick.is_some()));
        crate::settings_file::set_flag(lane, true);
        assert!(shown(lane), "chosen by hand");
        crate::prefs::set_check(&MODE, false);
        assert!(shown(comp));
    }
}
