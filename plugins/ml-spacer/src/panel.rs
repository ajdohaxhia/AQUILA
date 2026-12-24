// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::dsp::{
    BANDS, KEY_FLOOR, MAX_CUT_DB, Processor, Settings, band_frequency, band_position,
};
use crate::{NAME, SUBTITLE};
use lemon_small_fx::{
    Mark, Setting, Spec,
    editor::Extension,
    view::{Hit, Model, Target, ViewState},
};
use nih_plug::prelude::GuiContext;
use os_ui::kit::{State, lemon};
use os_ui::{Canvas, Color, Font, Rect};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

const STEPS: i32 = 600;
pub(crate) const FREEZE_INDEX: usize = 5;
pub(crate) const PARAM_COUNT: usize = 9;
const PARAMS: [Setting; PARAM_COUNT] = [
    setting("amount", "Amount", (0, 100), 40, None),
    setting("low_cut", "Low Cut", (0, STEPS), 0, None),
    setting("high_cut", "High Cut", (0, STEPS), STEPS, None),
    setting("attack", "Attack", (0, STEPS), 226, None),
    setting("release", "Release", (0, STEPS), 338, None),
    setting("freeze", "Freeze", (0, 1), 0, None),
    setting("pan", "Pan", (-100, 100), 0, Some(0)),
    setting("mode", "Stereo Mode", (0, 1), 0, None),
    setting("audition", "SC Audition", (0, 1), 0, None),
];

const fn setting(
    id: &'static str,
    name: &'static str,
    range: (i32, i32),
    start: i32,
    magnet: Option<i32>,
) -> Setting {
    Setting {
        id,
        name,
        range,
        start,
        magnet,
    }
}

pub(crate) fn settings(
    [
        amount,
        low,
        high,
        attack,
        release,
        freeze,
        pan,
        mode,
        audition,
    ]: [i32; PARAM_COUNT],
) -> Settings {
    Settings {
        amount: amount as f32 * 0.01,
        low_hz: scaled(low, 20.0, 20_000.0),
        high_hz: scaled(high, 20.0, 20_000.0),
        attack_ms: scaled(attack, 1.0, 300.0),
        release_ms: scaled(release, 10.0, 1200.0),
        pan: pan as f32 * 0.01,
        mid_side: mode != 0,
        audition: audition != 0,
        freeze: freeze != 0,
    }
}

fn scaled(value: i32, min: f32, max: f32) -> f32 {
    min * (max / min).powf(value as f32 / STEPS as f32)
}

fn limits(index: usize) -> (f32, f32, &'static str) {
    match index {
        1 | 2 => (20.0, 20_000.0, "Hz"),
        3 => (1.0, 300.0, "ms"),
        _ => (10.0, 1200.0, "ms"),
    }
}

fn text(index: usize, value: i32) -> String {
    match index {
        0 | 6 => format!("{value}%"),
        5 | 8 => if value == 0 { "Off" } else { "On" }.into(),
        7 => if value == 0 { "L/R" } else { "M/S" }.into(),
        _ => {
            let (min, max, unit) = limits(index);
            let value = scaled(value, min, max);
            match (unit, value) {
                ("Hz", 1000.0..) => format!("{:.2} kHz", value / 1000.0),
                ("Hz", _) => format!("{value:.0} Hz"),
                ("ms", ..10.0) => format!("{value:.1} ms"),
                _ => format!("{value:.0} ms"),
            }
        }
    }
}

fn parse(index: usize, input: &str) -> Option<i32> {
    let input = input.trim().to_ascii_lowercase();
    let (value, factor) = match index {
        5 | 8 => {
            return match input.as_str() {
                "off" | "0" => Some(0),
                "on" | "1" => Some(1),
                _ => None,
            };
        }
        7 => {
            return match input.as_str() {
                "l/r" | "stereo" | "0" => Some(0),
                "m/s" | "mid/side" | "1" => Some(1),
                _ => None,
            };
        }
        0 | 6 => (input.strip_suffix('%').unwrap_or(&input), 1.0),
        1 | 2 => input.strip_suffix("khz").map_or_else(
            || (input.strip_suffix("hz").unwrap_or(&input), 1.0),
            |value| (value, 1000.0),
        ),
        _ => input.strip_suffix("ms").map_or_else(
            || {
                input
                    .strip_suffix('s')
                    .map_or((input.as_str(), 1.0), |value| (value, 1000.0))
            },
            |value| (value, 1.0),
        ),
    };
    let value = value.trim().parse::<f32>().ok()? * factor;
    if !value.is_finite() {
        return None;
    }
    if index == 0 || index == 6 {
        let (min, max) = PARAMS[index].range;
        return Some(value.round().clamp(min as f32, max as f32) as i32);
    }
    let (min, max, _) = limits(index);
    let position = (value.clamp(min, max) / min).ln() / (max / min).ln();
    Some((position * STEPS as f32).round() as i32)
}

