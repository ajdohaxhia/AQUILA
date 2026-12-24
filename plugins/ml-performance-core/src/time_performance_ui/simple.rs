// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{
    BG, DIM, EDGE, FIELD, Gui, INK, LABEL, PURPLE, PerformancePanel, SMALL, TEAL, WELL, face,
    library,
};
use crate::time::{PERFORMANCE_PAD, TimeDisplay};
use crate::time_performance::{Curve, Point};
use lemon_small_fx::view::{Hit, Model, Target, ViewState};
use nih_plug::prelude::GuiContext;
use os_ui::{Canvas, Color, Font, Rect};
use std::sync::{Arc, atomic::Ordering::Relaxed};

pub const SIMPLE_TAB: Rect = Rect::new(17., 39., 72., 22.);
pub const ADVANCED_TAB: Rect = Rect::new(94., 39., 91., 22.);
const SEARCH: Rect = Rect::new(17., 101., 254., 30.);
const CLEAR: Rect = Rect::new(246., 103., 23., 26.);
const CATEGORY: Rect = Rect::new(279., 101., 171., 30.);
const IMPORT: Rect = Rect::new(458., 101., 89., 30.);
const RESULTS: Rect = Rect::new(17., 144., 530., 304.);
const PREVIOUS: Rect = Rect::new(17., 460., 93., 30.);
const NEXT: Rect = Rect::new(454., 460., 93., 30.);
const APPLY: Rect = Rect::new(579., 423., 227., 37.);
const PAGE: usize = 9;
const TITLE: Font = Font::new(13).bold();

#[derive(Default)]
pub(super) struct Browser {
    query: String,
    category: usize,
    first: usize,
    indices: Vec<usize>,
    dirty: bool,
    selected: Option<usize>,
    category_open: bool,
    search_focus: bool,
    message: Option<String>,
}

impl Browser {
    pub fn library_changed(&mut self) {
        self.dirty = true;
        self.category = 0;
        self.selected = None;
        self.first = 0;
    }

    fn rebuild(&mut self, entries: &[library::Entry]) {
        if !self.dirty {
            return;
        }
        let query = self.query.to_lowercase();
        self.indices = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                if self.category != 0 && self.category != entry.category() {
                    return false;
                }
                if query.trim().is_empty() {
                    return true;
                }
                let name = entry.name().to_lowercase();
                let category = library::CATEGORIES[entry.category()].to_ascii_lowercase();
                query
                    .split_whitespace()
                    .all(|word| name.contains(word) || category.contains(word))
            })
            .map(|(i, _)| i)
            .collect();
        self.first = 0;
        self.selected = None;
        self.dirty = false;
    }

    fn page(&mut self, next: bool) {
        let before = self.first;
        if next {
            if self.first + PAGE < self.indices.len() {
                self.first += PAGE;
            }
        } else {
            self.first = self.first.saturating_sub(PAGE);
        }
        if self.first != before {
            self.selected = None;
        }
    }
}

pub struct StepPreview {
    pub time: [i32; 16],
    pub volume: [i32; 16],
    pub interpolation: i32,
    pub phase: f32,
}

impl StepPreview {
    fn lanes(&self) -> (Curve, Curve) {
        let to_value = |v| f64::from(v) * 0.001;
        let time = self
            .time
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                Point::new(
                    i as f64 / 15.,
                    to_value(v),
                    [0, 2, 10][self.interpolation as usize],
                )
            })
            .collect();
        let mut volume: Vec<_> = self
            .volume
            .iter()
            .enumerate()
            .map(|(i, &v)| Point::new(i as f64 / 16., to_value(v), 2))
            .collect();
        volume.push(Point::new(1., to_value(self.volume[15]), 2));
        (Curve(time), Curve(volume))
    }
}

pub fn tabs(c: &mut Canvas, state: &ViewState, simple: bool) {
    let hover = |r: Rect| state.mouse.is_some_and(|(x, y)| r.contains(x, y));
    face(c, SIMPLE_TAB, "Simple", simple, hover(SIMPLE_TAB));
    face(c, ADVANCED_TAB, "Advanced", !simple, hover(ADVANCED_TAB));
}

fn card(index: usize) -> Rect {
    Rect::new(
        17. + (index % 3) as f32 * 179.,
        144. + (index / 3) as f32 * 104.,
        172.,
        96.,
    )
}

