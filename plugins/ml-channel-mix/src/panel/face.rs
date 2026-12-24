// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Panel, SIZE, choices};
use crate::{Channel, dsp, settings};
use lemon_small_fx::{
    editor::Extension,
    view::{Hit, Model, Target, ViewState},
};
use nih_plug::prelude::GuiContext;
use os_plugkit::vals::Vals;
use os_ui::{Canvas, Color, Font, Rect};
use std::{
    sync::{Arc, atomic::Ordering::Relaxed},
    time::Duration,
};

const ACCENT: Color = Color::rgb(0x20acff);
const AMBER: Color = Color::rgb(0xffb146);
const TEXT: Color = Color::rgb(0xf2efe9);
const MUTED: Color = Color::rgb(0xb5b9bf);
const BORDER: Color = Color::rgb(0x52575e);
const RECESS: Color = Color::rgb(0x111418);
const CLIP: Color = Color::rgb(0xff7668);

const WIDTH: f32 = SIZE.0 as f32;
const HEIGHT: f32 = SIZE.1 as f32;
const EDGE: f32 = 12.0;
const GAP: f32 = 6.0;
const METER_WIDTH: f32 = 98.0;
const FOOT: f32 = HEIGHT - 26.0;
const ROW_HEIGHT: f32 = 22.0;
const LAST_ROW: f32 = 33.0;
const TRACK_END: f32 = 116.0;
const A: Rect = Rect::new(WIDTH - 204.0, 17.0, 34.0, 26.0);
const B: Rect = Rect::new(WIDTH - 166.0, 17.0, 34.0, 26.0);
const COPY: Rect = Rect::new(WIDTH - 126.0, 17.0, 108.0, 26.0);

#[derive(Clone, Copy)]
enum Stage {
    Cleanup,
    Gate,
    Tone,
    Compressor,
    Reverb,
    Delay,
    Doubler,
}

impl Stage {
    fn title(self) -> &'static str {
        match self {
            Self::Cleanup => "CLEANUP",
            Self::Gate => "GATE",
            Self::Tone => "EQ",
            Self::Compressor => "COMPRESS",
            Self::Reverb => "REVERB",
            Self::Delay => "DELAY",
            Self::Doubler => "DOUBLER",
        }
    }

    fn weight(self) -> f32 {
        match self {
            Self::Tone => 1.38,
            Self::Compressor => 1.27,
            Self::Cleanup | Self::Delay => 1.13,
            Self::Gate | Self::Reverb | Self::Doubler => 1.0,
        }
    }
}

fn top(channel: Channel) -> f32 {
    if channel == Channel::Vocal {
        76.0
    } else {
        105.0
    }
}

fn endpoints(channel: Channel) -> [Rect; 2] {
    let y = top(channel);
    [EDGE, WIDTH - EDGE - METER_WIDTH].map(|x| Rect::new(x, y, METER_WIDTH, FOOT - y))
}

fn section(canvas: &mut Canvas, r: Rect, title: &str) {
    canvas.fill_rect_gradient(r, Color::rgb(0x2d3035), Color::rgb(0x202327), 7.0);
    canvas.stroke_rrect(r, 7.0, 1.0, BORDER);
    let header = Rect::new(r.x + 2.0, r.y + 2.0, r.w - 4.0, 33.0);
    canvas.fill_rect_gradient(header, Color::rgb(0x35383d), Color::rgb(0x292c30), 5.0);
    canvas.text_center(Font::new(14).bold(), header, TEXT, title);
    canvas.fill_rect(Rect::new(r.x + 1.0, r.y + 36.0, r.w - 2.0, 1.0), RECESS);
}

fn button(canvas: &mut Canvas, r: Rect, text: &str, on: bool, hover: bool) {
    let (top, bottom, outline) = match (on, hover) {
        (true, _) => (Color::rgb(0x213e52), Color::rgb(0x152831), ACCENT),
        (false, true) => (Color::rgb(0x41464d), Color::rgb(0x282d32), MUTED),
        (false, false) => (Color::rgb(0x33373d), Color::rgb(0x212429), BORDER),
    };
    canvas.fill_rect_gradient(r, top, bottom, 4.0);
    canvas.stroke_rrect(r, 4.0, 1.0, outline);
    canvas.text_center(
        Font::new(12).bold(),
        r,
        if on || hover { TEXT } else { MUTED },
        text,
    );
}

