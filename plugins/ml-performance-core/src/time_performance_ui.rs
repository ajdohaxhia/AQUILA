// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::time::{
    CLOCK, LAUNCH_SYNC, PERFORMANCE, PERFORMANCE_PAD, RATE_HZ, TimeDisplay, WAVE_POINTS,
};
use crate::time_library::{self as library, Entry};
use crate::time_performance::{
    Bank, Curve, MAX_BANK_BYTES, MAX_POINTS, PAD_COUNT, Pattern, PlayMode, Point, SHAPES,
    STATE_KEY, SharedBank,
};
use lemon_small_fx::{
    params::FxParams,
    view::{Hit, Model, Target, ViewState},
};
use nih_plug::prelude::*;
use os_ui::{Canvas, Color, Font, Rect};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};

mod simple;
pub use simple::{ADVANCED_TAB, SIMPLE_TAB, StepPreview, tabs};

pub const SWITCH: Rect = Rect::new(694., 474., 130., 24.);
const TIME: Rect = Rect::new(14., 68., 62., 26.);
const VOL: Rect = Rect::new(80., 68., 66., 26.);
const LIBRARY: Rect = Rect::new(152., 68., 91., 26.);
const SNAP: Rect = Rect::new(249., 68., 73., 26.);
const SLIDE: Rect = Rect::new(328., 68., 65., 26.);
const FLIP: Rect = Rect::new(400., 68., 59., 26.);
const NORMALIZE: Rect = Rect::new(465., 68., 79., 26.);
const DELETE: Rect = Rect::new(550., 68., 65., 26.);
const SHAPE: Rect = Rect::new(621., 68., 202., 26.);
const GRAPH: Rect = Rect::new(42., 112., 762., 214.);
const PLAYMODE: Rect = Rect::new(14., 433., 105., 30.);
const RENAME: Rect = Rect::new(127., 433., 88., 30.);
const CLEAR: Rect = Rect::new(223., 433., 76., 30.);
const LOAD: Rect = Rect::new(307., 433., 86., 30.);
const SAVE: Rect = Rect::new(401., 433., 86., 30.);
const BANK: Rect = Rect::new(495., 433., 89., 30.);
const COPY: Rect = Rect::new(592., 433., 73., 30.);
const PASTE: Rect = Rect::new(673., 433., 74., 30.);
const RANDOM: Rect = Rect::new(753., 433., 70., 30.);
const BROWSE: Rect = Rect::new(50., 122., 117., 28.);
const AUDITION: Rect = Rect::new(173., 122., 77., 28.);
const FIRST: Rect = Rect::new(256., 122., 53., 28.);
const NEXT: Rect = Rect::new(315., 122., 49., 28.);
const CATEGORY: Rect = Rect::new(371., 122., 128., 28.);
const ASSIGN: Rect = Rect::new(511., 122., 168., 28.);
const CLOSE: Rect = Rect::new(691., 122., 103., 28.);
const ROWS: usize = 14;
const SNAP_STEPS: [f64; 7] = [0., 64., 48., 32., 24., 16., 12.];
const SNAP_LABELS: [&str; 7] = [
    "Snap off",
    "1/16 beat",
    "1/12 beat",
    "1/8 beat",
    "1/6 beat",
    "1/4 beat",
    "1/3 beat",
];
const BG: Color = Color::rgb(0x171820);
const FIELD: Color = Color::rgb(0x242734);
const WELL: Color = Color::rgb(0x11131b);
const EDGE: Color = Color::rgb(0x363a49);
const INK: Color = Color::rgb(0xe4eeed);
const DIM: Color = Color::rgb(0xa6b2be);
const TEAL: Color = Color::rgb(0x73eed1);
const PURPLE: Color = Color::rgb(0xbdb4ff);
const AMBER: Color = Color::rgb(0xffcd86);
const SMALL: Font = Font::new(11);
const LABEL: Font = Font::new(11).bold();

fn pad_rect(index: usize) -> Rect {
    Rect::new(
        14. + (index % 8) as f32 * 101.5,
        351. + (index / 8) as f32 * 38.,
        98.,
        33.,
    )
}
fn row_rect(index: usize) -> Rect {
    Rect::new(
        51. + (index / 7) as f32 * 245.,
        159. + (index % 7) as f32 * 22.,
        237.,
        20.,
    )
}