fn category_row(i: usize) -> Rect {
    Rect::new(
        38. + (i % 2) as f32 * 231.,
        145. + (i / 2) as f32 * 29.,
        222.,
        25.,
    )
}

fn categories(entries: &[library::Entry]) -> impl Iterator<Item = (usize, &'static str)> + '_ {
    library::CATEGORIES
        .into_iter()
        .enumerate()
        .filter(|(i, _)| *i == 0 || entries.iter().any(|entry| entry.category() == *i))
}

fn spark<const N: usize>(c: &mut Canvas, rect: Rect, curve: &Curve, tint: Color) {
    let points: [(f32, f32); N] = std::array::from_fn(|i| {
        let x = i as f64 / (N - 1) as f64;
        (
            rect.x + rect.w * x as f32,
            rect.bottom() - rect.h * curve.value(x) as f32,
        )
    });
    c.polyline(&points, 1.65, tint);
}

fn graph(c: &mut Canvas, rect: Rect, curve: &Curve, tint: Color, phase: Option<f32>) {
    c.fill_rrect(rect, 5., WELL);
    c.stroke_rrect(rect, 5., 1., EDGE);
    let plot = rect.inset(7.);
    for i in 1..4 {
        let x = plot.x + i as f32 * plot.w / 4.;
        c.line(x, plot.y, x, plot.bottom(), 1., EDGE);
    }
    c.line(plot.x, plot.cy(), plot.right(), plot.cy(), 1., EDGE);
    spark::<129>(c, plot, curve, tint);
    if let Some(phase) = phase {
        let x = plot.x + phase.clamp(0., 1.) * plot.w;
        c.line(x, plot.y, x, plot.bottom(), 1., INK);
    }
}

fn draw_card(c: &mut Canvas, r: Rect, entry: &library::Entry, selected: bool, hover: bool) {
    let fill = if selected {
        Color::rgb(0x20433e)
    } else if hover {
        Color::rgb(0x2d3747)
    } else {
        FIELD
    };
    c.fill_rrect(r, 7., fill);
    c.stroke_rrect(r, 7., 1., if selected { TEAL } else { EDGE });
    c.text_clip(TITLE, r.x + 10., r.y + 8., r.w - 20., INK, entry.name());
    c.text_clip(
        SMALL,
        r.x + 10.,
        r.y + 27.,
        r.w - 20.,
        DIM,
        library::CATEGORIES[entry.category()],
    );
    let tray = Rect::new(r.x + 8., r.y + 47., r.w - 16., 40.);
    c.fill_rrect(tray, 4., WELL);
    let lane = Rect::new(tray.x + 6., tray.y + 4., tray.w - 12., 13.);
    if let Some(pattern) = entry.pattern() {
        let lower = Rect::new(lane.x, lane.y + 18., lane.w, lane.h);
        c.line(lane.x, tray.y + 20., lane.right(), tray.y + 20., 1., EDGE);
        spark::<41>(c, lane, &pattern.time, TEAL);
        spark::<41>(c, lower, &pattern.volume, PURPLE);
    } else if let library::Entry::Envelope { nodes, .. } = entry {
        spark::<41>(c, Rect::new(lane.x, lane.y, lane.w, 30.), nodes, TEAL);
    }
}

impl PerformancePanel {
    pub fn render_simple(
        &self,
        c: &mut Canvas,
        model: &dyn Model,
        state: &ViewState,
        display: &TimeDisplay,
        steps: Option<&StepPreview>,
    ) -> Vec<Hit> {
        c.begin_frame(None);
        c.clear(BG);
        c.fill_rect_gradient(Rect::new(0., 0., 836., 69.), FIELD.shade(0.10), FIELD, 0.0);
        c.line(0., 68., 836., 68., 1., EDGE);
        os_ui::kit::lemon::lemon_mark(c, 23.0, 22.0, 5.0, INK);
        c.text(
            Font::condensed(25, 0).bold(),
            36.,
            7.,
            INK,
            "ML TIME SHAPER",
        );
        tabs(c, state, true);
        let hover = |r: Rect| state.mouse.is_some_and(|(x, y)| r.contains(x, y));
        let mix = Rect::new(699., 16., 120., 34.);
        face(
            c,
            mix,
            &format!("Mix  {}", model.text("mix")),
            false,
            hover(mix),
        );
        let hits = vec![
            Hit {
                r: Rect::new(13., 5., 190., 31.),
                t: Target::Logo,
            },
            Hit {
                r: mix,
                t: Target::Knob("mix".into()),
            },
        ];

        let mut gui = self.gui.lock().unwrap();
        let visible = os_plugkit::visibility::time_shaper_library();
        if visible {
            gui.ensure_library();
        }
        let Gui {
            simple: browser,
            library: entries,
            ..
        } = &mut *gui;
        browser.rebuild(entries);
        let bank = self.bank.bank();
        let pad = self.p.v(PERFORMANCE_PAD) as usize;
        let active = if display.has_frames() && steps.is_none() {
            display.pad.load(Relaxed) as usize
        } else {
            pad
        };
        let current = &bank.0[active];
        let selected = if visible {
            browser.selected.and_then(|i| entries.get(i))
        } else {
            None
        };
        let preview = selected.map(|entry| {
            let mut pattern = bank.0[pad].clone();
            entry.load(&mut pattern, true);
            pattern
        });

        c.text(Font::new(16).bold(), 17., 76., INK, "Presets");
        if visible {
            c.fill_rrect(SEARCH, 5., WELL);
            c.stroke_rrect(
                SEARCH,
                5.,
                1.,
                if browser.search_focus { TEAL } else { EDGE },
            );
            let (x, y) = (SEARCH.x + 14., SEARCH.cy() - 2.);
            c.stroke_rrect(Rect::new(x - 4., y - 4., 8., 8.), 4., 1., DIM);
            c.line(x + 3., y + 3., x + 7., y + 7., 1., DIM);
            let text = if browser.query.is_empty() {
                "Search presets"
            } else {
                &browser.query
            };
            c.text_clip(
                TITLE,
                SEARCH.x + 29.,
                SEARCH.y + 7.,
                SEARCH.w - 58.,
                if browser.query.is_empty() { DIM } else { INK },
                text,
            );
            if !browser.query.is_empty() {
                face(c, CLEAR, "×", false, hover(CLEAR));
            } else if browser.search_focus {
                c.line(
                    SEARCH.x + 28.,
                    SEARCH.y + 8.,
                    SEARCH.x + 28.,
                    SEARCH.bottom() - 8.,
                    1.,
                    TEAL,
                );
            }
            let label = format!("{}  ▾", library::CATEGORIES[browser.category]);
            face(c, CATEGORY, &label, browser.category_open, hover(CATEGORY));
            face(c, IMPORT, "Import…", false, hover(IMPORT));
            for (i, &entry) in browser
                .indices
                .iter()
                .skip(browser.first)
                .take(PAGE)
                .enumerate()
            {
                let r = card(i);
                draw_card(
                    c,
                    r,
                    &entries[entry],
                    browser.selected == Some(entry),
                    hover(r),
                );
            }
            let count = browser.indices.len();
            if count > 0 {
                let end = (browser.first + PAGE).min(count);
                if browser.first > 0 {
                    face(c, PREVIOUS, "‹ Previous", false, hover(PREVIOUS));
                }
                if end < count {
                    face(c, NEXT, "Next ›", false, hover(NEXT));
                }
                c.text_center(
                    SMALL,
                    Rect::new(115., 460., 335., 30.),
                    DIM,
                    &format!("{}–{} of {} presets", browser.first + 1, end, count),
                );
            } else {
                c.text_center(
                    TITLE,
                    Rect::new(17., 195., 530., 70.),
                    DIM,
                    "No presets match your search.",
                );
            }
            if let Some(message) = &browser.message {
                c.text_clip(SMALL, 120., 480., 326., DIM, message);
            }
            if browser.category_open {
                let menu = Rect::new(
                    27.,
                    136.,
                    469.,
                    16. + categories(entries).count().div_ceil(2) as f32 * 29.,
                );
                c.fill_rrect(menu, 7., WELL);
                c.stroke_rrect(menu, 7., 1., EDGE);
                for (row, (i, name)) in categories(entries).enumerate() {
                    let r = category_row(row);
                    face(c, r, name, browser.category == i, hover(r));
                }
            }
        } else {
            c.text(
                TITLE,
                17.,
                112.,
                DIM,
                "Preset library hidden in Workspace Visibility.",
            );
        }

        let panel = Rect::new(565., 77., 256., 414.);
        c.fill_rrect(panel, 8., FIELD);
        c.stroke_rrect(panel, 8., 1., EDGE);
        let (name, subtitle) = if let Some(entry) = selected {
            (entry.name(), "Preset preview".to_string())
        } else if steps.is_some() {
            ("Current step pattern", "Active in this project".to_string())
        } else {
            (
                current.name.as_str(),
                format!("Active on Pad {}", active + 1),
            )
        };
        c.text_clip(TITLE, 580., 92., 227., INK, name);
        c.text_clip(SMALL, 580., 113., 227., DIM, &subtitle);
        let step_lanes = steps.map(StepPreview::lanes);
        let (time, volume) = if let Some(pattern) = &preview {
            (&pattern.time, &pattern.volume)
        } else if let Some((time, volume)) = &step_lanes {
            (time, volume)
        } else {
            (&current.time, &current.volume)
        };
        let playhead = (preview.is_none()
            && display.has_frames()
            && os_plugkit::visibility::time_shaper_visuals())
        .then(|| {
            steps.map_or_else(
                || f32::from_bits(display.pad_phase.load(Relaxed)),
                |v| v.phase,
            )
        });
        c.text(LABEL, 580., 145., TEAL, "Time");
        c.text_right(SMALL, 805., 146., DIM, "Playback offset");
        graph(c, Rect::new(579., 164., 227., 92.), time, TEAL, playhead);
        c.text(LABEL, 580., 274., PURPLE, "Volume");
        c.text_right(SMALL, 805., 275., DIM, "Gain");
        graph(
            c,
            Rect::new(579., 293., 227., 92.),
            volume,
            PURPLE,
            playhead,
        );
        if preview.is_some() {
            c.text_clip(
                SMALL,
                579.,
                399.,
                227.,
                DIM,
                &format!("Replaces the pattern on Pad {}", pad + 1),
            );
            face(
                c,
                APPLY,
                &format!("Load to Pad {}", pad + 1),
                true,
                hover(APPLY),
            );
        } else if visible {
            c.text_center(SMALL, APPLY, DIM, "Select a preset to preview its curves");
        }
        hits
    }

    pub fn click_simple(&self, x: f32, y: f32, context: Option<&Arc<dyn GuiContext>>) -> bool {
        if !os_plugkit::visibility::time_shaper_library() {
            return false;
        }
        let mut gui = self.gui.lock().unwrap();
        gui.ensure_library();
        let Gui {
            simple: browser,
            library: entries,
            ..
        } = &mut *gui;
        browser.rebuild(entries);
        let at = |r: Rect| r.contains(x, y);
        browser.search_focus = at(SEARCH);
        if browser.category_open {
            if let Some((_, (i, _))) = categories(entries)
                .enumerate()
                .find(|(row, _)| at(category_row(*row)))
            {
                browser.category = i;
                browser.dirty = true;
            }
            browser.category_open = false;
            return true;
        }
        if at(SEARCH) {
            if at(CLEAR) {
                browser.query.clear();
                browser.dirty = true;
            }
        } else if at(CATEGORY) {
            browser.category_open = true;
        } else if at(IMPORT) {
            let file = rfd::FileDialog::new()
                .add_filter(
                    "Supported preset files",
                    &["vst3", "dll", "xml", "fnv", "mltime"],
                )
                .pick_file();
            if let Some(path) = file {
                let result = match path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref()
                {
                    Some("xml" | "fnv" | "mltime") => {
                        let mut bank = self.bank.bank();
                        let pad = self.p.v(PERFORMANCE_PAD) as usize;
                        gui.edit = pad;
                        let volume = std::mem::replace(&mut gui.volume, false);
                        let result = self.import_file(&path, &mut bank, &gui);
                        gui.volume = volume;
                        result.map(|()| {
                            self.commit_bank(bank, Some(pad), context);
                            None
                        })
                    }
                    _ => library::read_installed(&path).map(Some),
                };
                match result {
                    Ok(Some(entries)) => {
                        gui.set_library(entries);
                        gui.simple.query.clear();
                        gui.simple.message = None;
                    }
                    Ok(None) => {
                        gui.simple.selected = None;
                        gui.simple.message = Some("Preset loaded".into());
                    }
                    Err(error) => gui.simple.message = Some(error),
                }
            }
        } else if at(PREVIOUS) || at(NEXT) {
            browser.page(at(NEXT));
        } else if at(APPLY) {
            if let Some(entry) = browser.selected.and_then(|i| entries.get(i)) {
                let pad = self.p.v(PERFORMANCE_PAD) as usize;
                let mut bank = self.bank.bank();
                entry.load(&mut bank.0[pad], true);
                self.commit_bank(bank, Some(pad), context);
                browser.selected = None;
                browser.message = None;
                gui.edit = pad;
            }
        } else if let Some(i) = (0..PAGE).find(|&i| at(card(i))) {
            browser.selected = browser.indices.get(browser.first + i).copied();
            browser.message = None;
        } else {
            return false;
        }
        true
    }

    pub fn simple_character(&self, key: char) -> bool {
        let mut gui = self.gui.lock().unwrap();
        let browser = &mut gui.simple;
        if key == '\u{1b}'
            && (browser.search_focus || browser.category_open || browser.selected.is_some())
        {
            browser.search_focus = false;
            browser.category_open = false;
            browser.selected = None;
            return true;
        }
        if !browser.search_focus {
            return false;
        }
        match key {
            '\r' | '\n' => {
                browser.search_focus = false;
                let Gui {
                    simple, library, ..
                } = &mut *gui;
                simple.rebuild(library);
                simple.selected = simple.indices.first().copied();
            }
            '\u{8}' => {
                browser.query.pop();
                browser.dirty = true;
            }
            c if !c.is_control() && browser.query.chars().count() < 80 => {
                browser.query.push(c);
                browser.dirty = true;
            }
            _ => {}
        }
        true
    }

    pub fn simple_wheel(&self, x: f32, y: f32, notches: f32) -> bool {
        if !RESULTS.contains(x, y)
            || notches == 0.
            || !os_plugkit::visibility::time_shaper_library()
        {
            return false;
        }
        let mut gui = self.gui.lock().unwrap();
        if !gui.simple.category_open {
            let Gui {
                simple, library, ..
            } = &mut *gui;
            simple.rebuild(library);
            simple.page(notches < 0.);
        }
        true
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn search_input(&self, x: f32, y: f32) -> Option<(String, f32, f32)> {
        if !SEARCH.contains(x, y)
            || CLEAR.contains(x, y)
            || !os_plugkit::visibility::time_shaper_library()
        {
            return None;
        }
        let gui = self.gui.lock().unwrap();
        (!gui.simple.category_open)
            .then(|| (gui.simple.query.clone(), SEARCH.x + 29., SEARCH.y + 4.))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn search_entered(&self, text: &str) {
        let mut gui = self.gui.lock().unwrap();
        gui.simple.query = text
            .chars()
            .filter(|ch| !ch.is_control())
            .take(80)
            .collect();
        gui.simple.dirty = true;
    }

    pub fn leave_simple(&self, closing: bool) {
        let mut gui = self.gui.lock().unwrap();
        if closing {
            gui.simple = Browser {
                dirty: true,
                ..Default::default()
            };
        } else {
            gui.simple.search_focus = false;
            gui.simple.category_open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Unit, specs,
        time::{PERFORMANCE, Time},
    };
    use lemon_small_fx::params::FxParams;

    fn click(panel: &dyn lemon_small_fx::editor::Extension, rect: Rect) {
        assert!(panel.click(rect.cx(), rect.cy(), None));
    }

    #[test]
    fn simple_preset_search_previews_then_loads_without_changing_the_other_pads() {
        let p = Arc::new(FxParams::new(&specs::TIME));
        let dsp = Time::default();
        dsp.rhythm.load(None);
        let panel = dsp.panel(p.clone());
        assert_eq!(p.v(PERFORMANCE), 0);
        click(&*panel, SEARCH);
        for ch in "CHOPS 8".chars().chain(['\r']) {
            assert!(panel.character(ch));
        }
        assert_eq!(
            p.v(PERFORMANCE),
            0,
            "search and preview must leave Steps active"
        );
        click(&*panel, APPLY);
        assert_eq!(
            p.v(PERFORMANCE),
            1,
            "loading a library pattern enables Performance"
        );
        let params = dsp.plugin_params(p.clone());
        let text = &params.serialize_fields()[crate::time_performance::STATE_KEY];
        let bank: crate::time_performance::Bank = serde_json::from_str(text).unwrap();
        assert_eq!(bank.0[0].name, "8 Chops");
        let original = crate::time_performance::Bank::default();
        assert_eq!(bank.0[1..], original.0[1..]);

        click(&*panel, ADVANCED_TAB);
        assert_eq!(
            p.v(PERFORMANCE),
            1,
            "switching tabs must leave the sound running"
        );
        panel.editor_closed();
        click(&*panel, SEARCH);
        assert!(panel.character('r'), "the editor opens on Simple again");
    }
}
