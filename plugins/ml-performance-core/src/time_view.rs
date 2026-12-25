// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::{specs, time::*};
use lemon_small_fx::view::{Hit, Model, Target, ViewState};
use os_ui::{Canvas, Color, Font, Rect};

pub const SIZE: (u32, u32) = (836, 506);
pub const GRAPH: Rect = Rect::new(54., 164., 754., 224.);
pub const TIME: Rect = Rect::new(12., 78., 71., 29.);
pub const VOLUME: Rect = Rect::new(87., 78., 73., 29.);
pub const PREV: Rect = Rect::new(178., 78., 29., 29.);
pub const NEXT: Rect = Rect::new(789., 78., 35., 29.);
pub const PAINT: Rect = Rect::new(12., 118., 66., 29.);
pub const COPY: Rect = Rect::new(478., 118., 61., 29.);
pub const PASTE: Rect = Rect::new(543., 118., 61., 29.);
pub const ROTATE: Rect = Rect::new(608., 118., 77., 29.);

const BG: Color = Color::rgb(0x171820);
const FIELD: Color = Color::rgb(0x1e202b);
const WELL: Color = Color::rgb(0x11131b);
const EDGE: Color = Color::rgb(0x343947);
const TEXT: Color = Color::rgb(0xe4eeed);
const DIM: Color = Color::rgb(0x9ca8b8);
const ACCENT: Color = Color::rgb(0x73eed1);
const VIOLET: Color = Color::rgb(0xbdb4ff);
const SMALL: Font = Font::new(11);
const LABEL: Font = Font::new(11).bold();
const VALUE: Font = Font::new(13).bold();
const BRAND: Rect = Rect::new(13., 5., 181., 31.);

pub fn slot_rect(i: usize) -> Rect {
    Rect::new(212. + 48. * i as f32, 78., 44., 29.)
}

pub fn preset_rect(i: usize) -> Rect {
    Rect::new(91. + 94. * i as f32, 118., 90., 29.)
}

pub struct GraphData {
    pub time: bool,
    pub values: [i32; 16],
    pub slot: usize,
    pub playing: Option<usize>,
    pub paint: bool,
    pub can_paste: bool,
    pub waveform: Option<[f32; WAVE_POINTS]>,
    pub phase: f32,
    pub advanced: bool,
}

struct Ui<'a> {
    c: &'a mut Canvas,
    model: &'a dyn Model,
    state: &'a ViewState,
    hits: Vec<Hit>,
}