fn face(c: &mut Canvas, r: Rect, label: &str, active: bool, hover: bool) {
    let fill = if active {
        0x214842
    } else if hover {
        0x363c4d
    } else {
        0x242734
    };
    c.fill_rrect(r, 4., Color::rgb(fill));
    c.stroke_rrect(r, 4., 1., if active { Color::rgb(0x529687) } else { EDGE });
    c.text_center(LABEL, r, if active { TEAL } else { INK }, label);
}

pub fn switch(c: &mut Canvas, state: &ViewState, enabled: bool) {
    face(
        c,
        SWITCH,
        if enabled {
            "Use Steps"
        } else {
            "Use Performance"
        },
        enabled,
        state.mouse.is_some_and(|(x, y)| SWITCH.contains(x, y)),
    );
}

fn choose(p: &FxParams, i: usize, v: i32, context: Option<&Arc<dyn GuiContext>>) {
    let param = &p.p[i];
    p.live.set(param.as_ptr(), param.preview_normalized(v));
    if let Some(ctx) = context {
        let setter = ParamSetter::new(ctx.as_ref());
        setter.begin_set_parameter(param);
        setter.set_parameter(param, v);
        setter.end_set_parameter(param);
    }
}

#[derive(Default)]
struct Gui {
    edit: usize,
    volume: bool,
    snap: usize,
    slide: bool,
    library_open: bool,
    audition: bool,
    library: Vec<Entry>,
    category: usize,
    first: usize,
    selected: Option<usize>,
    point: Option<usize>,
    tension: bool,
    holding: Option<usize>,
    drag: Option<CurveDrag>,
    library_drag: Option<LibraryDrag>,
    rename: Option<(String, Option<Arc<dyn GuiContext>>)>,
    clipboard: Option<Curve>,
    message: String,
    bank_files: bool,
    simple: simple::Browser,
}

impl Gui {
    fn filtered(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.library
            .iter()
            .enumerate()
            .filter(|(_, entry)| self.category == 0 || entry.category() == self.category)
    }

    fn next_category(&mut self) {
        for offset in 1..=library::CATEGORIES.len() {
            let id = (self.category + offset) % library::CATEGORIES.len();
            if id == 0 || self.library.iter().any(|e| e.category() == id) {
                self.category = id;
                self.first = 0;
                self.selected = None;
                return;
            }
        }
    }

    fn set_library(&mut self, entries: Vec<Entry>) {
        self.library = Bank::default()
            .0
            .into_iter()
            .map(Entry::Preset)
            .chain(entries)
            .collect();
        self.first = 0;
        self.category = 0;
        self.selected = None;
        self.simple.library_changed();
    }

    fn ensure_library(&mut self) {
        if self.library.is_empty() {
            let entries = library::installed_path()
                .and_then(|path| library::read_installed(&path).ok())
                .unwrap_or_default();
            self.set_library(entries);
        }
    }
}

struct CurveDrag {
    curve: Curve,
    index: usize,
    context: Option<Arc<dyn GuiContext>>,
}

struct LibraryDrag {
    entry: usize,
    target: Option<usize>,
    context: Option<Arc<dyn GuiContext>>,
}

pub struct PerformancePanel {
    p: Arc<FxParams>,
    bank: Arc<SharedBank>,
    gui: Mutex<Gui>,
}

impl PerformancePanel {
    pub fn new(p: Arc<FxParams>, bank: Arc<SharedBank>) -> Self {
        Self {
            p,
            bank,
            gui: Mutex::new(Gui::default()),
        }
    }

    fn commit(&self, bank: Bank, context: Option<&Arc<dyn GuiContext>>) {
        self.commit_bank(bank, None, context);
    }

