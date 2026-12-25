// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::acid::{KEYS, Pattern, RATES, SCALES, STEPS};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const LIME: Color = Color::rgb(0xeaff39);
const CYAN: Color = Color::rgb(0x39e4db);
const AMBER: Color = Color::rgb(0xffbf43);
const OSC: Rect = Rect::new(10., 80., 797., 253.);
const FILTER_PANEL: Rect = Rect::new(820., 80., 754., 253.);
const CONTROLS_PANEL: Rect = Rect::new(10., 333., 1564., 187.);
const SEQUENCE: Rect = Rect::new(10., 535., 1564., 379.);
const SAW: Rect = Rect::new(44., 176., 110., 39.);
const SQUARE: Rect = Rect::new(44., 229., 110., 39.);
const OSC_POWER: Rect = Rect::new(746., 95., 42., 28.);
const FILTER_POWER: Rect = Rect::new(1513., 95., 42., 28.);
const PREVIEW: Rect = Rect::new(814., 549., 44., 36.);
const PREV_STEPS: Rect = Rect::new(354., 549., 38., 36.);
const NEXT_STEPS: Rect = Rect::new(478., 549., 38., 36.);
const KEY: Rect = Rect::new(875., 549., 112., 36.);
const SCALE: Rect = Rect::new(1016., 549., 235., 36.);
const RATE: Rect = Rect::new(1282., 549., 113., 36.);
pub(crate) const REROLL: Rect = Rect::new(1429., 549., 126., 36.);

const GRID_LEFT: f32 = 139.;
const GRID_WIDTH: f32 = 1422.;
const GRID_TOP: f32 = 603.;
const PITCH_Y: f32 = 650.;
const ROW_H: f32 = 60.;
const STEP_W: f32 = GRID_WIDTH / STEPS as f32;

fn col(step: usize) -> f32 {
    GRID_LEFT + STEP_W * step as f32
}

fn note_name(note: u8) -> String {
    format!("{}{}", KEYS[note as usize % 12], note / 12 - 1)
}

fn note_rect(step: usize) -> Rect {
    Rect::new(col(step) + 9., PITCH_Y + 8., STEP_W - 18., 36.)
}

fn checkbox(step: usize, row: usize) -> Rect {
    Rect::new(
        col(step) + (STEP_W - 22.) * 0.5,
        PITCH_Y + (row + 1) as f32 * ROW_H + 10.,
        22.,
        22.,
    )
}

fn panel(u: &mut Ui, r: Rect) {
    u.c.fill_rect_gradient(r, Color::rgb(0x0f1d25), Color::rgb(0x0b151b), 12.);
    u.c.stroke_rrect(r, 12., 1.2, Color::rgb(0x283b46));
}

fn button(u: &mut Ui, rect: Rect, label: &str, active: bool) {
    if active {
        soft_glow(u.c, rect, LIME, 0.17);
        u.c.fill_rect_gradient(rect, LIME, Color::rgb(0xd7ed2f), 5.);
    } else {
        u.c.fill_rrect(
            rect,
            5.,
            Color::rgb(if u.hover(rect) { 0x192b33 } else { 0x0b151d }),
        );
        u.c.stroke_rrect(rect, 5., 1., Color::rgb(0x3a4d56));
    }
    u.c.text_center(
        font(15),
        rect,
        if active {
            Color::rgb(0x101508)
        } else {
            theme_ink()
        },
        label,
    );
}

fn scope(u: &mut Ui<'_>, r: Rect) {
    u.c.fill_rect_gradient(r, Color::rgb(0x040b10), Color::rgb(0x0b1b22), 8.);
    for i in 1..16 {
        let x = r.x + r.w * i as f32 / 16.;
        u.c.fill_rect(Rect::new(x, r.y, 1., r.h), theme_line().with_alpha(50));
    }
    for i in 1..5 {
        let y = r.y + r.h * i as f32 / 5.;
        u.c.fill_rect(Rect::new(r.x, y, r.w, 1.), theme_line().with_alpha(50));
    }
}