impl Ui<'_> {
    fn hovered(&self, r: Rect) -> bool {
        self.state.mouse.is_some_and(|(x, y)| r.contains(x, y))
    }

    fn button(&mut self, r: Rect, text: &str, active: bool, enabled: bool) {
        let fill = if active {
            Color::rgb(0x244d48)
        } else if enabled && self.hovered(r) {
            Color::rgb(0x303646)
        } else {
            FIELD
        };
        let edge = if active { Color::rgb(0x458778) } else { EDGE };
        let color = if active {
            ACCENT
        } else if enabled {
            TEXT
        } else {
            DIM
        };
        self.c.fill_rrect(r, 4., fill);
        self.c.stroke_rrect(r, 4., 1., edge);
        self.c.text_center(LABEL, r, color, text);
    }

    fn choice(&mut self, r: Rect, index: usize, plain: i32, label: &str, current: i32) {
        self.button(r, label, current == plain, true);
        self.hits.push(Hit {
            r,
            t: Target::Choice(specs::TIME.settings[index].id.into(), plain),
        });
    }

    fn value(&mut self, r: Rect, index: usize, label: &str, show: Option<&str>) {
        let id = specs::TIME.settings[index].id;
        let fill = if self.hovered(r) {
            Color::rgb(0x303646)
        } else {
            FIELD
        };
        self.c.fill_rrect(r, 4., fill);
        self.c.stroke_rrect(r, 4., 1., EDGE);
        self.c
            .text_center(LABEL, Rect::new(r.x, r.y + 3., r.w, 14.), DIM, label);
        let actual = self.model.text(id);
        self.c.text_center(
            VALUE,
            Rect::new(r.x, r.y + 16., r.w, r.h - 18.),
            TEXT,
            show.unwrap_or(&actual),
        );
        self.hits.push(Hit {
            r,
            t: Target::Knob(id.into()),
        });
    }

    fn plain(&self, index: usize) -> i32 {
        self.model.plain(specs::TIME.settings[index].id) as i32
    }

    fn graph(&mut self, data: &GraphData) {
        self.c
            .fill_rrect(Rect::new(12., 153., 812., 259.), 5., WELL);
        self.c
            .stroke_rrect(Rect::new(12., 153., 812., 259.), 5., 1., EDGE);
        let color = if data.time { ACCENT } else { VIOLET };
        let scale = if data.time {
            let depth = self.plain(TIME_DEPTH) as f32 / 1000.;
            [2., 1.5, 1., 0.5, 0.].map(|v| format!("{:.2}×", v * depth))
        } else {
            ["100%", "75%", "50%", "25%", "0%"].map(str::to_owned)
        };
        for (i, label) in scale.into_iter().enumerate() {
            let y = GRAPH.y + GRAPH.h * i as f32 / 4.;
            self.c.line(GRAPH.x, y, GRAPH.right(), y, 1., EDGE);
            self.c.text_right(SMALL, 48., y - 6., DIM, &label);
        }
        let divisions = if data.time { 15 } else { 16 };
        for i in 0..=divisions {
            let x = GRAPH.x + GRAPH.w * i as f32 / divisions as f32;
            let line = if i % 4 == 0 {
                EDGE
            } else {
                Color::rgb(0x242833)
            };
            self.c.line(x, GRAPH.y, x, GRAPH.bottom(), 1., line);
            if i % 4 == 0 && i < divisions {
                self.c.text(SMALL, x + 3., 394., DIM, &(i + 1).to_string());
            }
        }

        self.c.push_clip(Rect::new(
            GRAPH.x - 4.,
            GRAPH.y - 5.,
            GRAPH.w + 8.,
            GRAPH.h + 10.,
        ));
        if let Some(peaks) = data.waveform {
            let middle = GRAPH.y + GRAPH.h * 0.5;
            for (i, peak) in peaks.into_iter().enumerate() {
                let x = GRAPH.x + GRAPH.w * (i as f32 + 0.5) / WAVE_POINTS as f32;
                let h = peak * GRAPH.h * 0.31;
                if h >= 1. {
                    self.c
                        .line(x, middle - h, x, middle + h, 2., Color::rgb(0x303d50));
                }
            }
        }
        if data.time {
            let shape = self.plain(24);
            let points = data.values.map(|v| f64::from(v) / 1000.);
            if shape == 1 {
                for (i, pair) in points.windows(2).enumerate() {
                    let x = GRAPH.x + GRAPH.w * i as f32 / 15.;
                    let next = x + GRAPH.w / 15.;
                    let from = GRAPH.bottom() - GRAPH.h * pair[0] as f32;
                    let to = GRAPH.bottom() - GRAPH.h * pair[1] as f32;
                    self.c.line(x, from, next, from, 2., color);
                    self.c.line(next, from, next, to, 2., color);
                }
            } else {
                let curve: [(f32, f32); 121] = std::array::from_fn(|i| {
                    let phase = i as f64 / 120.;
                    (
                        GRAPH.x + phase as f32 * GRAPH.w,
                        GRAPH.bottom() - GRAPH.h * curve_value(&points, phase, shape) as f32,
                    )
                });
                self.c.polyline(&curve, 2.3, color);
            }
            for (i, value) in points.into_iter().enumerate() {
                let x = GRAPH.x + GRAPH.w * i as f32 / 15.;
                let y = GRAPH.bottom() - GRAPH.h * value as f32;
                self.c
                    .fill_rrect(Rect::new(x - 4., y - 4., 8., 8.), 4., color);
            }
        } else {
            let w = GRAPH.w / 16.;
            for (i, value) in data.values.into_iter().enumerate() {
                let x = GRAPH.x + i as f32 * w;
                let h = GRAPH.h * value as f32 / 1000.;
                self.c.fill_rect(
                    Rect::new(x + 2., GRAPH.bottom() - h, w - 4., h),
                    Color::rgb(0x363356),
                );
                self.c.line(
                    x + 2.,
                    GRAPH.bottom() - h,
                    x + w - 2.,
                    GRAPH.bottom() - h,
                    2.,
                    color,
                );
            }
        }
        if data.playing == Some(data.slot) && data.waveform.is_some() {
            let x = GRAPH.x + GRAPH.w * data.phase;
            self.c
                .line(x, GRAPH.y, x, GRAPH.bottom(), 1.5, Color::rgb(0xf5ffff));
        }
        self.c.pop_clip();
    }
}