    fn commit_bank(
        &self,
        bank: Bank,
        launch: Option<usize>,
        context: Option<&Arc<dyn GuiContext>>,
    ) {
        if !bank.valid() || (launch.is_none() && self.bank.bank() == bank) {
            return;
        }
        let parameters = launch.map(|pad| [(PERFORMANCE, 1), (PERFORMANCE_PAD, pad as i32)]);
        if let Some(context) = context {
            let mut state = context.get_state();
            if let Ok(value) = serde_json::to_string(&bank) {
                state.fields.insert(STATE_KEY.into(), value);
                for (i, plain) in parameters.into_iter().flatten() {
                    use nih_plug::wrapper::state::ParamValue;
                    state
                        .params
                        .insert(self.p.spec.settings[i].id.into(), ParamValue::I32(plain));
                }
                context.set_state(state);
            }
        } else {
            self.bank.replace(bank);
            for (i, plain) in parameters.into_iter().flatten() {
                choose(&self.p, i, plain, None);
            }
        }
    }

    fn graph(data: &Pattern, volume: bool) -> &Curve {
        if volume { &data.volume } else { &data.time }
    }

    fn graph_mut(data: &mut Pattern, volume: bool) -> &mut Curve {
        if volume {
            &mut data.volume
        } else {
            &mut data.time
        }
    }

    fn preview_entry(&self, gui: &Gui) {
        let pattern = gui
            .selected
            .filter(|_| gui.audition && gui.library_open)
            .and_then(|i| gui.library.get(i))
            .map(|entry| {
                let mut pattern = self.bank.bank().0[gui.edit].clone();
                entry.load(&mut pattern, !gui.volume);
                pattern
            });
        self.bank.preview(pattern);
    }

