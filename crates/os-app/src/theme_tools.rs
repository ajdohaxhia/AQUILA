// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Standard theme tools. Favorites and slots are local preview preferences.
//! Pins live in theme text. The clipboard and comparison last only for this edit.
use super::*;
use crate::settings_file as prefs;

pub const FAVORITES: &str = "theme-favorite-swatches";
pub const SLOTS: [&str; 4] = [
    "theme-slot-1",
    "theme-slot-2",
    "theme-slot-3",
    "theme-slot-4",
];
const TONES: [&str; 4] = ["hue", "saturation", "brightness", "contrast"];

#[derive(Debug, Default)]
pub(crate) struct Tools {
    pub before: bool,
    copied: Option<Color>,
    tone: Option<[Option<String>; 4]>,
    pub(crate) replace: Option<usize>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tool {
    Amount(usize, f32, f32),
    Compare,
    Copy(Color),
    Favorite(Color),
    Paste(&'static str),
    Pin(&'static str, Color),
    CopyTone(&'static str),
    PasteTone(&'static str),
    Save(usize),
    Load(usize),
}
pub fn visible(s: &State) -> bool {
    s.featured_palette().is_none() && crate::workspace_visibility::shown(TOOLS_VISIBLE)
}
pub(super) fn lock_key(k: &str) -> String {
    format!("MLStudioStyle.lock-{k}")
}
fn tone_key(area: &str, k: &str) -> String {
    format!("MLStudioStyle.tone-{area}-{k}")
}
fn favorites() -> Vec<Color> {
    prefs::get(FAVORITES)
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(Color::parse)
        .take(8)
        .collect()
}
fn tool(ui: &mut Ui, r: Rect, x: f32, w: f32, hit: Tool, name: &str, hint: &str, on: bool) {
    button(
        ui,
        Rect::new(r.x + x, r.y + 2., w, 24.),
        Hit::Tool(hit),
        name,
        hint,
        on,
    );
}
pub(super) fn paint(ui: &mut Ui, s: &State, r: Rect, t: &Palette) {
    let state = s.settings.advanced_theme.as_ref().map(|e| &e.tools);
    let before = state.is_some_and(|e| e.before);
    tool(
        ui,
        r,
        0.,
        121.,
        Tool::Compare,
        if before {
            "Show edits"
        } else {
            "Show original"
        },
        "Compare workspace colors with the start of this edit",
        before,
    );
    let mut low = Vec::new();
    for (area, text, face) in [
        ("Titles", t.text, t.window_title),
        ("Toolbar", t.glyph, t.toolbar),
        ("Menus", t.menu_text, t.menu_panel),
        ("Rack", t.name_text, t.name_button),
        ("Browser", t.browser_folder, t.browser_list),
        ("Buttons", t.on_glyph, t.on_top),
        ("Mode", t.pill_text, t.pill),
        (
            "Tabs",
            t.settings_tab_selected_text,
            t.settings_tab_selected_face,
        ),
        (
            "Playlist",
            t.playlist_bar_selected_text,
            t.playlist_bar_selected,
        ),
    ] {
        let ratio = crate::theme_library::contrast(text, face);
        if ratio < crate::theme_library::READABLE {
            low.push(format!("{area} {ratio:.1}"));
        }
    }
    let status = if low.is_empty() {
        "Text contrast OK".to_owned()
    } else {
        format!("Low contrast  •  {}", low.join("  /  "))
    };
    ui.c.text_clip(
        Font::new(12),
        r.x + 130.,
        r.y + 7.,
        r.w - 132.,
        if low.is_empty() {
            ui.t.text_dim
        } else {
            ui.t.text
        },
        &status,
    );
    let line = Rect::new(r.x, r.y + 31., r.w, 28.);
    ui.c.text(Font::new(12), r.x, r.y + 38., ui.t.text, "Favorites");
    let copied = state.and_then(|e| e.copied);
    let fav = favorites();
    if fav.is_empty() {
        ui.c.text(
            Font::new(12),
            r.x + 82.,
            r.y + 38.,
            ui.t.text_dim,
            "Use + on a color to save it here.",
        );
    }
    for (i, c) in fav.into_iter().enumerate() {
        let chip = Rect::new(line.x + 82. + 34. * i as f32, line.y + 2., 29., 23.);
        button(
            ui,
            chip,
            Hit::Tool(Tool::Copy(c)),
            "",
            &format!("Copy {} for pasting", hex(c)),
            copied == Some(c),
        );
        ui.c.fill_rrect(chip.inset(3.), 3., c);
    }
    if let Some(c) = copied {
        ui.c.text(
            Font::new(12),
            r.x + 363.,
            r.y + 38.,
            ui.t.text,
            &format!("Copied {}", hex(c)),
        );
        if favorites().contains(&c) {
            tool(
                ui,
                line,
                r.w - 88.,
                85.,
                Tool::Favorite(c),
                "Remove",
                "Remove copied favorite",
                false,
            );
        }
    }
    let line = Rect::new(r.x, r.y + 64., r.w, 28.);
    ui.c.text(Font::new(12), r.x, r.y + 71., ui.t.text, "Quick slots");
    let w = (r.w - 86.) / 4.;
    for (i, key) in SLOTS.iter().enumerate() {
        let x = 82. + i as f32 * w;
        let stored = prefs::read(|st| st.get(key).is_some_and(|v| !v.is_empty()));
        let confirm = state.is_some_and(|e| e.replace == Some(i));
        if stored {
            tool(
                ui,
                line,
                x,
                w * 0.42,
                Tool::Load(i),
                &format!("{}", i + 1),
                "Preview this saved theme",
                false,
            );
        } else {
            ui.c.text(
                Font::new(12),
                r.x + x + 12.,
                r.y + 71.,
                ui.t.text_dim,
                &(i + 1).to_string(),
            );
        }
        tool(
            ui,
            line,
            x + w * 0.42 + 2.,
            w * 0.58 - 7.,
            Tool::Save(i),
            if confirm { "Replace?" } else { "Save" },
            "Save this appearance in a local slot",
            confirm,
        );
    }
}
pub(super) fn swatch(
    ui: &mut Ui,
    s: &State,
    r: Rect,
    token: &'static str,
    c: Color,
    text: &str,
    clean: bool,
) {
    let x = 421.;
    let pinned = fl::get_key(text, &lock_key(token)).is_some();
    let starred = favorites().contains(&c);
    let scale = ((r.w - x) / 204.).clamp(0.65, 1.);
    let mut left = x;
    let mut item = |w: f32, action, label: &str, hint: &str, on| {
        tool(ui, r, left, w * scale - 3., action, label, hint, on);
        left += w * scale;
    };
    item(
        31.,
        Tool::Favorite(c),
        if starred { "−" } else { "+" },
        if starred {
            "Remove favorite"
        } else {
            "Add favorite"
        },
        starred,
    );
    item(49., Tool::Copy(c), "Copy", "Copy the visible color", false);
    if s.settings
        .advanced_theme
        .as_ref()
        .is_some_and(|e| e.tools.copied.is_some())
    {
        item(53., Tool::Paste(token), "Paste", "Use copied color", false);
    } else {
        left += 53. * scale;
    }
    if !clean
        && !token.starts_with("skin_")
        && !token.starts_with("note_group_")
        && !token.starts_with("detail_")
    {
        tool(
            ui,
            r,
            left,
            66. * scale,
            Tool::Pin(token, c),
            if pinned { "Unlock" } else { "Lock" },
            "Keep the displayed color through palette and tone adjustments",
            pinned,
        );
    }
}
pub(super) fn area(ui: &mut Ui, s: &State, r: Rect, group: &str) {
    if !crate::workspace_visibility::shown(AREA_VISIBILITY) {
        return;
    }
    let Some(&(id, _, _)) = SECTIONS.iter().find(|(_, title, _)| *title == group) else {
        return;
    };
    if !STYLES
        .iter()
        .any(|f| f.key.starts_with("tone-") && style_section(f.key) == group)
    {
        return;
    }
    tool(
        ui,
        r,
        129.,
        102.,
        Tool::CopyTone(id),
        "Copy tone",
        "Copy hue, saturation, brightness and contrast",
        false,
    );
    if s.settings
        .advanced_theme
        .as_ref()
        .is_some_and(|e| e.tools.tone.is_some())
    {
        tool(
            ui,
            r,
            237.,
            105.,
            Tool::PasteTone(id),
            "Paste tone",
            "Apply the four copied adjustments",
            false,
        );
    }
}

fn limits(i: usize) -> (f32, f32, f32) {
    let def = &STYLES[i];
    let Values::Number(max) = def.values else {
        unreachable!()
    };
    let (min, default) = match def.key {
        "ghost-width" => (0.5, 1.),
        "playlist-head-width" | "piano-head-width" => (1., 1.5),
        "focus-intensity" | "shadow-strength" | "row-opacity" | "picture-tint" => (0., 0.),
        "selection-opacity" => (0., 12.),
        "disabled-brightness" | "ghost-opacity" | "velocity-opacity" => (0., 43.),
        _ => (0., 100.),
    };
    (min, max, default)
}
pub(super) fn slider(ui: &mut Ui, r: Rect, index: usize, text: &str) {
    if r.w < 460. {
        return;
    }
    let (min, max, default) = limits(index);
    let value = fl::get_key(text, &style_key(index))
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
        .clamp(min, max);
    let rail = Rect::new(r.x + 400., r.cy() - 2., r.w - 414., 4.);
    let hit = Hit::Tool(Tool::Amount(index, rail.x, rail.w));
    ui.hit(
        rail.outset(7.),
        Action::Settings(SAct::ThemeEditor(hit)),
        STYLES[index].label,
    );
    settings::slider_track(ui, rail, r.cy(), (value - min) / (max - min));
}
impl App {
    pub(crate) fn theme_amount(&mut self, index: usize, x: f32, w: f32) {
        if self.state.settings.advanced_theme.is_none() {
            return;
        }
        let (min, max, _) = limits(index);
        let value = min + ((self.mouse.0 - x) / w).clamp(0., 1.) * (max - min);
        let value = if max <= 4. {
            (value * 4.).round() / 4.
        } else {
            value.round()
        };
        let text = self.editor_source_text();
        self.theme_edit(fl::set_key(&text, &style_key(index), &value.to_string()));
    }

    pub(super) fn theme_tool(&mut self, hit: Tool) {
        if !visible(&self.state) {
            return;
        }
        let text = self.editor_source_text();
        let Some(edit) = self.state.settings.advanced_theme.as_mut() else {
            return;
        };
        let tools = &mut edit.tools;
        let replace = tools.replace.take();
        if hit != Tool::Compare {
            tools.before = false;
        }
        match hit {
            Tool::Amount(index, x, w) => {
                self.theme_mark(Step::Other);
                self.drag = Some(crate::app::Drag::ThemeAmount { index, x, w });
                self.theme_amount(index, x, w);
            }
            Tool::Compare => tools.before = !tools.before,
            Tool::Copy(c) => {
                tools.copied = Some(c);
                self.state.message = Some(format!("Copied {}", hex(c)));
            }
            Tool::Pin(key, color) => {
                let key = lock_key(key);
                let next = if fl::get_key(&text, &key).is_some() {
                    fl::remove_key(&text, &key)
                } else {
                    fl::set_key(&text, &key, &hex(color))
                };
                self.apply_editor_text(next);
            }
            Tool::Paste(key) => {
                if let Some(c) = tools.copied {
                    let next = if self.edits_clean_modern_surface(key) {
                        mixer_skin::set_color(
                            &text,
                            Scope::CleanModern,
                            Part::Panel,
                            mixer_skin::PANEL_SURFACE,
                            c,
                        )
                    } else {
                        set_color(&text, key, c)
                    };
                    self.apply_editor_text(next);
                }
            }
            Tool::Favorite(c) => {
                let mut fav = favorites();
                if let Some(i) = fav.iter().position(|v| *v == c) {
                    fav.remove(i);
                } else if fav.len() < 8 {
                    fav.push(c);
                } else {
                    self.state.message =
                        Some("Eight favorites saved. Remove a favorite first.".into());
                    self.invalidate();
                    return;
                }
                self.theme_mark(Step::Other);
                prefs::write(
                    FAVORITES,
                    &fav.into_iter().map(hex).collect::<Vec<_>>().join(" "),
                );
            }
            Tool::CopyTone(id) => {
                tools.tone =
                    Some(TONES.map(|k| fl::get_key(&text, &tone_key(id, k)).map(str::to_owned)));
                self.state.message = Some("Area adjustments copied".into());
            }
            Tool::PasteTone(id) => {
                if let Some(values) = tools.tone.clone() {
                    let mut next = text;
                    for (k, v) in TONES.into_iter().zip(values) {
                        let key = tone_key(id, k);
                        next = if let Some(value) = v {
                            fl::set_key(&next, &key, &value)
                        } else {
                            fl::remove_key(&next, &key)
                        };
                    }
                    self.apply_editor_text(next);
                }
            }
            Tool::Save(i) => {
                if replace != Some(i) && prefs::get(SLOTS[i]).is_some_and(|s| !s.is_empty()) {
                    tools.replace = Some(i);
                } else if let Ok(value) = serde_json::to_string(&(self.design().key(), text)) {
                    self.theme_mark(Step::Other);
                    prefs::write(SLOTS[i], &value);
                    self.state.message = Some(format!("Saved slot {}. Apply to keep it.", i + 1));
                }
            }
            Tool::Load(i) => {
                if let Some(value) = prefs::get(SLOTS[i])
                    && let Ok((skin, text)) = serde_json::from_str::<(String, String)>(&value)
                    && let Some(design) = os_theme::Design::parse(&skin)
                {
                    let mut next = self.snap_theme();
                    next.design = design;
                    next.text = Some(text.clone());
                    next.base = Some(text);
                    next.clear_native();
                    self.theme_mark(Step::Other);
                    self.theme_restore(next);
                }
            }
        }
        self.invalidate();
    }
}