pub fn render(
    c: &mut Canvas,
    model: &dyn Model,
    state: &ViewState,
    hint: &str,
    data: &GraphData,
) -> Vec<Hit> {
    c.begin_frame(None);
    c.clear(BG);
    c.fill_rect_gradient(Rect::new(0., 0., 836., 69.), Color::rgb(0x2a303d), Color::rgb(0x20232e), 0.0);
    c.line(0., 68., 836., 68., 1., EDGE);
    os_ui::kit::lemon::lemon_mark(c, 23.0, 22.0, 5.0, TEXT);
    c.text(
        Font::condensed(25, 0).bold(),
        36.,
        7.,
        TEXT,
        "ML TIME SHAPER",
    );
    let mut ui = Ui {
        c,
        model,
        state,
        hits: vec![Hit {
            r: BRAND,
            t: Target::Logo,
        }],
    };
    let clock = ui.plain(CLOCK);
    let timing = if clock == 1 {
        RATE_HZ
    } else if ui.plain(25) == 1 {
        25
    } else {
        0
    };
    ui.value(
        Rect::new(207., 12., 79., 43.),
        timing,
        if clock == 1 { "FREE RATE" } else { "CYCLE" },
        None,
    );
    ui.choice(Rect::new(295., 12., 58., 20.), CLOCK, 0, "Sync", clock);
    ui.choice(Rect::new(295., 35., 58., 20.), CLOCK, 1, "Free", clock);
    if clock == 0 {
        let length = ui.plain(25);
        ui.choice(Rect::new(359., 12., 66., 20.), 25, 0, "Standard", length);
        ui.choice(Rect::new(359., 35., 66., 20.), 25, 1, "2 bars", length);
    }
    if data.advanced {
        let trigger = ui.plain(TRIGGER);
        ui.c.text(LABEL, 444., 12., DIM, "TRIGGER");
        for (i, text) in ["Run", "MIDI", "Audio"].into_iter().enumerate() {
            ui.choice(
                Rect::new(444. + 52. * i as f32, 30., 48., 25.),
                TRIGGER,
                i as i32,
                text,
                trigger,
            );
        }
        if trigger != 0 {
            let one_shot = ui.plain(ONE_SHOT);
            ui.choice(
                Rect::new(607., 12., 68., 20.),
                ONE_SHOT,
                0,
                "Loop",
                one_shot,
            );
            ui.choice(
                Rect::new(607., 35., 68., 20.),
                ONE_SHOT,
                1,
                "One shot",
                one_shot,
            );
        }
        if trigger == 2 {
            ui.value(Rect::new(683., 12., 67., 43.), SENSITIVITY, "SENS.", None);
        }
    }
    ui.value(Rect::new(759., 12., 65., 43.), 4, "MIX", None);

    ui.button(TIME, "Time", data.time, true);
    ui.button(VOLUME, "Volume", !data.time, true);
    ui.button(PREV, "<", false, true);
    ui.button(NEXT, ">", false, true);
    let first = data.slot / 12 * 12;
    let slot_param = if data.time { TIME_SLOT } else { VOLUME_SLOT };
    for i in 0..12 {
        let slot = first + i;
        let rect = slot_rect(i);
        ui.choice(
            rect,
            slot_param,
            slot as i32,
            &(slot + 1).to_string(),
            data.slot as i32,
        );
        if data.playing == Some(slot) {
            ui.c.fill_rrect(
                Rect::new(rect.right() - 9., rect.y + 5., 4., 4.),
                2.,
                ACCENT,
            );
        }
    }

    ui.button(
        PAINT,
        if data.paint { "Paint" } else { "Point" },
        data.paint,
        true,
    );
    let presets = if data.time {
        ["Straight", "Reverse", "Tape stop", "Stutter"]
    } else {
        ["All on", "Chop", "Pump", "Mute"]
    };
    for (i, label) in presets.into_iter().enumerate() {
        ui.button(preset_rect(i), label, false, true);
    }
    ui.button(COPY, "Copy", false, true);
    ui.button(PASTE, "Paste", false, data.can_paste);
    ui.button(ROTATE, "Rotate >", false, true);
    if data.time {
        let shape = ui.plain(24);
        ui.choice(Rect::new(694., 118., 40., 29.), 24, 0, "Line", shape);
        ui.choice(Rect::new(738., 118., 40., 29.), 24, 1, "Hold", shape);
        ui.choice(Rect::new(782., 118., 42., 29.), 24, 2, "Slew", shape);
    }
    ui.graph(data);

    let mode = ui.plain(1);
    ui.choice(Rect::new(12., 421., 55., 20.), 1, 0, "Gate", mode);
    ui.choice(Rect::new(12., 444., 55., 20.), 1, 1, "Repeat", mode);
    ui.value(Rect::new(74., 421., 83., 43.), 2, "REPEATS", None);
    ui.value(Rect::new(165., 421., 88., 43.), 3, "SMOOTH", None);
    if data.advanced {
        ui.value(
            Rect::new(261., 421., 88., 43.),
            SEQUENCE,
            "SEQ. CYCLES",
            None,
        );
        ui.value(Rect::new(357., 421., 88., 43.), PHASE_OFFSET, "PHASE", None);
        ui.value(
            Rect::new(453., 421., 88., 43.),
            TIME_DEPTH,
            "TIME DEPTH",
            None,
        );
        ui.value(
            Rect::new(549., 421., 132., 43.),
            INTERPOLATION,
            "DELAY QUALITY",
            None,
        );
    }
    ui.value(Rect::new(728., 421., 96., 43.), 5, "OUTPUT", None);
    let guidance = if !hint.is_empty() {
        hint
    } else if data.time {
        "Time offset in cycles. Draw a rising curve to slow playback. The Volume pattern also applies."
    } else {
        "Draw the volume pattern. Drag across several steps with Paint enabled."
    };
    ui.c.text_clip(SMALL, 14., 479., 671., DIM, guidance);
    ui.hits
}