    pub fn render(
        &self,
        c: &mut Canvas,
        model: &dyn Model,
        state: &ViewState,
        hint: &str,
        display: &TimeDisplay,
    ) -> Vec<Hit> {
        c.begin_frame(None);
        c.clear(BG);
        let gui = self.gui.lock().unwrap();
        let bank = self.bank.bank();
        let pattern = &bank.0[gui.edit];
        let has_wave = os_plugkit::visibility::time_shaper_visuals();
        let phase = f32::from_bits(display.pad_phase.load(Relaxed));
        let active = display.pad.load(Relaxed) as usize;
        let pending = display.pad_pending.load(Relaxed) as usize;
        c.fill_rect_gradient(Rect::new(0., 0., 836., 59.), FIELD.shade(0.10), FIELD, 0.0);
        os_ui::kit::lemon::lemon_mark(c, 23.0, 22.0, 5.0, INK);
        c.text(
            Font::condensed(25, 0).bold(),
            36.,
            7.,
            INK,
            "ML TIME SHAPER",
        );
        let logo = Hit {
            r: Rect::new(13., 5., 190., 31.),
            t: Target::Logo,
        };
        let mut hits = vec![logo];
        let clock = model.plain("clock") as i32;
        let quantized = model.plain("launch_sync") as i32;
        let extra = [
            (Rect::new(208., 14., 61., 30.), "Sync", CLOCK, 0, clock),
            (Rect::new(274., 14., 60., 30.), "Free", CLOCK, 1, clock),
            (
                Rect::new(479., 14., 82., 30.),
                "Immediate",
                LAUNCH_SYNC,
                0,
                quantized,
            ),
            (
                Rect::new(566., 14., 76., 30.),
                "Next bar",
                LAUNCH_SYNC,
                1,
                quantized,
            ),
        ];
        let hover = |r: Rect| state.mouse.is_some_and(|(x, y)| r.contains(x, y));
        for (r, label, parameter, value, current) in extra {
            face(c, r, label, current == value, hover(r));
            hits.push(Hit {
                r,
                t: Target::Choice(self.p.spec.settings[parameter].id.into(), value),
            });
        }
        let rate = if clock == 1 {
            RATE_HZ
        } else if model.plain("two_bars") > 0.5 {
            25
        } else {
            0
        };
        for (r, param, label) in [
            (Rect::new(342., 14., 123., 30.), rate, "Cycle"),
            (Rect::new(648., 14., 79., 30.), 4, "Mix"),
            (Rect::new(733., 14., 90., 30.), 5, "Out"),
        ] {
            let id = self.p.spec.settings[param].id;
            face(
                c,
                r,
                &format!("{label}  {}", model.text(id)),
                false,
                hover(r),
            );
            hits.push(Hit {
                r,
                t: Target::Knob(id.into()),
            });
        }
        let curve = gui
            .drag
            .as_ref()
            .map_or_else(|| Self::graph(pattern, gui.volume), |d| &d.curve);
        let shape = gui
            .point
            .and_then(|i| curve.0.get(i))
            .map_or("Select a point", |p| SHAPES[p.shape as usize]);
        let library_visible = os_plugkit::visibility::time_shaper_library();
        for (r, label, on) in [
            (TIME, "Time", !gui.volume),
            (VOL, "Volume", gui.volume),
            (LIBRARY, "Library", gui.library_open),
            (SNAP, SNAP_LABELS[gui.snap], gui.snap != 0),
            (SLIDE, "Slide", gui.slide),
            (FLIP, "Flip", false),
            (NORMALIZE, "Normalize", false),
            (DELETE, "Delete", false),
            (SHAPE, shape, false),
        ] {
            if r == LIBRARY && !library_visible {
                continue;
            }
            face(c, r, label, on, hover(r));
        }
        c.fill_rrect(Rect::new(14., 101., 809., 239.), 5., WELL);
        c.stroke_rrect(Rect::new(14., 101., 809., 239.), 5., 1., EDGE);
        if gui.library_open && library_visible {
            for (r, label, on) in [
                (BROWSE, "Read Flex Beat", false),
                (AUDITION, "Audition", gui.audition),
                (FIRST, "Previous", false),
                (NEXT, "Next", false),
                (
                    CATEGORY,
                    library::CATEGORIES[gui.category],
                    gui.category != 0,
                ),
                (ASSIGN, "Load to selected pad", false),
                (CLOSE, "Close", false),
            ] {
                face(c, r, label, on, hover(r));
            }
            for (i, (index, entry)) in gui.filtered().skip(gui.first).take(ROWS).enumerate() {
                let r = row_rect(i);
                if hover(r) || gui.selected == Some(index) {
                    c.fill_rrect(r, 3., FIELD);
                }
                let kind = library::CATEGORIES[entry.category()];
                c.text_clip(
                    SMALL,
                    r.x + 6.,
                    r.y + 4.,
                    r.w - 11.,
                    INK,
                    &format!("{}  ·  {}", entry.name(), kind),
                );
            }
            let count = gui.filtered().count();
            c.text(
                SMALL,
                52.,
                318.,
                DIM,
                &format!(
                    "{} entries  ·  {}–{}",
                    count,
                    usize::from(count > 0) + gui.first,
                    (gui.first + ROWS).min(count)
                ),
            );
        } else {
            for i in 0..=16 {
                let x = GRAPH.x + GRAPH.w * i as f32 / 16.;
                c.line(
                    x,
                    GRAPH.y,
                    x,
                    GRAPH.bottom(),
                    1.,
                    if i % 4 == 0 { EDGE } else { FIELD },
                );
            }
            for i in 0..=4 {
                let y = GRAPH.y + GRAPH.h * i as f32 / 4.;
                c.line(GRAPH.x, y, GRAPH.right(), y, 1., EDGE);
            }
            if has_wave {
                for (i, value) in display.peaks.iter().enumerate() {
                    let x = GRAPH.x + GRAPH.w * (i as f32 + 0.5) / WAVE_POINTS as f32;
                    let peak = f32::from_bits(value.load(Relaxed)) * GRAPH.h * 0.34;
                    if peak > 1. {
                        c.line(
                            x,
                            GRAPH.cy() - peak,
                            x,
                            GRAPH.cy() + peak,
                            2.,
                            Color::rgb(0x344256),
                        );
                    }
                }
            }
            let at = |x: f64, y: f64| {
                (
                    GRAPH.x + x as f32 * GRAPH.w,
                    GRAPH.bottom() - y as f32 * GRAPH.h,
                )
            };
            let tint = if gui.volume { PURPLE } else { TEAL };
            let graph: [(f32, f32); 513] = std::array::from_fn(|i| {
                let x = i as f64 / 512.;
                at(x, curve.value(x))
            });
            c.polyline(&graph, 2., tint);
            for (i, p) in curve.0.iter().enumerate() {
                let (x, y) = at(p.x, p.y);
                let focus = gui.point == Some(i);
                c.fill_rrect(
                    Rect::new(x - 3.5, y - 3.5, 7., 7.),
                    3.5,
                    if focus { AMBER } else { tint },
                );
                if i > 0 {
                    let mid = (p.x + curve.0[i - 1].x) * 0.5;
                    if p.x - curve.0[i - 1].x > 0.016 {
                        let (x, y) = at(mid, curve.value(mid));
                        c.stroke_rrect(Rect::new(x - 3., y - 3., 6., 6.), 3., 1., tint);
                    }
                }
            }
            if has_wave && gui.edit == active {
                let x = GRAPH.x + phase * GRAPH.w;
                c.line(x, GRAPH.y, x, GRAPH.bottom(), 1.3, INK);
            }
        }
        for (i, pad) in bank.0.iter().enumerate() {
            let r = pad_rect(i);
            let fill = if i == active {
                Color::rgb(0x244640)
            } else if hover(r) {
                Color::rgb(0x343b4f)
            } else {
                FIELD
            };
            let drop_target = gui.library_drag.as_ref().and_then(|d| d.target) == Some(i);
            let edge = if i == pending || drop_target {
                AMBER
            } else if i == gui.edit {
                TEAL
            } else {
                EDGE
            };
            c.fill_rrect(r, 4., fill);
            c.stroke_rrect(r, 4., 1., edge);
            c.text(
                LABEL,
                r.x + 6.,
                r.y + 4.,
                if i == active { TEAL } else { DIM },
                &(i + 1).to_string(),
            );
            c.text_clip(SMALL, r.x + 23., r.y + 4., r.w - 29., INK, &pad.name);
            c.text(SMALL, r.x + 6., r.y + 16., DIM, pad.mode.caption());
            if has_wave && i == active {
                c.fill_rect(
                    Rect::new(r.x + 1., r.bottom() - 2., phase * (r.w - 2.), 2.),
                    TEAL,
                );
            }
        }
        for (r, label, on) in [
            (PLAYMODE, pattern.mode.caption(), false),
            (RENAME, "Rename", gui.rename.is_some()),
            (CLEAR, "Clear", false),
            (LOAD, "Load file", false),
            (SAVE, "Save file", false),
            (
                BANK,
                if gui.bank_files {
                    "Bank files"
                } else {
                    "Pad files"
                },
                gui.bank_files,
            ),
            (COPY, "Copy value", false),
            (PASTE, "Paste value", false),
            (RANDOM, "Random", false),
        ] {
            face(c, r, label, on, hover(r));
        }
        let message = if let Some((name, _)) = &gui.rename {
            format!("Name  {name}  |  Enter to save")
        } else if !gui.message.is_empty() {
            gui.message.clone()
        } else if !hint.is_empty() {
            hint.to_owned()
        } else {
            "Click to add or move a point. Drag its hollow handle to shape the segment.".into()
        };
        c.text_clip(SMALL, 14., 480., 671., DIM, &message);
        switch(c, state, true);
        hits
    }