fn label(canvas: &mut Canvas, center: f32, y: f32, text: &str) {
    canvas.text_center(
        Font::new(12).bold(),
        Rect::new(center - 43.0, y, 86.0, 16.0),
        MUTED,
        text,
    );
}

struct Controls<'a> {
    canvas: &'a mut Canvas,
    model: &'a dyn Model,
    state: &'a ViewState,
    hits: Vec<Hit>,
    panel: &'a Panel,
    plots: bool,
}

impl Controls<'_> {
    fn hovered(&self, r: Rect) -> bool {
        self.state.mouse.is_some_and(|(x, y)| r.contains(x, y))
    }

    fn setting(&self, index: usize) -> &'static str {
        self.panel.params.spec.settings[index].id
    }

    fn plain(&self, index: usize) -> i32 {
        self.model.plain(self.setting(index)).round() as i32
    }

    fn button(&mut self, r: Rect, text: &str, active: bool) {
        let hover = self.hovered(r);
        button(self.canvas, r, text, active, hover);
    }

    fn choices(&mut self, index: usize, r: Rect, columns: usize) {
        let id = self.setting(index);
        let labels = choices(self.panel.channel, index).expect("choice parameter");
        let active = self.plain(index);
        let width = (r.w + 3.0) / columns as f32;
        for (i, text) in labels.iter().enumerate() {
            let last_full = columns == 2 && labels.len() == 3 && i == 2;
            let chip = Rect::new(
                r.x + width * (i % columns) as f32,
                r.y + (r.h + 3.0) * (i / columns) as f32,
                if last_full { r.w } else { width - 3.0 },
                r.h,
            );
            self.button(chip, text, i as i32 == active);
            self.hits.push(Hit {
                r: chip,
                t: Target::Choice(id.into(), i as i32),
            });
        }
    }

    fn toggle(&mut self, index: usize, r: Rect, text: &str) {
        let active = self.plain(index) != 0;
        self.button(r, text, active);
        self.hits.push(Hit {
            r,
            t: Target::Choice(self.setting(index).into(), i32::from(!active)),
        });
    }

    fn knob(&mut self, index: usize, x: f32, y: f32, radius: f32) {
        let id = self.setting(index);
        let target = Target::Knob(id.into());
        let r = Rect::new(
            x - radius - 3.0,
            y - radius - 3.0,
            2.0 * radius + 6.0,
            2.0 * radius + 6.0,
        );
        let state = os_ui::kit::State {
            hover: self.hovered(r),
            pressed: self.state.pressed.as_ref() == Some(&target),
            ..os_ui::kit::State::NORMAL
        };
        os_ui::kit::lemon::dial(
            self.canvas,
            x,
            y,
            radius,
            3.0,
            self.model.norm(id),
            true,
            ACCENT,
            state,
        );
        self.hits.push(Hit { r, t: target });
    }

    fn fader(&mut self, index: usize, x: f32, top: f32, bottom: f32, title: &str) {
        let id = self.setting(index);
        let length = bottom - top;
        let target = Target::Fader(id.into(), length);
        let r = Rect::new(x - 19.0, top - 9.0, 38.0, length + 18.0);
        let active = self.hovered(r) || self.state.pressed.as_ref() == Some(&target);
        let y = bottom - self.model.norm(id).clamp(0.0, 1.0) * length;
        let start = if self.panel.params.spec.settings[index].range.0 < 0 {
            (top + bottom) * 0.5
        } else {
            bottom
        };
        let canvas = &mut *self.canvas;
        label(canvas, x, top - 28.0, title);
        canvas.fill_rrect(
            Rect::new(x - 4.0, top - 4.0, 8.0, length + 8.0),
            4.0,
            RECESS,
        );
        canvas.fill_rrect(
            Rect::span(x - 2.0, x + 2.0, y.min(start), y.max(start)),
            2.0,
            ACCENT,
        );
        for i in 0..=8 {
            let y = top + length * i as f32 / 8.0;
            let outer = if i % 4 == 0 { 17.0 } else { 14.0 };
            canvas.line(x - outer, y, x - 10.0, y, 1.0, BORDER);
            canvas.line(x + 10.0, y, x + outer, y, 1.0, BORDER);
        }
        let cap = Rect::new(x - 16.0, y - 8.0, 32.0, 16.0);
        canvas.fill_rect_gradient(cap, Color::rgb(0x4a4f56), Color::rgb(0x22252a), 4.0);
        canvas.stroke_rrect(cap, 4.0, 1.0, if active { ACCENT } else { BORDER });
        canvas.fill_rect(Rect::new(x - 12.0, y - 1.0, 24.0, 2.0), ACCENT);
        readout(canvas, x, bottom, TEXT, &self.model.text(id));
        self.hits.push(Hit { r, t: target });
    }

    fn draw_stage(&mut self, stage: Stage, r: Rect) {
        section(self.canvas, r, stage.title());
        let bottom = r.bottom();
        let full_top = r.y + 74.0;
        let plotted_top = if self.plots { r.y + 151.0 } else { full_top };
        let track_end = bottom - TRACK_END;
        let inner = |y, h| Rect::new(r.x + 8.0, y, r.w - 16.0, h);
        let row = |from_bottom: u8| bottom - LAST_ROW - f32::from(from_bottom) * (ROW_HEIGHT + 3.0);
        match stage {
            Stage::Cleanup => {
                if self.panel.channel == Channel::Vocal {
                    self.fader(18, r.x + r.w * 0.27, full_top, track_end, "De-ess");
                    self.fader(19, r.x + r.w * 0.73, full_top, track_end, "De-harsh");
                } else {
                    self.fader(18, r.cx(), full_top, track_end, "De-harsh");
                }
                let db = f32::from_bits(self.panel.meters.deharsh.load(Relaxed));
                let meter = inner(bottom - 68.0, 5.0);
                self.canvas.fill_rrect(meter, 2.0, RECESS);
                self.canvas.fill_rrect(Rect::new(meter.x, meter.y, meter.w * (db / 18.0).clamp(0.0, 1.0), meter.h), 2.0, AMBER);
                self.canvas.text_center(Font::new(10), inner(bottom - 58.0, 17.0), MUTED, &format!("Cut {:.1} dB", db));
            }
            Stage::Gate => {
                self.fader(14, r.cx(), full_top, track_end, "Threshold");
                self.choices(15, inner(row(0), ROW_HEIGHT), 3);
            }
            Stage::Tone => {
                if self.plots {
                    self.tone_graph(inner(r.y + 47.0, 73.0));
                }
                for (index, name, fraction) in [(4, "Low", 0.26), (6, "High", 0.74)] {
                    let x = r.x + r.w * fraction;
                    self.fader(index, x, plotted_top, track_end, name);
                    let half = (r.w - 21.0) * 0.5;
                    self.choices(
                        index + 1,
                        Rect::new(x - half * 0.5, row(1), half, ROW_HEIGHT),
                        2,
                    );
                }
            }
            Stage::Compressor => {
                self.fader(8, r.x + r.w * 0.29, full_top, track_end, "Amount");
                self.gain_reduction(r, full_top, track_end);
                let auto_gain = self.panel.channel == Channel::Vocal
                    && os_plugkit::visibility::stock_dsp_controls();
                self.choices(9, inner(row(if auto_gain { 2 } else { 1 }), ROW_HEIGHT), 2);
                if auto_gain {
                    self.toggle(17, inner(row(0), ROW_HEIGHT), "Auto Gain");
                }
            }
            Stage::Reverb => {
                if self.plots {
                    let mode = self.plain(11);
                    let seconds = if mode == 0 {
                        0.0
                    } else {
                        let controls =
                            dsp::reverb_settings(self.panel.channel, (mode - 1).min(2) as usize);
                        controls.knobs[os_engine::effects::reverb::DECAY] as f32 / 10.0
                    };
                    let amount = self.model.norm(self.setting(10));
                    let graph = graph_frame(self.canvas, inner(r.y + 47.0, 73.0));
                    plot(self.canvas, graph, |x| {
                        if seconds == 0.0 {
                            0.0
                        } else {
                            amount * (-6.9 * x * 3.5 / seconds).exp()
                        }
                    });
                    graph_caption(self.canvas, graph, "0 s", "3.5 s");
                }
                self.fader(10, r.cx(), plotted_top, track_end, "Amount");
                self.choices(11, inner(row(1), ROW_HEIGHT), 2);
            }
            Stage::Delay => {
                if self.plots {
                    self.delay_graph(inner(r.y + 47.0, 73.0));
                }
                self.fader(12, r.cx(), plotted_top, track_end, "Amount");
                let stereo = self.panel.channel == Channel::Vocal
                    && os_plugkit::visibility::stock_dsp_controls();
                self.choices(13, inner(row(if stereo { 2 } else { 0 }), ROW_HEIGHT), 4);
                if stereo {
                    self.choices(16, inner(row(1), ROW_HEIGHT), 2);
                }
            }
            Stage::Doubler => {
                if self.plots {
                    self.width_graph(inner(r.y + 47.0, 73.0));
                }
                self.fader(14, r.cx(), plotted_top, track_end, "Amount");
                self.choices(15, inner(row(1), ROW_HEIGHT), 2);
            }
        }
    }

    fn tone_graph(&mut self, bounds: Rect) {
        let rate = f32::from_bits(self.panel.meters.rate.load(Relaxed));
        let rate = if rate >= 8_000.0 { rate } else { 48_000.0 };
        let mode = if self.panel.channel == Channel::Vocal {
            0
        } else {
            self.plain(16)
        };
        let coeffs = dsp::tone_coefficients(
            self.panel.channel,
            rate,
            [
                mode,
                self.plain(4),
                self.plain(5),
                self.plain(6),
                self.plain(7),
            ],
        );
        let plot_rect = graph_frame(self.canvas, bounds);
        let max_hz = f64::from(rate * 0.43).min(16_000.0);
        plot(self.canvas, plot_rect, |x| {
            let hz = 40.0 * (max_hz / 40.0).powf(f64::from(x));
            let w = std::f64::consts::TAU * hz / f64::from(rate);
            let power = coeffs.iter().map(|c| c.power(w)).product::<f64>();
            (0.5 + (10.0 * power.max(1e-24).log10() / 36.0) as f32).clamp(0.02, 0.98)
        });
        graph_caption(
            self.canvas,
            plot_rect,
            "40 Hz",
            &format!("{:.0} kHz", max_hz / 1000.0),
        );
    }

    fn delay_graph(&mut self, bounds: Rect) {
        let mode = self.plain(13);
        let stereo = self.panel.channel == Channel::Vocal && self.plain(16) == 2;
        let amount = self.model.norm(self.setting(12));
        let r = graph_frame(self.canvas, bounds);
        if mode > 0 {
            let intervals = [0.0, 0.14, 0.21, 0.29][mode.clamp(0, 3) as usize];
            for i in 0..4 {
                let x = r.x + (0.06 + intervals * i as f32) * r.w;
                let h = r.h * amount.max(0.05) * 0.67_f32.powi(i);
                let color = if stereo && i % 2 == 1 {
                    Color::rgb(0x8cd6ff)
                } else {
                    ACCENT
                };
                self.canvas
                    .fill_rrect(Rect::new(x, r.bottom() - h, 3.0, h), 1.0, color);
            }
        }
        let names = choices(self.panel.channel, 13).unwrap();
        graph_caption(
            self.canvas,
            r,
            names[mode.clamp(0, 3) as usize],
            if stereo { "L / R" } else { "" },
        );
    }

    fn width_graph(&mut self, bounds: Rect) {
        let mode = self.plain(15);
        let amount = self.model.norm(self.setting(14));
        let r = graph_frame(self.canvas, bounds);
        let [x, y] = [r.cx(), r.bottom() - 3.0];
        let radius = r.h.min(r.w * 0.5);
        for fraction in [0.33, 0.66, 1.0] {
            let pts: [(f32, f32); 19] = std::array::from_fn(|i| {
                let a = std::f32::consts::PI * i as f32 / 18.0;
                (
                    x + radius * fraction * a.cos(),
                    y - radius * fraction * a.sin(),
                )
            });
            self.canvas.rounded_polyline(&pts, 1.0, BORDER);
        }
        if mode > 0 {
            let width = radius * (0.30 + mode as f32 * 0.14) * (0.30 + amount * 0.70);
            for side in [-1.0, 1.0] {
                let point = (x + side * width, y - radius * 0.65);
                self.canvas
                    .line(x, y, point.0, point.1, 1.0, ACCENT.with_alpha(150));
                self.canvas.fill_circle(point.0, point.1, 3.0, ACCENT);
            }
        }
        graph_caption(self.canvas, r, "L", "R");
    }

    fn gain_reduction(&mut self, r: Rect, top: f32, bottom: f32) {
        let remaining = 1.0 - f32::from_bits(self.panel.meters.reduction.load(Relaxed));
        let db = 20.0 * remaining.clamp(0.001, 1.0).log10();
        let x = r.x + r.w * 0.67;
        label(self.canvas, x + 4.0, top - 28.0, "GR");
        let slot = Rect::new(x - 10.0, top, 20.0, bottom - top);
        segments(self.canvas, slot, -db / 18.0, AMBER, true, false);
        for n in [0, 6, 12, 18] {
            let y = top + slot.h * n as f32 / 18.0 - 5.0;
            let label = if n == 0 {
                "0".into()
            } else {
                format!("−{n}")
            };
            self.canvas
                .text(Font::new(9), slot.right() + 4.0, y, MUTED, &label);
        }
        readout(self.canvas, x, bottom, AMBER, &format!("{db:.1} dB"));
    }

    fn endpoint(&mut self, r: Rect, input: bool) {
        section(self.canvas, r, if input { "INPUT" } else { "OUTPUT" });
        let meter = meter_area(r);
        let first = if input { 0 } else { 2 };
        let clipped = self.panel.meters.clipped.load(Relaxed);
        for (i, title) in ["L", "R"].into_iter().enumerate() {
            let x = if i == 0 {
                meter.x + 5.0
            } else {
                meter.right() - 20.0
            };
            let peak = f32::from_bits(self.panel.meters.peak[first + i].load(Relaxed));
            let db = 20.0 * peak.max(0.001).log10();
            let slot = Rect::new(x, meter.y, 15.0, meter.h - 21.0);
            segments(
                self.canvas,
                slot,
                (db + 60.0) / 60.0,
                ACCENT,
                false,
                clipped & (1 << (first + i)) != 0,
            );
            label(self.canvas, slot.cx(), slot.bottom() + 4.0, title);
        }
        for db in [0, -12, -24, -36, -48, -60] {
            let y = meter.y + (-db as f32 / 60.0) * (meter.h - 22.0);
            self.canvas.text_center(
                Font::new(9),
                Rect::new(meter.cx() - 14.0, y - 5.0, 28.0, 10.0),
                MUTED,
                &db.to_string(),
            );
        }
        let trim = if input { 0 } else { 2 };
        label(self.canvas, r.cx(), r.bottom() - 169.0, "TRIM");
        self.knob(trim, r.cx(), r.bottom() - 127.0, 20.0);
        readout(
            self.canvas,
            r.cx(),
            r.bottom() - TRACK_END,
            TEXT,
            &self.model.text(self.setting(trim)),
        );
        let y = r.bottom() - LAST_ROW;
        if input {
            self.choices(3, Rect::new(r.x + 7.0, y, r.w - 14.0, ROW_HEIGHT), 2);
        } else {
            label(self.canvas, r.cx(), y - 23.0, "BALANCE");
            self.knob(1, r.x + 25.0, y + ROW_HEIGHT * 0.5, 9.0);
            let value = if self.plain(1) == 0 {
                "Center".into()
            } else {
                self.model.text(self.setting(1))
            };
            self.canvas.text_center(
                Font::new(12),
                Rect::new(r.x + 38.0, y, r.w - 47.0, ROW_HEIGHT),
                TEXT,
                &value,
            );
        }
    }
}