pub(super) fn paint(u: &mut Ui, params: &WaveParams) {
    let pattern = *params.acid.read().unwrap();
    for rect in [OSC, FILTER_PANEL, CONTROLS_PANEL, SEQUENCE] {
        panel(u, rect);
    }
    u.c.text(font(23).bold(), 43., 97., theme_ink(), "ACID BASS OSC");
    u.c.text(font(23).bold(), 848., 97., theme_ink(), "FILTER (LOW-PASS)");
    power(u.c, OSC_POWER, pattern.oscillator);
    power(u.c, FILTER_POWER, pattern.filter);
    button(u, SAW, "SAW", !pattern.square);
    button(u, SQUARE, "SQUARE", pattern.square);

    let r = Rect::new(180., 139., 605., 157.);
    scope(u, r);
    let wave: Vec<_> = (0..=320)
        .map(|i| {
            let x = i as f32 / 320.;
            let phase = (4.0 * x).fract();
            let value = if pattern.square {
                ((2.0 * phase - 0.81) * 5.0).tanh()
            } else {
                2.0 * phase - 1.0
            };
            (r.x + 2. + (r.w - 4.) * x, r.cy() - 0.35 * r.h * value)
        })
        .collect();
    luminous(
        u.c,
        &wave,
        2.5,
        if pattern.oscillator {
            LIME
        } else {
            theme_dim()
        },
    );

    let r = Rect::new(840., 139., 713., 157.);
    scope(u, r);
    let cutoff = crate::controls::cutoff(u.m.plain(SETTINGS[ACID_CUTOFF].id));
    let resonance = u.m.norm(SETTINGS[ACID_RESONANCE].id);
    let response: Vec<_> = (0..=220)
        .map(|i| {
            let x = i as f32 / 220.;
            let f = 20.0 * 1000.0_f32.powf(x);
            let ratio = f / cutoff;
            let damping = 1.18 - 0.96 * resonance;
            let magnitude = ((1.0 - ratio * ratio).powi(2) + (damping * ratio).powi(2))
                .sqrt()
                .recip()
                / (1.0 + (ratio * 0.32).powi(4)).sqrt();
            let db = if pattern.filter {
                20.0 * magnitude.log10()
            } else {
                0.0
            };
            (
                r.x + x * r.w,
                r.y + r.h * ((12.0 - db) / 50.0).clamp(0.06, 0.99),
            )
        })
        .collect();
    glowing_area(u.c, &response, r.bottom(), LIME);
    for f in [20_f32, 100., 1000., 10_000., 20_000.] {
        let x = (r.x + r.w * (f / 20.).log10() / 3.0).clamp(r.x + 20., r.right() - 20.);
        let text = if f < 1000. {
            format!("{f} Hz")
        } else {
            format!("{} kHz", f / 1000.)
        };
        u.c.text_center(
            font(11),
            Rect::new(x - 28., 299., 56., 23.),
            theme_dim(),
            &text,
        );
    }

    for (i, label) in [
        "Cutoff",
        "Resonance",
        "Env Mod",
        "Decay",
        "Accent",
        "Slide",
        "Drive",
    ]
    .iter()
    .enumerate()
    {
        u.dial(
            ACID_CUTOFF + i,
            205. + i as f32 * 198.,
            421.,
            label,
            LIME,
            43.,
        );
    }

    u.c.text(font(25).bold(), 33., 552., theme_ink(), "ACID SEQUENCER");
    let previewing = params.acid_preview.load(Relaxed);
    button(u, PREVIEW, if previewing { "■" } else { "▶" }, previewing);
    for (r, title) in [
        (KEY, KEYS[pattern.key as usize]),
        (SCALE, SCALES[pattern.scale as usize].0),
        (RATE, RATES[pattern.rate as usize].0),
    ] {
        dropdown(u.c, r, title, theme_ink(), u.hover(r));
    }
    button(u, REROLL, "REROLL", true);

    let pages = pattern.length().div_ceil(STEPS);
    let page = params.acid_page.load(Relaxed).min(pages - 1);
    if pages > 1 {
        button(u, PREV_STEPS, "‹", false);
        button(u, NEXT_STEPS, "›", false);
        u.c.text_center(
            font(15),
            Rect::new(PREV_STEPS.right(), 549., 86., 36.),
            theme_ink(),
            &format!("{} / {pages}", page + 1),
        );
    }
    let active = params.acid_step.load(Relaxed);
    let bottom = SEQUENCE.bottom() - 21.;
    u.c.fill_rrect(
        Rect::new(24., GRID_TOP, 1535., bottom - GRID_TOP),
        6.,
        Color::rgb(0x071217),
    );
    if active as usize / STEPS == page {
        u.c.fill_rect(
            Rect::new(
                col(active as usize % STEPS),
                GRID_TOP,
                STEP_W,
                bottom - GRID_TOP,
            ),
            LIME.with_alpha(25),
        );
    }
    for row in 0..=4 {
        let y = PITCH_Y + ROW_H * row as f32;
        u.c.fill_rect(Rect::new(25., y, 1534., 1.), theme_line().with_alpha(112));
    }
    for (row, name) in ["Note", "Gate", "Slide", "Accent"].iter().enumerate() {
        u.c.text(
            font(17),
            44.,
            PITCH_Y + 16. + row as f32 * ROW_H,
            theme_ink(),
            name,
        );
    }
    for (i, step) in pattern.page(page).iter().enumerate() {
        let step_index = page * STEPS + i;
        u.c.fill_rect(
            Rect::new(col(i), GRID_TOP, 1., bottom - GRID_TOP),
            theme_dim().with_alpha(if i % 4 == 0 && i > 0 { 160 } else { 55 }),
        );
        u.c.text_center(
            font(16),
            Rect::new(col(i), GRID_TOP, STEP_W, 46.),
            if step_index == active as usize {
                LIME
            } else {
                theme_ink()
            },
            &(step_index + 1).to_string(),
        );
        if step_index >= pattern.length() {
            continue;
        }
        let note = if step.gate {
            note_name(pattern.pitch(step.offset))
        } else {
            "–".into()
        };
        let cell = note_rect(i);
        dropdown(
            u.c,
            cell,
            &note,
            if step.gate { theme_ink() } else { theme_dim() },
            u.hover(cell),
        );
        for (row, (on, tint)) in [(step.gate, LIME), (step.slide, CYAN), (step.accent, AMBER)]
            .into_iter()
            .enumerate()
        {
            let r = checkbox(i, row);
            let base = if on {
                tint.with_alpha(if step.gate { 255 } else { 110 })
            } else {
                Color::rgb(0x17262e)
            };
            u.c.fill_rrect(r, 4., base);
            u.c.stroke_rrect(
                r,
                4.,
                1.,
                if u.hover(r) {
                    tint
                } else {
                    Color::rgb(0x41535d)
                },
            );
        }
    }
}