    fn import_file(&self, path: &Path, bank: &mut Bank, gui: &Gui) -> Result<(), String> {
        let bytes = library::read_bounded(path, MAX_BANK_BYTES as u64)?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "mlbank" => {
                *bank = serde_json::from_slice(&bytes).map_err(|_| "Invalid pattern bank")?
            }
            "mltime" => {
                bank.0[gui.edit] = serde_json::from_slice(&bytes).map_err(|_| "Invalid pattern")?
            }
            "xml" => {
                bank.0[gui.edit] =
                    library::read_xml(std::str::from_utf8(&bytes).map_err(|_| "XML is not UTF-8")?)?
            }
            "fnv" => {
                let entry = Entry::Envelope {
                    name: library::file_label(path),
                    nodes: library::read_fnv(&bytes)?,
                };
                entry.load(&mut bank.0[gui.edit], !gui.volume);
            }
            _ => {
                return Err(
                    "Choose an ML pattern bank, pattern, Flex Beat XML, or envelope".into(),
                );
            }
        }
        if !bank.valid() {
            return Err("Preset contains invalid points or names".into());
        }
        Ok(())
    }

    fn save_file(&self, path: &Path, bank: &Bank, gui: &Gui) -> Result<(), String> {
        let pattern = &bank.0[gui.edit];
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let bytes = match extension.as_str() {
            "xml" => library::write_xml(pattern).into_bytes(),
            "fnv" => library::write_fnv(Self::graph(pattern, gui.volume), !gui.volume),
            "mlbank" => serde_json::to_vec_pretty(bank).map_err(|e| e.to_string())?,
            "mltime" => serde_json::to_vec_pretty(pattern).map_err(|e| e.to_string())?,
            _ => return Err("Use .mltime, .mlbank, .xml or .fnv".into()),
        };
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    }

    pub fn click(&self, x: f32, y: f32, context: Option<&Arc<dyn GuiContext>>) -> bool {
        let mut gui = self.gui.lock().unwrap();
        let at = |r: Rect| r.contains(x, y);
        let mut bank = self.bank.bank();
        let edit = gui.edit;
        if gui.library_open
            && os_plugkit::visibility::time_shaper_library()
            && (at(LIBRARY) || at(TIME) || at(VOL) || at(Rect::new(14., 101., 809., 239.)))
        {
            if at(BROWSE) {
                let chosen = library::installed_path().or_else(|| {
                    rfd::FileDialog::new()
                        .add_filter("Flex Beat binary", &["vst3", "dll"])
                        .pick_file()
                });
                if let Some(path) = chosen {
                    match library::read_installed(&path) {
                        Ok(entries) => {
                            gui.set_library(entries);
                            gui.message = "Local library ready".into();
                        }
                        Err(error) => gui.message = error,
                    }
                }
            } else if at(AUDITION) {
                gui.audition = !gui.audition;
            } else if at(FIRST) {
                gui.first = gui.first.saturating_sub(ROWS);
            } else if at(NEXT) {
                if gui.first + ROWS < gui.filtered().count() {
                    gui.first += ROWS;
                }
            } else if at(CATEGORY) {
                gui.next_category();
            } else if at(ASSIGN) {
                if let Some(entry) = gui.selected.and_then(|i| gui.library.get(i)) {
                    entry.load(&mut bank.0[edit], !gui.volume);
                    self.commit(bank, context);
                    gui.point = None;
                    gui.library_open = false;
                    gui.message = "Loaded to the selected pad".into();
                }
            } else if at(CLOSE) {
                gui.library_open = false;
            } else if let Some(i) = (0..ROWS).find(|i| at(row_rect(*i))) {
                let selected = gui.filtered().nth(gui.first + i).map(|(index, _)| index);
                gui.selected = selected;
                gui.library_drag = selected.map(|entry| LibraryDrag {
                    entry,
                    target: None,
                    context: context.cloned(),
                });
            } else if !at(LIBRARY) && !at(TIME) && !at(VOL) {
                if at(GRAPH.inset(-7.)) {
                    return true;
                }
                return false;
            } else {
                gui.library_open = at(TIME) || at(VOL);
                if at(TIME) || at(VOL) {
                    gui.volume = at(VOL);
                    gui.point = None;
                }
            }
            self.preview_entry(&gui);
            return true;
        }
        if let Some(i) = (0..PAD_COUNT).find(|i| at(pad_rect(*i))) {
            gui.edit = i;
            gui.point = None;
            gui.message.clear();
            if bank.0[i].mode == PlayMode::Hold {
                gui.holding = Some(i);
            } else {
                choose(&self.p, PERFORMANCE_PAD, i as i32, context);
            }
            self.bank.signal(i, true);
        } else if at(TIME) || at(VOL) {
            gui.volume = at(VOL);
            gui.point = None;
            gui.message.clear();
        } else if at(LIBRARY) && os_plugkit::visibility::time_shaper_library() {
            gui.library_open = true;
            gui.ensure_library();
        } else if at(SNAP) {
            gui.snap = (gui.snap + 1) % SNAP_STEPS.len();
        } else if at(SLIDE) {
            gui.slide = !gui.slide;
        } else if at(RENAME) {
            gui.rename = Some((bank.0[edit].name.clone(), context.cloned()));
        } else if at(BANK) {
            gui.bank_files = !gui.bank_files;
        } else if at(LOAD) || at(SAVE) {
            let dialog = if gui.bank_files {
                rfd::FileDialog::new().add_filter("ML pattern bank", &["mlbank"])
            } else {
                rfd::FileDialog::new()
                    .add_filter("ML pattern", &["mltime"])
                    .add_filter("Flex Beat preset", &["xml"])
                    .add_filter("Envelope", &["fnv"])
            };
            if at(LOAD) {
                if let Some(path) = dialog.pick_file() {
                    match self.import_file(&path, &mut bank, &gui) {
                        Ok(()) => {
                            self.commit(bank, context);
                            gui.point = None;
                            gui.message = "Pattern file loaded".into();
                        }
                        Err(e) => gui.message = e,
                    }
                }
            } else {
                let name = if gui.bank_files {
                    "Time Shaper.mlbank".into()
                } else {
                    format!(
                        "{}.mltime",
                        bank.0[edit].name.replace(['/', '\\', ':'], "-")
                    )
                };
                if let Some(path) = dialog.set_file_name(name).save_file() {
                    gui.message = self
                        .save_file(&path, &bank, &gui)
                        .map_or_else(|e| e, |()| "Pattern file saved".into());
                }
            }
        } else if at(PLAYMODE) {
            bank.0[edit].mode = bank.0[edit].mode.next();
            self.commit(bank, context);
        } else if at(CLEAR) {
            bank.0[edit] = Pattern::empty();
            gui.point = None;
            self.commit(bank, context);
        } else if at(GRAPH.inset(-5.)) {
            let mut curve = Self::graph(&bank.0[edit], gui.volume).clone();
            let x = (f64::from(x - GRAPH.x) / f64::from(GRAPH.w)).clamp(0., 1.);
            let y = (f64::from(GRAPH.bottom() - y) / f64::from(GRAPH.h)).clamp(0., 1.);
            let near = |px: f64, py: f64| {
                (x - px).abs() * f64::from(GRAPH.w) < 7. && (y - py).abs() * f64::from(GRAPH.h) < 8.
            };
            let point = curve.0.iter().rposition(|p| near(p.x, p.y));
            let handle = (1..curve.0.len()).find(|&i| {
                let mid = (curve.0[i - 1].x + curve.0[i].x) * 0.5;
                near(mid, curve.value(mid))
            });
            gui.tension = point.is_none() && handle.is_some();
            let Some(index) = point.or(handle).or_else(|| {
                if curve.0.len() >= MAX_POINTS {
                    return None;
                }
                let x = snapped(x, gui.snap);
                let index = curve
                    .0
                    .partition_point(|p| p.x <= x)
                    .clamp(1, curve.0.len() - 1);
                curve.0.insert(index, Point::new(x, y, 0));
                Some(index)
            }) else {
                return true;
            };
            gui.point = Some(index);
            gui.drag = Some(CurveDrag {
                curve,
                index,
                context: context.cloned(),
            });
            gui.message.clear();
        } else if [FLIP, NORMALIZE, DELETE, SHAPE, COPY, PASTE, RANDOM]
            .into_iter()
            .any(at)
        {
            let curve = Self::graph_mut(&mut bank.0[edit], gui.volume);
            let point = gui.point.filter(|&i| i < curve.0.len());
            if at(RANDOM) {
                let mut seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(1, |time| time.as_nanos() as u64)
                    | 1;
                for p in &mut curve.0 {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    p.y = (seed >> 11) as f64 / (1u64 << 53) as f64;
                }
            } else if at(FLIP) {
                for p in &mut curve.0 {
                    p.y = 1. - p.y;
                }
            } else if at(NORMALIZE) {
                let min = curve.0.iter().map(|p| p.y).fold(1., f64::min);
                let max = curve.0.iter().map(|p| p.y).fold(0., f64::max);
                if max - min > 1e-8 {
                    for p in &mut curve.0 {
                        p.y = (p.y - min) / (max - min);
                    }
                }
            } else if let Some(ix) = point {
                if at(DELETE) && ix > 0 && ix + 1 < curve.0.len() {
                    curve.0.remove(ix);
                    gui.point = None;
                } else if at(SHAPE) && ix > 0 {
                    curve.0[ix].shape = (curve.0[ix].shape + 1) % SHAPES.len() as u8;
                } else if at(COPY) {
                    gui.clipboard = Some(Curve::flat(curve.0[ix].y));
                } else if at(PASTE)
                    && let Some(value) = gui.clipboard.as_ref()
                {
                    curve.0[ix].y = value.0[0].y;
                }
            }
            self.commit(bank, context);
        } else {
            return false;
        }
        true
    }

    pub fn moved(&self, x: f32, y: f32) -> bool {
        let mut gui = self.gui.lock().unwrap();
        if let Some(drag) = gui.library_drag.as_mut() {
            drag.target = (0..PAD_COUNT).find(|&i| pad_rect(i).contains(x, y));
            return true;
        }
        let snap = gui.snap;
        let slide = gui.slide;
        let tension = gui.tension;
        let Some(drag) = gui.drag.as_mut() else {
            return false;
        };
        let nodes = &mut drag.curve.0;
        let i = drag.index;
        let y = (f64::from(GRAPH.bottom() - y) / f64::from(GRAPH.h)).clamp(0., 1.);
        if tension {
            let mid = (nodes[i - 1].y + nodes[i].y) * 0.5;
            let sign = (nodes[i].y - nodes[i - 1].y).signum();
            nodes[i].tension = ((y - mid) * 3. * sign).clamp(-1., 1.) as f32;
        } else {
            nodes[i].y = y;
            if i > 0 && i + 1 < nodes.len() {
                let x = snapped(
                    (f64::from(x - GRAPH.x) / f64::from(GRAPH.w)).clamp(0., 1.),
                    snap,
                );
                let prior = nodes[i - 1].x;
                if slide {
                    let stop = nodes.len() - 1;
                    let delta = (x - nodes[i].x).clamp(prior - nodes[i].x, 1. - nodes[stop - 1].x);
                    for p in &mut nodes[i..stop] {
                        p.x += delta;
                    }
                } else {
                    nodes[i].x = x.clamp(prior, nodes[i + 1].x);
                }
            }
        }
        true
    }

    pub fn release(&self) -> bool {
        let mut gui = self.gui.lock().unwrap();
        if let Some(drag) = gui.library_drag.take() {
            if let Some(target) = drag.target
                && let Some(entry) = gui.library.get(drag.entry)
            {
                let mut bank = self.bank.bank();
                entry.load(&mut bank.0[target], !gui.volume);
                self.commit(bank, drag.context.as_ref());
                gui.edit = target;
                gui.point = None;
                gui.library_open = false;
                gui.message = "Loaded to the selected pad".into();
                self.bank.preview(None);
            }
            return true;
        }
        if let Some(slot) = gui.holding.take() {
            self.bank.signal(slot, false);
            return true;
        }
        let Some(drag) = gui.drag.take() else {
            return false;
        };
        let mut bank = self.bank.bank();
        *Self::graph_mut(&mut bank.0[gui.edit], gui.volume) = drag.curve;
        self.commit(bank, drag.context.as_ref());
        true
    }

    pub fn dragging(&self) -> bool {
        let gui = self.gui.lock().unwrap();
        gui.drag.is_some() || gui.holding.is_some() || gui.library_drag.is_some()
    }

    pub fn character(&self, key: char) -> bool {
        let mut gui = self.gui.lock().unwrap();
        if key == '\u{1b}' {
            if gui.drag.take().is_some()
                || gui.rename.take().is_some()
                || gui.library_drag.take().is_some()
            {
                return true;
            }
            if gui.library_open {
                gui.library_open = false;
                self.bank.preview(None);
                return true;
            }
        }
        if key == '\r' || key == '\n' {
            if let Some((name, ctx)) = gui.rename.take() {
                let mut bank = self.bank.bank();
                let name = name.trim();
                if !name.is_empty() {
                    bank.0[gui.edit].name = name.to_owned();
                    self.commit(bank, ctx.as_ref());
                }
                return true;
            }
        }
        if let Some((name, _)) = gui.rename.as_mut() {
            if key == '\u{8}' {
                name.pop();
            } else if !key.is_control() && name.chars().count() < 48 {
                name.push(key);
            }
            return true;
        }
        false
    }

    pub fn close(&self) {
        self.release();
        let mut gui = self.gui.lock().unwrap();
        gui.library_open = false;
        gui.rename = None;
        self.bank.preview(None);
    }
}

fn snapped(x: f64, grid: usize) -> f64 {
    let steps = SNAP_STEPS[grid];
    if steps == 0. {
        x
    } else {
        (x * steps).round() / steps
    }
}