fn readout(canvas: &mut Canvas, x: f32, track_end: f32, color: Color, value: &str) {
    canvas.text_center(
        Font::new(12).bold(),
        Rect::new(x - 39.0, track_end + 13.0, 78.0, 16.0),
        color,
        value,
    );
}

fn meter_area(r: Rect) -> Rect {
    Rect::new(r.x + 8.0, r.y + 55.0, r.w - 16.0, r.h - 230.0)
}

fn segments(canvas: &mut Canvas, r: Rect, level: f32, ink: Color, top_down: bool, clip: bool) {
    const COUNT: usize = 25;
    canvas.fill_rrect(r, 3.0, RECESS);
    let height = (r.h - 6.0) / COUNT as f32;
    let lit = (level.clamp(0.0, 1.0) * COUNT as f32).ceil() as usize;
    for i in 0..COUNT {
        let from_top = if top_down { i } else { COUNT - 1 - i };
        let color = if clip && from_top == 0 {
            CLIP
        } else if i < lit {
            ink
        } else {
            Color::rgb(0x282e35)
        };
        canvas.fill_rrect(
            Rect::new(
                r.x + 3.0,
                r.y + 3.0 + from_top as f32 * height,
                r.w - 6.0,
                height - 1.5,
            ),
            0.8,
            color,
        );
    }
}