#[derive(Clone, Copy)]
enum Menu {
    Key,
    Scale,
    Rate,
    Note(usize, u8),
}

impl Menu {
    fn bounds(self) -> Rect {
        let (anchor, len, columns, width) = match self {
            Self::Key => (KEY, 12, 1, KEY.w),
            Self::Scale => (SCALE, SCALES.len(), 1, SCALE.w),
            Self::Rate => (RATE, RATES.len(), 1, RATE.w),
            Self::Note(i, max) => (
                note_rect(i % STEPS),
                max as usize + 2,
                if max > 24 { 4 } else { 2 },
                if max > 24 { 280. } else { 172. },
            ),
        };
        Rect::new(
            anchor.x.min(1567. - width),
            anchor.bottom() + 4.,
            width,
            8. + len.div_ceil(columns) as f32 * 23.,
        )
    }

    fn entries(self, pattern: Pattern) -> Vec<(String, Option<u8>, bool)> {
        match self {
            Self::Key => KEYS
                .iter()
                .enumerate()
                .map(|(v, name)| (name.to_string(), Some(v as u8), v == pattern.key as usize))
                .collect(),
            Self::Scale => SCALES
                .iter()
                .enumerate()
                .map(|(v, (name, _))| {
                    (name.to_string(), Some(v as u8), v == pattern.scale as usize)
                })
                .collect(),
            Self::Rate => RATES
                .iter()
                .take(if pattern.voicing.is_some() {
                    RATES.len()
                } else {
                    4
                })
                .enumerate()
                .map(|(v, (name, _))| (name.to_string(), Some(v as u8), v == pattern.rate as usize))
                .collect(),
            Self::Note(i, max) => {
                let step = pattern.step(i);
                let degrees = SCALES[pattern.scale as usize].1;
                std::iter::once(("Rest".into(), None, !step.gate))
                    .chain(
                        (0..=max)
                            .filter(|n| degrees.contains(&(n % 12)))
                            .map(|offset| {
                                (
                                    note_name(pattern.pitch(offset)),
                                    Some(offset),
                                    step.gate && step.offset == offset,
                                )
                            }),
                    )
                    .collect()
            }
        }
    }