pub(crate) static SPEC: Spec = Spec {
    name: NAME,
    word: "SPACER",
    about: SUBTITLE,
    settings: &PARAMS,
    studio_settings: 0,
    version: Some(1),
    any_version: false,
    fields: &[],
    tail: &[],
    blank: None,
    locate: None,
    size: (708, 390),
    cards: &[],
    controls: &[],
    display: None,
    mark: Mark {
        x: 25.0,
        y: 30.0,
        anchor: 0.0,
        stacked: false,
    },
    hint: None,
    labels: &[],
    text,
    parse,
    sound: |_, _| unreachable!("ML Spacer needs a sidechain through its own plugin wrapper"),
    rings: false,
};

// Only the editor polls these meters. Audio processing never waits for the editor.
pub(crate) struct Readings {
    advanced: AtomicBool,
    key_peak: AtomicU32,
    key_levels: [AtomicU32; BANDS],
    reduction: [AtomicU32; BANDS],
    range: [AtomicU32; 2],
}

impl Default for Readings {
    fn default() -> Self {
        Self {
            advanced: AtomicBool::new(false),
            key_peak: AtomicU32::new(0),
            key_levels: std::array::from_fn(|_| AtomicU32::new(0)),
            reduction: std::array::from_fn(|_| AtomicU32::new(0)),
            range: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

impl Readings {
    pub fn clear(&self) {
        self.key_peak.store(0, Relaxed);
        for dst in self
            .reduction
            .iter()
            .chain(&self.key_levels)
            .chain(&self.range)
        {
            dst.store(0, Relaxed);
        }
    }

    pub fn update(&self, processor: &Processor) {
        self.key_peak.store(processor.key_peak.to_bits(), Relaxed);
        for (i, dst) in self.reduction.iter().enumerate() {
            dst.store(processor.plot_cut(i).to_bits(), Relaxed);
            self.key_levels[i].store(processor.key_levels[i].to_bits(), Relaxed);
        }
        for (dst, hz) in self.range.iter().zip(processor.range) {
            dst.store(band_position(hz).to_bits(), Relaxed);
        }
    }
}

const BG: Color = Color::rgb(0x171c24);
const CARD: Color = Color::rgb(0x222b37);
const GRAPH: Color = Color::rgb(0x10151c);
const BORDER: Color = Color::rgb(0x354352);
const TEXT: Color = Color::rgb(0xf0f6ff);
const MUTED: Color = Color::rgb(0xbccee0);
const ACCENT: Color = Color::rgb(0x79e0ca);
const REDUCTION: Color = Color::rgb(0xffc078);
const ACTIVE_TEXT: Color = Color::rgb(0x12201f);
const SMALL: Font = Font::new(11);
const LABEL: Font = Font::new(12);
const ADVANCED: Rect = Rect::new(576.0, 24.0, 110.0, 29.0);

fn button(canvas: &mut Canvas, r: Rect, label: &str, active: bool, mouse: Option<(f32, f32)>) {
    let hovered = mouse.is_some_and(|(x, y)| r.contains(x, y));
    let bg = if active {
        ACCENT
    } else if hovered {
        BORDER
    } else {
        GRAPH
    };
    canvas.fill_rrect(r, 5.0, bg);
    canvas.stroke_rrect(r, 5.0, 1.0, if hovered && !active { MUTED } else { BORDER });
    canvas.text_center(
        LABEL.bold(),
        r,
        if active { ACTIVE_TEXT } else { TEXT },
        label,
    );
}

struct Panel<'a> {
    canvas: &'a mut Canvas,
    model: &'a dyn Model,
    state: &'a ViewState,
    hits: Vec<Hit>,
}

impl Panel<'_> {
    fn knob(&mut self, index: usize, x: f32, y: f32, radius: f32, value: Option<&str>) {
        let param = PARAMS[index];
        let r = Rect::new(
            x - radius - 7.0,
            y - radius - 4.0,
            2.0 * radius + 14.0,
            2.0 * radius + 46.0,
        );
        let target = Target::Knob(param.id.into());
        let pressed = self.state.pressed.as_ref() == Some(&target);
        let hover =
            self.state.pressed.is_none() && self.state.mouse.is_some_and(|(x, y)| r.contains(x, y));
        lemon::dial(
            self.canvas,
            x,
            y,
            radius,
            3.0,
            self.model.norm(param.id),
            index == 6,
            ACCENT,
            State {
                hover,
                pressed,
                ..State::NORMAL
            },
        );
        self.canvas.text_center(
            LABEL.bold(),
            Rect::new(x - 51.0, y + radius + 6.0, 102.0, 16.0),
            TEXT,
            param.name,
        );
        let readout = self.model.text(param.id);
        self.canvas.text_center(
            LABEL,
            Rect::new(x - 51.0, y + radius + 24.0, 102.0, 16.0),
            MUTED,
            value.unwrap_or(&readout),
        );
        self.hits.push(Hit { r, t: target });
    }

    fn choice(&mut self, index: usize, r: Rect, label: &str, active: bool, selected: i32) {
        button(self.canvas, r, label, active, self.state.mouse);
        self.hits.push(Hit {
            r,
            t: Target::Choice(PARAMS[index].id.into(), selected),
        });
    }
}

impl Readings {
    fn chart(
        &self,
        canvas: &mut Canvas,
        model: &dyn Model,
        mouse: Option<(f32, f32)>,
        advanced: bool,
    ) {
        let well = Rect::new(228.0, 77.0, 458.0, if advanced { 179.0 } else { 281.0 });
        canvas.fill_rrect(well, 10.0, GRAPH);
        canvas.stroke_rrect(well, 10.0, 1.0, BORDER);
        let plot = Rect::new(258.0, 102.0, 373.0, well.h - 75.0);
        let load = |dst: &AtomicU32| f32::from_bits(dst.load(Relaxed));
        let frozen = model.norm("freeze") > 0.5;
        let [low, high] = if frozen && load(&self.range[1]) > 0.0 {
            self.range.each_ref().map(load)
        } else {
            [model.norm("low_cut"), model.norm("high_cut")]
        };
        if low < high {
            canvas.fill_rect(
                Rect::new(plot.x + low * plot.w, plot.y, (high - low) * plot.w, plot.h),
                ACCENT.with_alpha(12),
            );
        }
        for (hz, label) in [
            (20.0, "20"),
            (100.0, "100"),
            (500.0, "500"),
            (2000.0, "2k"),
            (10000.0, "10k"),
            (20000.0, "20k Hz"),
        ] {
            let x = plot.x + band_position(hz) * plot.w;
            canvas.line(x, plot.y, x, plot.bottom(), 1.0, BORDER);
            canvas.text_center(
                SMALL,
                Rect::new(x - 24.0, plot.bottom() + 10.0, 48.0, 15.0),
                MUTED,
                label,
            );
        }
        for (i, (key, label)) in [("0", "0"), ("−24", "−6"), ("−48", "−12"), ("−72", "−18 dB")]
            .into_iter()
            .enumerate()
        {
            let y = plot.y + i as f32 * plot.h / 3.0;
            canvas.line(plot.x, y, plot.right(), y, 1.0, BORDER);
            canvas.text_right(Font::new(10), plot.x - 6.0, y - 6.0, ACCENT, key);
            canvas.text(SMALL, plot.right() + 8.0, y - 6.0, MUTED, label);
        }
        let cuts = self.reduction.each_ref().map(load);
        let key_db = self
            .key_levels
            .each_ref()
            .map(|value| (20.0 * load(value).max(0.00025).log10()).clamp(-72.0, 0.0));
        let line = |values: &[f32; BANDS], max: f32| {
            std::array::from_fn::<_, BANDS, _>(|i| {
                (
                    plot.x + i as f32 / (BANDS - 1) as f32 * plot.w,
                    plot.y + values[i] / max * plot.h,
                )
            })
        };
        let reduce_line = line(&cuts, MAX_CUT_DB);
        let mut fill = Vec::with_capacity(reduce_line.len() + 2);
        fill.push((plot.x, plot.y));
        fill.extend(reduce_line);
        fill.push((plot.right(), plot.y));
        canvas.fill_polygon(&fill, REDUCTION.with_alpha(39));
        canvas.polyline(&line(&key_db, -72.0), 1.5, ACCENT);
        canvas.polyline(&reduce_line, 2.0, REDUCTION);

        let footer = well.bottom() - 24.0;
        canvas.line(246.0, footer + 8.0, 263.0, footer + 8.0, 2.0, ACCENT);
        canvas.text(SMALL, 270.0, footer, MUTED, "Sidechain");
        canvas.line(349.0, footer + 8.0, 366.0, footer + 8.0, 2.0, REDUCTION);
        canvas.text(SMALL, 373.0, footer, MUTED, "Reduction");
        if let Some((x, _)) = mouse.filter(|&(x, y)| plot.contains(x, y)) {
            let position = (x - plot.x) / plot.w;
            let index = position * (BANDS - 1) as f32;
            let linear = |values: &[f32; BANDS]| {
                let left = values[index.floor() as usize];
                left + index.fract() * (values[index.ceil() as usize] - left)
            };
            canvas.line(x, plot.y, x, plot.bottom(), 1.0, MUTED.with_alpha(176));
            canvas.text_right(
                SMALL,
                669.0,
                82.0,
                TEXT,
                &format!(
                    "{:.0} Hz   |   Key {:.1} dB   |   Cut {:.1} dB",
                    band_frequency(position),
                    linear(&key_db),
                    -linear(&cuts)
                ),
            );
        }
    }
}

impl Extension for Readings {
    fn render(
        &self,
        canvas: &mut Canvas,
        model: &dyn Model,
        state: &ViewState,
        _: &str,
    ) -> Option<Vec<Hit>> {
        canvas.begin_frame(None);
        canvas.clear(BG);
        canvas.fill_rect_gradient(Rect::new(0.0, 0.0, 708.0, 66.0), Color::rgb(0x25313c), BG, 0.0);
        lemon::lemon_mark(canvas, 33.0, 30.0, 7.0, ACCENT);
        canvas.text(Font::new(24).bold(), 52.0, 16.0, TEXT, NAME);
        canvas.text(LABEL, 23.0, 48.0, MUTED, SUBTITLE);
        let visible = os_plugkit::visibility::stock_dsp_controls();
        let advanced = visible && self.advanced.load(Relaxed);
        if visible {
            button(canvas, ADVANCED, "Advanced", advanced, state.mouse);
        }

        let left = Rect::new(21.0, 77.0, 188.0, 281.0);
        canvas.fill_rect_gradient(left, CARD.mix(ACCENT, 0.06), CARD.shade(-0.15), 10.0);
        canvas.stroke_rrect(left.inset(0.5), 9.5, 1.0, BORDER);
        let active = f32::from_bits(self.key_peak.load(Relaxed)) >= KEY_FLOOR;
        let freeze = model.norm("freeze") > 0.5;
        let status = if freeze {
            "Reduction held"
        } else if model.norm("low_cut") >= model.norm("high_cut") {
            "Cut range is closed"
        } else if active {
            "Sidechain active"
        } else {
            "Waiting for sidechain audio"
        };
        canvas.text_center(
            SMALL,
            Rect::new(25.0, 365.0, 180.0, 16.0),
            if freeze || active { ACCENT } else { MUTED },
            status,
        );
        self.chart(canvas, model, state.mouse, advanced);

        let mut ui = Panel {
            canvas,
            model,
            state,
            hits: Vec::new(),
        };
        ui.knob(0, 115.0, 135.0, 39.0, None);
        ui.knob(1, 68.0, 245.0, 21.0, None);
        ui.knob(2, 162.0, 245.0, 21.0, None);
        ui.choice(
            FREEZE_INDEX,
            Rect::new(43.0, 316.0, 144.0, 28.0),
            "Freeze",
            freeze,
            i32::from(!freeze),
        );
        if advanced {
            let mid_side = model.norm("mode") > 0.5;
            let pan = model.plain("pan").round() as i32;
            let pan_value = if pan == 0 {
                String::from("Center")
            } else {
                let sides = if mid_side {
                    ["Mid", "Side"]
                } else {
                    ["Left", "Right"]
                };
                format!("{}% {}", pan.abs(), sides[usize::from(pan > 0)])
            };
            ui.canvas
                .fill_rrect(Rect::new(228.0, 266.0, 458.0, 92.0), 10.0, CARD);
            ui.knob(3, 277.0, 299.0, 17.0, None);
            ui.knob(4, 366.0, 299.0, 17.0, None);
            ui.knob(6, 455.0, 299.0, 17.0, Some(&pan_value));
            ui.choice(7, Rect::new(514.0, 279.0, 72.0, 25.0), "L/R", !mid_side, 0);
            ui.choice(7, Rect::new(592.0, 279.0, 72.0, 25.0), "M/S", mid_side, 1);
            let audition = model.norm("audition") > 0.5;
            ui.choice(
                8,
                Rect::new(514.0, 313.0, 150.0, 30.0),
                "SC Audition",
                audition,
                i32::from(!audition),
            );
        }
        ui.hits.push(Hit {
            r: Rect::new(19.0, 15.0, 127.0, 29.0),
            t: Target::Logo,
        });
        Some(ui.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}

    fn click(&self, x: f32, y: f32, _: Option<&Arc<dyn GuiContext>>) -> bool {
        if os_plugkit::visibility::stock_dsp_controls() && ADVANCED.contains(x, y) {
            self.advanced.fetch_xor(true, Relaxed);
            return true;
        }
        false
    }
}