fn graph_frame(canvas: &mut Canvas, r: Rect) -> Rect {
    canvas.fill_rrect(r, 5.0, RECESS);
    canvas.stroke_rrect(r, 5.0, 1.0, BORDER);
    let graph = Rect::new(r.x + 7.0, r.y + 6.0, r.w - 14.0, r.h - 22.0);
    for i in 0..=4 {
        let x = graph.x + graph.w * i as f32 * 0.25;
        let y = graph.y + graph.h * i as f32 * 0.25;
        canvas.line(x, graph.y, x, graph.bottom(), 1.0, Color::rgb(0x22282e));
        canvas.line(graph.x, y, graph.right(), y, 1.0, Color::rgb(0x272c33));
    }
    graph
}

fn plot(canvas: &mut Canvas, r: Rect, height: impl Fn(f32) -> f32) {
    let points: [(f32, f32); 49] = std::array::from_fn(|i| {
        let f = i as f32 / 48.0;
        let x = r.x + f * r.w;
        let y = r.bottom() - height(f) * r.h;
        canvas.line(x, y, x, r.bottom(), 1.4, ACCENT.with_alpha(30));
        (x, y)
    });
    canvas.rounded_polyline(&points, 1.6, ACCENT);
}

fn graph_caption(canvas: &mut Canvas, r: Rect, start: &str, end: &str) {
    let font = Font::new(9);
    canvas.text(font, r.x, r.bottom() + 3.0, MUTED, start);
    let width = canvas.text_width(font, end);
    canvas.text(font, r.right() - width, r.bottom() + 3.0, MUTED, end);
}