    fn cell(self, index: usize) -> Rect {
        let r = self.bounds();
        let columns = match self {
            Self::Note(_, 0..=24) => 2,
            Self::Note(..) => 4,
            _ => 1,
        };
        let column = (index % columns) as f32;
        let width = (r.w - 8.) / columns as f32;
        Rect::new(
            r.x + 4. + column * width,
            r.y + 4. + (index / columns) as f32 * 23.,
            width,
            23.,
        )
    }

    fn choose(self, choice: Option<u8>, pattern: &mut Pattern) {
        match self {
            Self::Key => pattern.key = choice.unwrap(),
            Self::Scale => pattern.set_scale(choice.unwrap()),
            Self::Rate => pattern.rate = choice.unwrap(),
            Self::Note(i, _) if i < pattern.length() => {
                let step = &mut pattern.page_mut(i / STEPS)[i % STEPS];
                if let Some(offset) = choice {
                    step.offset = offset;
                }
                step.gate = choice.is_some();
            }
            Self::Note(..) => {}
        }
    }
}

#[derive(Default)]
pub(crate) struct Editor {
    menu: Option<Menu>,
    edits: Vec<String>,
}

impl Editor {
    pub(crate) fn close_menu(&mut self) {
        self.menu = None;
    }

    pub(crate) fn take_edits(&mut self) -> Vec<String> {
        std::mem::take(&mut self.edits)
    }

    pub(crate) fn update(&mut self, params: &WaveParams, edit: impl FnOnce(&mut Pattern)) {
        let mut current = params.acid.write().unwrap();
        let before = *current;
        edit(&mut current);
        if before != *current {
            if self.edits.len() >= 64 {
                self.edits.remove(0);
            }
            self.edits.push(
                serde_json::json!({"fields": {crate::acid::FIELD: before.encode()}}).to_string(),
            );
        }
    }

    pub(crate) fn paint_menu(
        &self,
        c: &mut Canvas,
        params: &WaveParams,
        mouse: Option<(f32, f32)>,
    ) -> bool {
        let Some(menu) = self.menu else { return false };
        let r = menu.bounds();
        c.fill_rrect(
            Rect::new(r.x + 2., r.y + 3., r.w, r.h),
            6.,
            Color::rgb(0x02070a).with_alpha(200),
        );
        c.fill_rrect(r, 6., Color::rgb(0x14232d));
        c.stroke_rrect(r, 6., 1., Color::rgb(0x49606b));
        let pattern = *params.acid.read().unwrap();
        for (i, (label, _, selected)) in menu.entries(pattern).into_iter().enumerate() {
            let cell = menu.cell(i);
            if mouse.is_some_and(|(x, y)| cell.contains(x, y)) || selected {
                c.fill_rrect(cell, 3., Color::rgb(0x2a4048));
            }
            c.text(
                font(14),
                cell.x + 8.,
                cell.y + 5.,
                if selected { LIME } else { theme_ink() },
                &label,
            );
        }
        true
    }