impl Extension for Panel {
    fn animation_interval(&self) -> Duration {
        Duration::from_millis(40)
    }

    fn render(
        &self,
        canvas: &mut Canvas,
        model: &dyn Model,
        state: &ViewState,
        hint: &str,
    ) -> Option<Vec<Hit>> {
        canvas.begin_frame(None);
        canvas.set_theme_font(2, None);
        canvas.clear(Color::rgb(0x16181b));
        let shell = Rect::new(1.0, 1.0, WIDTH - 2.0, HEIGHT - 2.0);
        canvas.fill_rect_gradient(shell, Color::rgb(0x303236), Color::rgb(0x17191c), 11.0);
        canvas.stroke_rrect(shell, 11.0, 1.0, BORDER);
        let header = Rect::new(4.0, 4.0, WIDTH - 8.0, 49.0);
        canvas.fill_rect_gradient(header, Color::rgb(0x393b40), Color::rgb(0x23262a), 7.0);
        canvas.line(5.0, 54.0, WIDTH - 5.0, 54.0, 1.0, RECESS);
        let brand = Font::new(26).bold();
        canvas.text(brand, 20.0, 16.0, ACCENT, "ML");
        let brand_width = canvas.text_width(brand, "ML");
        let title = match self.channel {
            Channel::Vocal => "VOCALS",
            Channel::Guitar => "GUITARS",
            Channel::Drum => "DRUM MIX",
        };
        canvas.text(brand, 28.0 + brand_width, 16.0, TEXT, title);

        let mut ui = Controls {
            canvas,
            model,
            state,
            panel: self,
            hits: Vec::new(),
            plots: os_plugkit::visibility::stock_signal_visuals(),
        };
        let second = self.comparison.lock().unwrap().second;
        ui.button(A, "A", !second);
        ui.button(B, "B", second);
        ui.button(
            COPY,
            if second { "Copy B to A" } else { "Copy A to B" },
            false,
        );

        let drum = self.channel == Channel::Drum;
        let vocal = self.channel == Channel::Vocal;
        let cowbell = drum && ui.plain(16) == 5;
        let advanced = !drum && os_plugkit::visibility::stock_dsp_controls();
        if !vocal {
            let columns = if drum { 6 } else { 4 };
            ui.choices(
                16,
                Rect::new(EDGE, 62.0, if drum { 492.0 } else { 355.0 }, 23.0),
                columns,
            );
            ui.toggle(
                17,
                Rect::new(WIDTH - 134.0, 62.0, 122.0, 23.0),
                if drum {
                    "Invert polarity"
                } else {
                    "Re-amplify"
                },
            );
        }

        let mut stages = Vec::with_capacity(6);
        if advanced {
            stages.push(Stage::Cleanup);
        }
        if drum && !cowbell {
            stages.push(Stage::Gate);
        }
        stages.extend([Stage::Tone, Stage::Compressor, Stage::Reverb]);
        if !drum || cowbell {
            stages.push(Stage::Delay);
        }
        if !drum {
            stages.push(Stage::Doubler);
        }

        let [input, output] = endpoints(self.channel);
        let total: f32 = stages.iter().map(|stage| stage.weight()).sum();
        let lane_width = (output.x - input.right() - GAP * (stages.len() + 1) as f32) / total;
        let rail = input.y - 10.0;
        ui.canvas.line(
            input.cx(),
            rail,
            output.cx(),
            rail,
            1.0,
            ACCENT.with_alpha(95),
        );
        let mut x = input.right() + GAP;
        for stage in stages {
            let width = stage.weight() * lane_width;
            let r = Rect::new(x, input.y, width, input.h);
            ui.canvas.fill_circle(r.cx(), rail, 2.0, ACCENT);
            ui.draw_stage(stage, r);
            x += width + GAP;
        }
        for r in [input, output] {
            ui.canvas.fill_circle(r.cx(), rail, 2.6, ACCENT);
        }
        ui.endpoint(input, true);
        ui.endpoint(output, false);
        ui.canvas.text_clip(
            Font::new(10),
            EDGE + 2.0,
            FOOT + 6.0,
            WIDTH - 2.0 * EDGE,
            MUTED,
            hint,
        );
        Some(ui.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}

    fn click(&self, x: f32, y: f32, context: Option<&Arc<dyn GuiContext>>) -> bool {
        for (i, r) in endpoints(self.channel).into_iter().enumerate() {
            if meter_area(r).contains(x, y) {
                self.meters.clipped.fetch_and(!(3 << (i * 2)), Relaxed);
                return true;
            }
        }
        if COPY.contains(x, y) {
            self.comparison.lock().unwrap().other = Some(settings(&self.params));
            return true;
        }
        let second = B.contains(x, y);
        if !second && !A.contains(x, y) {
            return false;
        }
        let mut comparison = self.comparison.lock().unwrap();
        if second == comparison.second {
            return true;
        }
        comparison.second = second;
        if let Some(other) = comparison.other.replace(settings(&self.params)) {
            let mut vals = Vals::new(
                self.params.as_ref(),
                self.params.live.clone(),
                context.cloned(),
            );
            for (setting, value) in self.params.spec.settings.iter().zip(other) {
                vals.edit_plain(setting.id, value as f32);
            }
        }
        true
    }
}