    pub(crate) fn click(&mut self, x: f32, y: f32, params: &WaveParams) -> bool {
        if let Some(menu) = self.menu.take() {
            let pattern = *params.acid.read().unwrap();
            if let Some((_, (_, choice, _))) = menu
                .entries(pattern)
                .into_iter()
                .enumerate()
                .find(|(i, _)| menu.cell(*i).contains(x, y))
            {
                self.update(params, |pattern| menu.choose(choice, pattern));
            }
            return true;
        }
        if PREVIEW.contains(x, y) {
            params.acid_preview.fetch_xor(true, Relaxed);
            return true;
        }
        let (length, max) = {
            let pattern = params.acid.read().unwrap();
            (pattern.length(), pattern.max_offset())
        };
        let pages = length.div_ceil(STEPS);
        let page = params.acid_page.load(Relaxed).min(pages - 1);
        if pages > 1 && (PREV_STEPS.contains(x, y) || NEXT_STEPS.contains(x, y)) {
            let next = if PREV_STEPS.contains(x, y) {
                page + pages - 1
            } else {
                page + 1
            };
            params.acid_page.store(next % pages, Relaxed);
            return true;
        }
        if REROLL.contains(x, y) {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let clock = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            self.update(params, |pattern| {
                pattern.reroll(clock.as_nanos() as u64 ^ COUNTER.fetch_add(1, Relaxed))
            });
            params.acid_page.store(0, Relaxed);
            return true;
        }
        for (rect, menu) in [(KEY, Menu::Key), (SCALE, Menu::Scale), (RATE, Menu::Rate)] {
            if rect.contains(x, y) {
                self.menu = Some(menu);
                return true;
            }
        }
        if [OSC_POWER, FILTER_POWER, SAW, SQUARE]
            .iter()
            .any(|r| r.contains(x, y))
        {
            self.update(params, |pattern| {
                if OSC_POWER.contains(x, y) {
                    pattern.oscillator = !pattern.oscillator;
                }
                if FILTER_POWER.contains(x, y) {
                    pattern.filter = !pattern.filter;
                }
                if SAW.contains(x, y) {
                    pattern.square = false;
                }
                if SQUARE.contains(x, y) {
                    pattern.square = true;
                }
            });
            return true;
        }
        for i in 0..(length - page * STEPS).min(STEPS) {
            if note_rect(i).contains(x, y) {
                self.menu = Some(Menu::Note(page * STEPS + i, max));
                return true;
            }
            for row in 0..3 {
                let mut r = checkbox(i, row);
                r.x -= 7.;
                r.y -= 5.;
                r.w += 14.;
                r.h += 10.;
                if r.contains(x, y) {
                    self.update(params, |pattern| {
                        let step = &mut pattern.page_mut(page)[i];
                        let selected = match row {
                            0 => &mut step.gate,
                            1 => &mut step.slide,
                            _ => &mut step.accent,
                        };
                        *selected = !*selected;
                    });
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table_editor::TableEditor;
    use lemon_small_fx::editor::Extension;
    use nih_plug::prelude::Params;

    struct Live<'a>(&'a WaveParams);
    impl Model for Live<'_> {
        fn plain(&self, id: &str) -> f32 {
            self.0.base.v(SPEC.index(id).unwrap()) as f32
        }
        fn norm(&self, id: &str) -> f32 {
            let s = &SETTINGS[SPEC.index(id).unwrap()];
            (self.plain(id) - s.range.0 as f32) / (s.range.1 - s.range.0) as f32
        }
        fn text(&self, id: &str) -> String {
            crate::controls::text(SPEC.index(id).unwrap(), self.plain(id) as i32)
        }
    }

    #[test]
    fn acid_editor_preset_pattern_undo_and_reopen() {
        let params = std::sync::Arc::new(WaveParams::default());
        let editor = TableEditor::new(params.clone());
        let tab = page_button(crate::acid::PAGE);
        assert!(editor.click(tab.cx(), tab.cy(), None));
        assert!(params.acid.read().unwrap().enabled);
        assert_eq!(editor.take_state_edits().len(), 1);
        let next = PRESET_NEXT;
        assert!(editor.click(next.cx(), next.cy(), None));
        assert_eq!(
            params.origin.lock().unwrap().as_ref().unwrap().category,
            "Acid"
        );
        for (n, factory) in crate::acid::FACTORY.iter().enumerate() {
            let state = crate::presets::acid_factory(n);
            let pattern = Pattern::decode(&state.fields[crate::acid::FIELD]).unwrap();
            assert_eq!(pattern, factory.pattern(true));
            for (offset, value) in factory.controls.into_iter().enumerate() {
                assert!(matches!(state.params[SETTINGS[ACID_CUTOFF + offset].id],
                    nih_plug::wrapper::state::ParamValue::I32(v) if v == value));
            }
        }
        let before = *params.acid.read().unwrap();
        params.acid_step.store(4, Relaxed);
        for scale in [1.0, 1.25] {
            let mut c = Canvas::new((1584. * scale) as u32, (1056. * scale) as u32, scale).unwrap();
            let hits = editor
                .render(&mut c, &Live(&params), &Default::default(), "")
                .unwrap();
            assert_eq!(hits.len(), 7);
            for (i, h) in hits.iter().enumerate() {
                assert_eq!(h.t.id(), SETTINGS[ACID_CUTOFF + i].id);
                assert!(h.r.y >= CONTROLS_PANEL.y && h.r.bottom() <= CONTROLS_PANEL.bottom());
            }
            if let Some(dir) = std::env::var_os("ML_WAVE_ACID_PREVIEW") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir).unwrap();
                c.pixmap
                    .save_png(dir.join(format!("ML Wave Acid {scale}.png")))
                    .unwrap();
            }
        }
        assert!(editor.click(REROLL.cx(), REROLL.cy(), None));
        let edited = *params.acid.read().unwrap();
        assert_ne!(edited, before);
        let edits = editor.take_state_edits();
        assert_eq!(edits.len(), 1);
        let patch: serde_json::Value = serde_json::from_str(&edits[0]).unwrap();
        assert_eq!(
            Pattern::decode(patch["fields"][crate::acid::FIELD].as_str().unwrap()).unwrap(),
            before
        );

        let field = KEY;
        assert!(editor.click(field.cx(), field.cy(), None));
        let choice = Menu::Key.cell(8);
        assert!(editor.click(choice.cx(), choice.cy(), None));
        assert_eq!(params.acid.read().unwrap().key, 8);
        let gate = checkbox(0, 0);
        assert!(editor.click(gate.cx(), gate.cy(), None));
        assert!(!params.acid.read().unwrap().steps[0].gate);
        let persisted = params.serialize_fields();
        let restored = WaveParams::default();
        restored.deserialize_fields(&persisted);
        assert_eq!(*restored.acid.read().unwrap(), *params.acid.read().unwrap());
        assert_eq!(restored.page.load(Relaxed), crate::acid::PAGE);

        // Recalling an existing pre-Acid preset after an Acid program must restore Wave.
        restored.deserialize_fields(&crate::presets::factory(0).fields);
        assert!(!restored.acid.read().unwrap().enabled);
        assert_eq!(restored.page.load(Relaxed), 0);
    }
}
