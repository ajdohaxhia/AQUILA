// Copyright (C) 2026 swtdr34mz
// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: MPL-2.0
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// Panel layout adapted from SOLARIUM-23A by swtdr34mz (2026).
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use egui::{
    Align2, Color32 as Color, CursorIcon, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, vec2,
};
use nih_plug::prelude::{Editor, ParamSetter};
use nih_plug_egui::{create_egui_editor, egui, resizable_window::ResizableWindow};

use crate::{
    DRONE_KEYS, NAME, Preview, engine,
    engine::Kind,
    params::{AmbientParams, index},
};

const DESIGN: (f32, f32) = (1560.0, 1000.0);
pub const WIDTH: u32 = 1248;
pub const HEIGHT: u32 = 800;
pub const MIN_SIZE: (u32, u32) = (780, 500);
const MIN: (f32, f32) = (MIN_SIZE.0 as f32, MIN_SIZE.1 as f32);

const CASE: Color = Color::from_rgb(25, 30, 36);
const PANEL: Color = Color::from_rgb(34, 41, 47);
const WELL: Color = Color::from_rgb(13, 20, 24);
const EDGE: Color = Color::from_rgb(96, 116, 117);
const INK: Color = Color::from_rgb(225, 233, 227);
const MUTED: Color = Color::from_rgb(158, 177, 175);
const TEAL: Color = Color::from_rgb(102, 202, 180);
const AMBER: Color = Color::from_rgb(243, 181, 85);
const CREAM: Color = Color::from_rgb(191, 199, 175);

const VOICES: [&str; 8] = ["d1", "d2", "d3", "va", "vb", "d4", "d5", "d6"];
const MIX_NAMES: [&str; 8] = ["D1", "D2", "D3", "VCO A", "VCO B", "D4", "D5", "D6"];
const CARTS: [&str; 8] = [
    "NEBULA", "ORBIT", "PULSAR", "COMET", "GRAVITY", "VOID", "AURORA", "DUST",
];
const NOTES: [&str; 12] = [
    "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
];

struct View {
    octave: i32,
    plate: usize,
    edit_plate: bool,
    playing_plate: Option<usize>,
    readout: Option<(usize, f32)>,
}
impl Default for View {
    fn default() -> Self {
        Self {
            octave: 3,
            plate: 0,
            edit_plate: false,
            playing_plate: None,
            readout: None,
        }
    }
}

pub fn editor(params: Arc<AmbientParams>, preview: Arc<Preview>) -> Option<Box<dyn Editor>> {
    let opening = preview.clone();
    create_egui_editor(
        params.editor.clone(),
        View::default(),
        move |ctx, view| {
            os_theme::graphite::install_editor(ctx, TEAL);
            opening.plate.store(0, Relaxed);
            opening.drones.store(0, Relaxed);
            view.playing_plate = None;
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = CASE;
            visuals.window_fill = PANEL;
            visuals.override_text_color = Some(INK);
            visuals.selection.bg_fill = Color::from_rgb(29, 85, 76);
            visuals.resize_corner_size = 18.0;
            ctx.set_visuals(visuals);
        },
        move |ctx, setter, view| draw(ctx, setter, view, &params, &preview),
    )
}

fn draw(
    ctx: &egui::Context,
    setter: &ParamSetter,
    view: &mut View,
    params: &AmbientParams,
    preview: &Preview,
) {
    ResizableWindow::new("ambient panel")
        .min_size(MIN)
        .show(ctx, &params.editor, |ui| {
            let area = ui.clip_rect();
            let scale = (area.width() / DESIGN.0).min(area.height() / DESIGN.1);
            let origin = area.center() - vec2(DESIGN.0, DESIGN.1) * (scale * 0.5);
            let mut face = Face {
                ui,
                params,
                setter,
                preview,
                origin,
                scale,
                edited: None,
            };

            face.background();
            face.classic(16., 64., 1, 0);
            face.classic(324., 64., 2, 1);
            face.effector(632., 64.);
            face.classic(936., 64., 4, 5);
            face.classic(1244., 64., 5, 6);
            face.chaos(16., 362., 3, 2);
            face.vco(324., 362., false);
            face.mixer(632., 362.);
            face.filter(632., 510.);
            face.vco(936., 362., true);
            face.chaos(1244., 362., 6, 7);
            face.lfo(16., 660., false);
            face.joystick(214., 660.);
            face.sequencer(492., 660.);
            face.orbit_panel(1136., 660.);
            face.lfo(1354., 660., true);
            let note = face.plates(16., 818., view);
            let drones = face.drone_keys(1064., 818.);
            face.tuning(1332., 818.);
            face.header(view);

            preview.drones.store(drones, Relaxed);
            preview.plate.store(
                if view.playing_plate.is_some() {
                    note
                } else {
                    0
                },
                Relaxed,
            );
        });
}

// SOLARIUM-23A's powder coat uses a height field of jittered bumps,
// lit from above and to the left. Repeat the tile in physical pixels.
fn coat(ctx: &egui::Context) -> egui::TextureHandle {
    let key = egui::Id::new("ML Ambient powder coat");
    if let Some(texture) = ctx.data(|data| data.get_temp(key)) {
        return texture;
    }
    const T: i32 = 256;
    let at = |x: i32, y: i32| (y.rem_euclid(T) * T + x.rem_euclid(T)) as usize;
    let mut seed = 7719u32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 8) as f32 / 16_777_216.
    };
    let mut height = vec![0.0_f32; (T * T) as usize];
    let count = 160;
    let cell = T as f32 / count as f32;
    for j in 0..count {
        for i in 0..count {
            let cx = (i as f32 + 0.2 + 0.6 * random()) * cell;
            let cy = (j as f32 + 0.2 + 0.6 * random()) * cell;
            let radius = cell * (0.42 + 0.18 * random());
            let amp = 0.7 + 0.5 * random();
            for y in (cy - radius * 1.8).floor() as i32..=(cy + radius * 1.8).ceil() as i32 {
                for x in (cx - radius * 1.8).floor() as i32..=(cx + radius * 1.8).ceil() as i32 {
                    let d = ((x as f32 - cx) / radius).powi(2) + ((y as f32 - cy) / radius).powi(2);
                    if d < 3.2 {
                        height[at(x, y)] += amp * (-d).exp();
                    }
                }
            }
        }
    }
    let mut texture = egui::ColorImage::new([T as usize; 2], CASE);
    for y in 0..T {
        for x in 0..T {
            let nx = (height[at(x - 1, y)] - height[at(x + 1, y)]) * 0.9;
            let ny = (height[at(x, y - 1)] - height[at(x, y + 1)]) * 0.9;
            let norm = (nx * nx + ny * ny + 1.).sqrt();
            let level = (-0.43 * nx - 0.56 * ny + 0.71) / norm - 0.71 + (random() - 0.5) * 0.05;
            let blend = |base: u8, lit: u8| {
                let base = base as f32;
                let result = if level > 0. {
                    base + (lit as f32 - base) * (level * 0.22).min(0.11)
                } else {
                    base * (1. + (level * 0.82).max(-0.5))
                };
                result.round() as u8
            };
            texture.pixels[at(x, y)] = Color::from_rgb(
                blend(CASE.r(), 222),
                blend(CASE.g(), 233),
                blend(CASE.b(), 229),
            );
        }
    }
    let texture = ctx.load_texture(
        "ML Ambient powder coat",
        texture,
        egui::TextureOptions {
            wrap_mode: egui::TextureWrapMode::Repeat,
            ..egui::TextureOptions::LINEAR
        },
    );
    ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
    texture
}

fn popup(ui: &Ui, response: &Response, contents: impl FnOnce(&mut Ui)) {
    let id = response.id.with("menu");
    if response.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(id));
    }
    egui::popup::popup_below_widget(
        ui,
        id,
        response,
        egui::popup::PopupCloseBehavior::CloseOnClickOutside,
        contents,
    );
}

type Bounds = [f32; 4];

struct Face<'a, 'b> {
    ui: &'a mut Ui,
    params: &'a AmbientParams,
    setter: &'a ParamSetter<'b>,
    preview: &'a Preview,
    origin: Pos2,
    scale: f32,
    edited: Option<(usize, f32)>,
}

impl Face<'_, '_> {
    fn point(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn rect(&self, [x, y, w, h]: Bounds) -> Rect {
        Rect::from_min_size(self.point(x, y), vec2(w, h) * self.scale)
    }

    fn fill(&self, bounds: Bounds, radius: f32, color: Color) {
        self.ui
            .painter()
            .rect_filled(self.rect(bounds), radius * self.scale, color);
    }

    fn border(&self, bounds: Bounds, radius: f32, color: Color) {
        self.ui.painter().rect_stroke(
            self.rect(bounds),
            radius * self.scale,
            Stroke::new(self.scale, color),
            StrokeKind::Inside,
        );
    }

    fn text(&self, x: f32, y: f32, label: &str, size: f32, anchor: Align2, ink: Color, mono: bool) {
        let font = if mono {
            FontId::monospace(size * self.scale)
        } else {
            FontId::proportional(size * self.scale)
        };
        self.ui
            .painter()
            .text(self.point(x, y), anchor, label, font, ink);
    }

    fn label(&self, x: f32, y: f32, label: &str) {
        self.text(x, y, label, 11., Align2::CENTER_CENTER, INK, false);
    }

    fn line(&self, a: [f32; 2], b: [f32; 2], width: f32, color: Color) {
        self.ui.painter().line_segment(
            [self.point(a[0], a[1]), self.point(b[0], b[1])],
            Stroke::new(width * self.scale, color),
        );
    }

    fn divider(&self, x: f32, y: f32, width: f32) {
        self.line(
            [x + 8., y],
            [x + width - 8., y],
            1.,
            EDGE.gamma_multiply(0.55),
        );
    }

    fn dot(&self, x: f32, y: f32, radius: f32, ink: Color) {
        self.ui
            .painter()
            .circle_filled(self.point(x, y), radius * self.scale, ink);
    }

    fn section(&self, [x, y, w, h]: Bounds, title: &str) {
        if title == "TOUCH SENSITIVE CONTROLLER" {
            self.fill([x, y, w, h], 4., WELL);
        }
        self.border([x, y, w, h], 4., EDGE);
        let tab = (title.chars().count() as f32 * 7.6 + 20.).min(w);
        self.fill([x, y, tab, 18.], 3., CREAM);
        self.text(x + 8., y + 9., title, 12., Align2::LEFT_CENTER, WELL, true);
    }

    fn response(&self, id: impl std::hash::Hash, bounds: Bounds, sense: Sense) -> Response {
        self.ui
            .interact(self.rect(bounds), self.ui.id().with(id), sense)
    }

    fn button(&self, id: &str, bounds: Bounds, label: &str, on: bool, sense: Sense) -> Response {
        let response = self.response(id, bounds, sense);
        let ink = if on || response.is_pointer_button_down_on() {
            TEAL
        } else if response.hovered() {
            INK
        } else {
            MUTED
        };
        self.fill(bounds, 4., WELL);
        self.border(bounds, 4., ink.gamma_multiply(0.7));
        let [x, y, w, h] = bounds;
        self.text(
            x + 0.5 * w,
            y + 0.5 * h,
            label,
            13.,
            Align2::CENTER_CENTER,
            ink,
            true,
        );
        response
    }

    fn display(&self, bounds: Bounds, label: &str, ink: Color) {
        self.fill(bounds, 3., WELL);
        self.border(bounds, 3., EDGE.gamma_multiply(0.65));
        let [x, y, w, h] = bounds;
        let size = (w / (label.chars().count().max(1) as f32 * 0.62)).clamp(7.5, 13.);
        self.text(
            x + w * 0.5,
            y + h * 0.5,
            label,
            size,
            Align2::CENTER_CENTER,
            ink,
            true,
        );
    }

    fn background(&self) {
        self.fill([0., 0., DESIGN.0, DESIGN.1], 0., CASE);
        let rect = self.rect([0., 0., DESIGN.0, DESIGN.1]);
        if os_theme::stock_editor_theme() == os_theme::StockEditorTheme::FlAero {
            // The original opaque textured sheet would obscure the glass.
            self.ui.painter().rect_filled(rect, 5., Color::from_rgb(180, 226, 252));
        } else {
            let tile = coat(self.ui.ctx());
            let repeats = rect.size() * (self.ui.painter().pixels_per_point() / 256.);
            self.ui.painter().image(
                tile.id(),
                rect,
                Rect::from_min_size(Pos2::ZERO, repeats),
                Color::WHITE,
            );
        }
        for offset in 1..=3 {
            let k = offset as f32;
            let light = EDGE.gamma_multiply(0.46 / k);
            let shade = WELL.gamma_multiply(0.76 / k);
            self.line([k, k], [DESIGN.0 - k, k], 1., light);
            self.line([k, k], [k, DESIGN.1 - k], 1., light);
            self.line([k, DESIGN.1 - k], [DESIGN.0 - k, DESIGN.1 - k], 1., shade);
            self.line([DESIGN.0 - k, k], [DESIGN.0 - k, DESIGN.1 - k], 1., shade);
        }
        for x in [9., 780., 1551.] {
            for y in [10., 990.] {
                self.dot(x, y, 5.5, WELL);
                self.dot(x, y, 3.8, EDGE);
                self.line([x - 3., y + 1.5], [x + 3., y - 1.5], 1.3, WELL);
            }
        }
        self.text(
            24.,
            978.,
            "MICROTONAL DRONE MACHINE",
            10.,
            Align2::LEFT_CENTER,
            MUTED,
            true,
        );
        self.text(
            1538.,
            978.,
            "SOLARIUM-23A panel and DSP by swtdr34mz",
            10.,
            Align2::RIGHT_CENTER,
            MUTED,
            true,
        );
    }

    fn header(&mut self, view: &mut View) {
        self.text(24., 30., NAME, 33., Align2::LEFT_CENTER, INK, true);
        self.text(
            365.,
            30.,
            "DRONE  ·  AMBIENT",
            11.,
            Align2::LEFT_CENTER,
            TEAL,
            true,
        );
        let presets = engine::presets();
        let active = presets.iter().position(|(_, values)| {
            values
                .iter()
                .enumerate()
                .all(|(i, v)| (self.params.value(i) - v).abs() <= f32::EPSILON)
        });
        let mut selected = None;
        if self
            .button("prev", [522., 17., 27., 26.], "‹", false, Sense::click())
            .clicked()
        {
            selected = Some(active.map_or(presets.len() - 1, |i| {
                (i + presets.len() - 1) % presets.len()
            }));
        }
        if self
            .button("next", [872., 17., 27., 26.], "›", false, Sense::click())
            .clicked()
        {
            selected = Some(active.map_or(0, |i| (i + 1) % presets.len()));
        }
        let name = active.map_or_else(
            || "CUSTOM".to_owned(),
            |i| format!("{:02}  {}", i + 1, presets[i].0),
        );
        let button = self.button(
            "program",
            [558., 14., 304., 32.],
            &name,
            false,
            Sense::click(),
        );
        popup(self.ui, &button, |ui| {
            for (i, (name, _)) in presets.iter().enumerate() {
                if ui.selectable_label(active == Some(i), *name).clicked() {
                    selected = Some(i);
                    ui.memory_mut(|mem| mem.close_popup());
                }
            }
        });
        if let Some(i) = selected {
            for (index, &value) in presets[i].1.iter().enumerate() {
                if self.params.value(index) != value {
                    self.params.edit(self.setter, index, value);
                }
            }
        }
        if self
            .button(
                "silence",
                [909., 17., 77., 26.],
                "Silence",
                false,
                Sense::click(),
            )
            .on_hover_text("Release held tones and clear the effects")
            .clicked()
        {
            for (i, def) in engine::definitions().iter().enumerate() {
                if (def.id.ends_with("_hold")
                    || def.id.ends_with("_loop")
                    || DRONE_KEYS.contains(&def.id)
                    || def.id == "seq_run")
                    && self.params.value(i) != 0.
                {
                    self.params.edit(self.setter, i, 0.);
                }
            }
            view.playing_plate = None;
            view.edit_plate = false;
            self.preview.panic.store(true, Relaxed);
        }
        if let Some(value) = self.edited {
            view.readout = Some(value);
        }
        let readout = view
            .readout
            .map(|(i, value)| {
                format!(
                    "{}       {}",
                    engine::definitions()[i].name,
                    engine::value_text(i, value)
                )
            })
            .unwrap_or_default();
        self.display([1000., 14., 544., 32.], &readout, AMBER);
    }

    fn parameter(&self, id: &str) -> usize {
        let i = index(id);
        #[cfg(test)]
        self.ui.ctx().data_mut(|data| {
            data.get_temp_mut_or_default::<std::collections::BTreeSet<usize>>(egui::Id::new(
                "ambient controls",
            ))
            .insert(i);
        });
        i
    }

    fn knob(&mut self, id: &str, caption: &str, geometry: Bounds, diameter: f32, cap: Color) {
        let [x, y, w, h] = geometry;
        let i = self.parameter(id);
        let def = &engine::definitions()[i];
        let value = self.params.value(i);
        let choice = def.kind == Kind::Choice;
        let show_value =
            choice || id.ends_with("_wave") && (id.starts_with("va_") || id.starts_with("vb_"));
        let available = h - if show_value {
            26.
        } else if caption.is_empty() {
            0.
        } else {
            15.
        };
        let radius = (diameter * 0.38).min(available * 0.43);
        let cx = x + w * 0.5;
        let cy = y + available * 0.5;
        let response = self.response(("knob", id), geometry, Sense::click_and_drag());

        let angle = |t: f32| std::f32::consts::PI * (0.75 + 1.5 * t);
        let dial = |r: f32, a: f32| [cx + a.cos() * r, cy + a.sin() * r];
        for mark in 0..=10 {
            let at = angle(mark as f32 / 10.);
            let ink = if mark == 0 || mark == 5 || mark == 10 {
                MUTED
            } else {
                EDGE
            };
            self.line(dial(radius + 3., at), dial(radius + 6., at), 1., ink);
        }
        self.dot(cx, cy + 2.5, radius + 1.7, WELL);
        self.dot(cx, cy, radius + 0.8, EDGE);
        self.dot(cx, cy, radius, cap.gamma_multiply(0.72));
        let cap = if cap == EDGE { PANEL } else { cap };
        let mut finish = egui::Mesh::default();
        finish.colored_vertex(self.point(cx - 1., cy - 1.), cap);
        for facet in 0..=24 {
            let a = std::f32::consts::TAU * facet as f32 / 24.;
            let p = dial(radius * 0.86, a);
            let lighting = 0.67 + 0.31 * (a + 2.17).cos();
            finish.colored_vertex(self.point(p[0], p[1]), cap.gamma_multiply(lighting));
            if facet > 0 {
                finish.add_triangle(0, facet, facet + 1);
            }
        }
        self.ui.painter().add(egui::Shape::mesh(finish));
        self.line(
            dial(radius * 0.46, angle(value / def.max)),
            dial(radius * 0.86, angle(value / def.max)),
            2.,
            if cap == CREAM { WELL } else { INK },
        );
        if !caption.is_empty() {
            self.label(cx, y + h - 5.5, caption);
        }
        if show_value {
            self.display(
                [x + 4., y + h - 24., w - 8., 12.],
                &engine::value_text(i, value),
                AMBER,
            );
        }

        if choice {
            popup(self.ui, &response, |ui| {
                for (j, label) in def.choices.iter().enumerate() {
                    if ui.selectable_label(value as usize == j, *label).clicked() {
                        self.params.edit(self.setter, i, j as f32);
                        self.edited = Some((i, j as f32));
                        ui.memory_mut(|mem| mem.close_popup());
                    }
                }
            });
        } else {
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.params.begin(self.setter, i);
            }
            if response.dragged_by(egui::PointerButton::Primary) {
                let (dy, fine) = self
                    .ui
                    .input(|input| (input.pointer.delta().y, input.modifiers.shift));
                let next =
                    (value - os_plugkit::control_input::drag(dy) / (self.scale * if fine { 780. } else { 160. })).clamp(0., def.max);
                self.params.set(self.setter, i, next);
                self.edited = Some((i, next));
            }
            if response.drag_stopped_by(egui::PointerButton::Primary) {
                self.params.end(self.setter, i);
            }
        }
        if response.double_clicked() {
            self.params.edit(self.setter, i, def.default);
            self.edited = Some((i, def.default));
        }
        if response.hovered() {
            self.edited = self.edited.or(Some((i, value)));
        }
        response
            .on_hover_cursor(if choice {
                CursorIcon::PointingHand
            } else {
                CursorIcon::ResizeVertical
            })
            .on_hover_text(def.name);
    }

    fn toggle(&mut self, id: &str, label: &str, geometry: Bounds, button: bool) {
        let [x, y, w, h] = geometry;
        let i = self.parameter(id);
        let on = self.params.value(i) >= 0.5;
        let cx = x + w * 0.5;
        let cy = y + h * if label.is_empty() { 0.5 } else { 0.35 };
        let response = self.response(("switch", id), geometry, Sense::click());
        if button {
            self.dot(cx, cy, 10., EDGE);
            self.dot(cx, cy, 8.5, WELL);
            self.dot(cx, cy, 5., if on { TEAL } else { PANEL });
        } else {
            self.dot(cx, cy, 9.5, WELL);
            self.dot(cx, cy, 7.5, EDGE);
            let end = if on { cy - 9. } else { cy + 8. };
            self.line([cx, cy], [cx, end], 5., CREAM);
            self.dot(cx, end, 3.5, if on { TEAL } else { CREAM });
        }
        if !label.is_empty() {
            self.label(cx, y + h - 7., label);
        }
        if response.clicked() {
            let value = if on { 0. } else { 1. };
            self.params.edit(self.setter, i, value);
            self.edited = Some((i, value));
        }
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(engine::definitions()[i].name);
    }

    fn lamp(&self, x: f32, y: f32, radius: f32, value: f32, tint: Color) {
        self.dot(x, y, radius + 1.0, WELL);
        self.dot(
            x,
            y,
            radius,
            tint.gamma_multiply(0.22 + 0.78 * value.clamp(0., 1.)),
        );
    }

    fn voice_lamp(&self, x: f32, y: f32, r: f32, voice: usize) {
        self.lamp(
            x,
            y,
            r,
            f32::from_bits(self.preview.meters[voice].load(Relaxed)) * 1.6,
            AMBER,
        );
    }

    fn rings(&self, x: f32, y: f32, r: f32, offset: f32) {
        self.dot(x, y, r + 1.0, EDGE);
        self.dot(x, y, r, WELL);
        let phase = f32::from_bits(self.preview.orbit.load(Relaxed)) + offset;
        for i in 0..5 {
            let a = std::f32::consts::TAU * (phase + i as f32 / 5.);
            self.lamp(
                x + a.cos() * r * 0.68,
                y + a.sin() * r * 0.68,
                3.4,
                1.,
                AMBER,
            );
        }
    }

    fn classic(&mut self, x: f32, y: f32, d: usize, voice: usize) {
        self.section([x, y, 300., 290.], &format!("DRONE {d}"));
        let p = |suffix: &str| format!("d{d}_{suffix}");
        for (row, label) in [(42., "ON"), (83., "TUNE"), (128., "PAN")] {
            self.text(
                x + 9.,
                y + row,
                label,
                8.5,
                Align2::CENTER_CENTER,
                MUTED,
                true,
            );
        }
        for k in 1..=5 {
            let cx = x + 22. + (k - 1) as f32 * 40.;
            self.label(cx + 20., y + 26., &k.to_string());
            let on = p(&format!("on{k}"));
            self.toggle(&on, "", [cx, y + 34., 40., 24.], true);
            self.knob(&p(&format!("t{k}")), "", [cx, y + 60., 40., 44.], 34., EDGE);
            self.knob(
                &p(&format!("pan{k}")),
                "",
                [cx + 4., y + 106., 32., 36.],
                27.,
                CREAM,
            );
            self.lamp(
                x + 230. + (k - 1) as f32 * 13.,
                y + 33.,
                3.5,
                self.params.value(index(&on)),
                AMBER,
            );
        }
        self.knob(&p("volt"), "VOLT", [x + 222., y + 52., 72., 84.], 66., TEAL);
        self.label(x + 258., y + 141., "down  |  FM");
        self.divider(x, y + 150., 300.);
        self.knob(&p("att"), "ATT", [x + 14., y + 162., 62., 76.], 50., EDGE);
        self.knob(&p("rls"), "RLS", [x + 80., y + 162., 62., 76.], 50., EDGE);
        self.voice_lamp(x + 61., y + 258., 5., voice);
        self.label(x + 29., y + 258., "level");
        self.toggle(&p("hold"), "HOLD", [x + 92., y + 238., 40., 50.], false);
        for (j, (id, label)) in [("tone", "TONE"), ("drift", "DRIFT"), ("swirl", "SWIRL")]
            .into_iter()
            .enumerate()
        {
            self.knob(
                &p(id),
                label,
                [x + 152. + j as f32 * 47., y + 160., 48., 80.],
                38.,
                EDGE,
            );
        }
        self.rings(x + 260., y + 263., 19., 0.13 * d as f32);
    }

    fn chaos(&mut self, x: f32, y: f32, d: usize, voice: usize) {
        self.section([x, y, 300., 290.], &format!("DRONE {d}  CHAOS"));
        let p = |suffix: &str| format!("d{d}_{suffix}");
        for (id, label, a, b, w, h, size, cap) in [
            ("rate", "rate", 10., 26., 64., 80., 54., EDGE),
            ("moda", "FM amt", 106., 26., 64., 80., 54., EDGE),
            ("pitch", "PITCH", 172., 24., 82., 88., 68., TEAL),
            ("div", "divider", 92., 116., 64., 74., 48., EDGE),
            ("noise", "NOISE", 158., 116., 64., 74., 48., CREAM),
            ("sh", "S&H", 224., 116., 64., 74., 48., CREAM),
            ("att", "ATT", 14., 206., 62., 76., 50., EDGE),
            ("rls", "RLS", 80., 206., 62., 76., 50., EDGE),
        ] {
            self.knob(&p(id), label, [x + a, y + b, w, h], size, cap);
        }
        for (id, label, a, b, w, h) in [
            ("x10", "×10", 74., 34., 30., 52.),
            ("hi", "high", 256., 34., 34., 52.),
            ("fm", "FM", 14., 120., 34., 52.),
            ("am", "AM", 52., 120., 34., 52.),
            ("hold", "HOLD", 236., 214., 44., 60.),
        ] {
            self.toggle(&p(id), label, [x + a, y + b, w, h], false);
        }
        self.divider(x, y + 198., 300.);
        self.voice_lamp(x + 180., y + 238., 5., voice);
        self.label(x + 180., y + 258., "level");
    }

    fn vco(&mut self, x: f32, y: f32, b: bool) {
        self.section([x, y, 300., 290.], if b { "VCO B" } else { "VCO A" });
        let p = |suffix: &str| format!("{}_{suffix}", if b { "vb" } else { "va" });
        for (id, label, a, top, w, h, size, cap) in [
            ("wave", "waveform", 10., 24., 100., 116., 82., EDGE),
            ("oct", "octave", 116., 24., 72., 84., 50., EDGE),
            ("tune", "tune", 196., 24., 92., 84., 60., TEAL),
            ("pw", "PW", 118., 110., 58., 60., 40., CREAM),
        ] {
            self.knob(&p(id), label, [x + a, y + top, w, h], size, cap);
        }
        self.toggle(&p("sub"), "sub", [x + 182., y + 114., 34., 52.], false);
        if b {
            self.knob("vb_fm", "FM", [x + 220., y + 110., 58., 60.], 40., CREAM);
        } else {
            self.toggle("va_sync", "sync", [x + 224., y + 114., 34., 52.], false);
        }
        self.divider(x, y + 176., 300.);
        self.text(
            x + 10.,
            y + 190.,
            "EG / VCA",
            11.,
            Align2::LEFT_CENTER,
            MUTED,
            true,
        );
        self.toggle(&p("hold"), "hold", [x + 150., y + 178., 34., 44.], false);
        self.toggle(&p("loop"), "loop", [x + 192., y + 178., 34., 44.], false);
        self.voice_lamp(x + 257., y + 197., 5., if b { 4 } else { 3 });
        for (i, (id, label)) in [
            ("a", "attack"),
            ("d", "decay"),
            ("s", "sustain"),
            ("r", "release"),
        ]
        .into_iter()
        .enumerate()
        {
            self.knob(
                &p(id),
                label,
                [x + 8. + i as f32 * 72., y + 220., 70., 64.],
                44.,
                CREAM,
            );
        }
    }

    fn effector(&mut self, x: f32, y: f32) {
        self.section([x, y, 296., 290.], "DUAL EFFECTOR");
        let choices = &engine::definitions()[index("fxl")].choices;
        for (side, id, dx) in [("L", "fxl", 10.), ("R", "fxr", 150.)] {
            let i = self.parameter(id);
            let chosen = self.params.value(i) as usize;
            let bank = chosen / 3;
            let slot = self.button(
                id,
                [x + dx, y + 26., 136., 23.],
                CARTS[bank],
                true,
                Sense::click(),
            );
            popup(self.ui, &slot, |ui| {
                for (cart, label) in CARTS.iter().enumerate() {
                    ui.menu_button(*label, |ui| {
                        for program in cart * 3..cart * 3 + 3 {
                            if ui
                                .selectable_label(program == chosen, choices[program])
                                .clicked()
                            {
                                self.params.edit(self.setter, i, program as f32);
                                ui.memory_mut(|mem| mem.close_popup());
                            }
                        }
                    });
                }
            });
            self.display(
                [x + dx, y + 53., 82., 20.],
                &format!("{side} {}", choices[chosen]),
                AMBER,
            );
            for (k, label) in ["1", "2", "3"].iter().enumerate() {
                if self
                    .button(
                        &format!("{id}{k}"),
                        [x + dx + 85. + k as f32 * 17., y + 53., 16., 20.],
                        label,
                        chosen % 3 == k,
                        Sense::click(),
                    )
                    .clicked()
                {
                    self.params.edit(self.setter, i, (bank * 3 + k) as f32);
                }
            }
        }
        for (i, (id, label)) in [("fx_x", "X"), ("fx_y", "Y"), ("fx_z", "Z")]
            .into_iter()
            .enumerate()
        {
            let cx = x + 10. + i as f32 * 94.;
            self.knob(id, label, [cx, y + 96., 88., 90.], 72., AMBER);
            for (side, id, py) in [("L", "fxl", 191.), ("R", "fxr", 203.)] {
                let caption = engine::fx_label(self.params.value(index(id)) as i32, i as i32);
                self.text(
                    cx + 44.,
                    y + py,
                    &format!("{side} {caption}"),
                    9.,
                    Align2::CENTER_CENTER,
                    MUTED,
                    false,
                );
            }
        }
        self.divider(x, y + 214., 296.);
        self.knob("blend", "BLEND", [x + 40., y + 218., 70., 68.], 50., EDGE);
        self.knob(
            "volume",
            "MASTER",
            [x + 178., y + 216., 80., 70.],
            56.,
            AMBER,
        );
    }

    fn mixer(&mut self, x: f32, y: f32) {
        self.section([x, y, 296., 140.], "VOICE MIXER");
        self.text(
            x + 287.,
            y + 9.,
            "PAN / VOL",
            10.,
            Align2::RIGHT_CENTER,
            MUTED,
            true,
        );
        for (voice, (&id, &label)) in VOICES.iter().zip(&MIX_NAMES).enumerate() {
            let cx = x + 6. + voice as f32 * 35.;
            self.knob(&format!("{id}_pan"), "", [cx, y + 26., 35., 32.], 28., EDGE);
            self.voice_lamp(cx + 17.5, y + 65., 3.8, voice);
            self.text(
                cx + 17.5,
                y + 79.,
                label,
                9.,
                Align2::CENTER_CENTER,
                INK,
                true,
            );
            self.knob(&format!("{id}_vol"), "", [cx, y + 88., 35., 44.], 34., EDGE);
        }
    }

    fn filter(&mut self, x: f32, y: f32) {
        self.section([x, y, 296., 142.], "FILTER L  |  DIST  |  FILTER R");
        for (id, label, a, w, size) in [
            ("fl_freq", "freq", 4., 56., 46.),
            ("fl_res", "res", 56., 50., 40.),
            ("dist", "dist", 108., 40., 32.),
            ("gain", "gain", 148., 40., 32.),
            ("fr_res", "res", 190., 50., 40.),
            ("fr_freq", "freq", 236., 56., 46.),
        ] {
            self.knob(id, label, [x + a, y + 24., w, 66.], size, EDGE);
        }
        for (id, label, a) in [
            ("fl_mode", "BP", 14.),
            ("f_link", "link", 64.),
            ("fr_mode", "BP", 250.),
        ] {
            self.toggle(id, label, [x + a, y + 92., 34., 46.], false);
        }
        self.label(x + 148., y + 111., "LP / BP  12 dB");
    }

    fn lfo(&mut self, x: f32, y: f32, b: bool) {
        self.section([x, y, 190., 150.], if b { "LFO B" } else { "LFO A" });
        let p = |id: &str| format!("{}_{id}", if b { "lb" } else { "la" });
        for (id, label, a, top, w, h, size, cap) in [
            ("wave", "sqr – tri", 6., 22., 60., 66., 48., EDGE),
            ("rate", "rate", 66., 22., 60., 66., 48., EDGE),
            ("range", "range", 128., 22., 56., 72., 32., EDGE),
            ("dest", "dest", 6., 92., 84., 56., 26., EDGE),
            ("depth", "depth", 92., 90., 56., 58., 40., CREAM),
        ] {
            self.knob(&p(id), label, [x + a, y + top, w, h], size, cap);
        }
        let lfo = f32::from_bits(self.preview.lfos[usize::from(b)].load(Relaxed));
        self.lamp(x + 163., y + 119., 6., lfo, TEAL);
    }

    fn joystick(&mut self, x: f32, y: f32) {
        self.section([x, y, 270., 150.], "JOYSTICK");
        let area = [x + 8., y + 24., 150., 120.];
        let [left, top, w, h] = area;
        let rect = self.rect(area);
        self.fill(area, 5., WELL);
        self.border(area, 5., EDGE);
        self.line(
            [left + 9., top + h / 2.],
            [left + w - 9., top + h / 2.],
            1.,
            EDGE,
        );
        self.line(
            [left + w / 2., top + 9.],
            [left + w / 2., top + h - 9.],
            1.,
            EDGE,
        );
        let ids = [self.parameter("joy_x"), self.parameter("joy_y")];
        let response = self.response("joystick", area, Sense::click_and_drag());
        if response.drag_started_by(egui::PointerButton::Primary) {
            for id in ids {
                self.params.begin(self.setter, id);
            }
        }
        if let Some(point) = response
            .interact_pointer_pos()
            .filter(|_| response.clicked() || response.dragged_by(egui::PointerButton::Primary))
        {
            let positions = [
                ((point.x - rect.left()) / rect.width()).clamp(0., 1.),
                ((rect.bottom() - point.y) / rect.height()).clamp(0., 1.),
            ];
            for (id, v) in ids.into_iter().zip(positions) {
                if response.clicked() {
                    self.params.edit(self.setter, id, v);
                } else {
                    self.params.set(self.setter, id, v);
                }
            }
        }
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            for id in ids {
                self.params.end(self.setter, id);
            }
        }
        if response.double_clicked() {
            for id in ids {
                self.params.edit(self.setter, id, 0.5);
            }
        }
        let px = left + 10. + (w - 20.) * self.params.value(ids[0]);
        let py = top + 10. + (h - 20.) * (1. - self.params.value(ids[1]));
        self.dot(px, py, 12., EDGE);
        self.dot(px, py, 9., PANEL);
        self.dot(px, py, 4., TEAL);
        self.knob(
            "joy_xdest",
            "X dest",
            [x + 166., y + 22., 96., 60.],
            30.,
            CREAM,
        );
        self.knob(
            "joy_ydest",
            "Y dest",
            [x + 166., y + 86., 96., 60.],
            30.,
            CREAM,
        );
    }

    fn sequencer(&mut self, x: f32, y: f32) {
        self.section([x, y, 636., 150.], "5 STEP SEQ.  VOLTAGE");
        for step in 1..=5 {
            let cx = x + 6. + (step - 1) as f32 * 66.;
            self.knob(
                &format!("seq_s{step}"),
                &format!("step {step}"),
                [cx, y + 22., 60., 74.],
                52.,
                AMBER,
            );
            let gate = format!("seq_g{step}");
            self.toggle(&gate, "gate", [cx + 12., y + 98., 30., 48.], false);
            let active = self.params.value(index("seq_run")) >= 0.5
                && self.preview.step.load(Relaxed) == step - 1;
            self.lamp(cx + 49., y + 114., 4.5, if active { 1. } else { 0. }, AMBER);
        }
        let bx = x + 342.;
        self.toggle("seq_run", "run", [bx + 6., y + 28., 34., 54.], false);
        for (id, label, a, b, w, h, size, cap) in [
            ("seq_rate", "pulser", 44., 22., 66., 74., 54., EDGE),
            ("seq_stages", "stages", 116., 22., 64., 76., 34., EDGE),
            ("seq_clock", "clock", 184., 22., 72., 76., 34., EDGE),
            ("seq_dest", "dest", 4., 92., 92., 56., 26., EDGE),
            ("seq_depth", "depth", 116., 90., 64., 58., 40., CREAM),
        ] {
            self.knob(id, label, [bx + a, y + b, w, h], size, cap);
        }
    }

    fn orbit_panel(&mut self, x: f32, y: f32) {
        self.section([x, y, 210., 150.], "ORBIT");
        self.knob(
            "orbit_src",
            "source",
            [x + 6., y + 22., 88., 66.],
            32.,
            EDGE,
        );
        self.knob("orbit_rate", "rate", [x + 6., y + 90., 60., 58.], 40., EDGE);
        self.knob(
            "orbit_width",
            "width",
            [x + 66., y + 90., 60., 58.],
            40.,
            CREAM,
        );
        self.rings(x + 158., y + 71., 38., 0.);
        self.label(x + 157., y + 131., "the drones’ orbit");
    }

    fn drone_keys(&self, x: f32, y: f32) -> u8 {
        self.section([x, y, 260., 140.], "DRONE VOICES");
        let mut mask = 0;
        for (i, id) in DRONE_KEYS.iter().enumerate() {
            let cx = x + 14. + (i % 3) as f32 * 80.;
            let cy = y + 28. + (i / 3) as f32 * 56.;
            let hold = self.params.value(index(&format!("d{}_hold", i + 1))) >= 0.5;
            let key = self.button(id, [cx, cy, 71., 34.], "", hold, Sense::click_and_drag());
            let down =
                key.is_pointer_button_down_on() && self.ui.input(|i| i.pointer.primary_down());
            self.fill(
                [cx + 24., cy + 6., 24., 4.],
                2.,
                if down || hold { AMBER } else { EDGE },
            );
            self.label(cx + 35.5, cy + 45., &(i + 1).to_string());
            if down {
                mask |= 1 << i;
            }
            key.on_hover_text(engine::definitions()[self.parameter(id)].name);
        }
        mask
    }

    fn tuning(&mut self, x: f32, y: f32) {
        self.section([x, y, 212., 140.], "KEYS  /  TUNING");
        self.knob("glide", "glide", [x + 6., y + 22., 64., 78.], 50., EDGE);
        self.knob("bend", "bend", [x + 74., y + 22., 64., 82.], 36., EDGE);
        self.knob(
            "grid",
            "tune grid",
            [x + 140., y + 22., 66., 82.],
            36.,
            EDGE,
        );
        self.text(
            x + 106.,
            y + 122.,
            "free: microtonal  ·  semi: semitones",
            9.,
            Align2::CENTER_CENTER,
            MUTED,
            false,
        );
    }

    fn plates(&mut self, x: f32, y: f32, view: &mut View) -> u8 {
        self.section([x, y, 1040., 140.], "TOUCH SENSITIVE CONTROLLER");
        let area = [x + 54., y + 25., 780., 93.];
        let rect = self.rect(area);
        let response = self.response("plate field", area, Sense::click_and_drag());
        let down = self.ui.input(|i| i.pointer.primary_down());
        if (response.is_pointer_button_down_on() && down || response.clicked())
            && let Some(at) = response.interact_pointer_pos()
        {
            let i = (((at.x - rect.left()) / rect.width()) * 12.)
                .floor()
                .clamp(0., 11.) as usize;
            view.plate = i;
            view.playing_plate = Some(i);
        }
        if !down && !view.edit_plate {
            view.playing_plate = None;
        }
        if self
            .button(
                "plate octave down",
                [x + 14., y + 64., 26., 26.],
                "▼",
                false,
                Sense::click(),
            )
            .clicked()
        {
            view.octave = (view.octave - 1).max(0);
        }
        if self
            .button(
                "plate octave up",
                [x + 843., y + 64., 26., 26.],
                "▲",
                false,
                Sense::click(),
            )
            .clicked()
        {
            view.octave = (view.octave + 1).min(8);
        }
        self.label(x + 27., y + 105., &format!("C{}", view.octave));
        for (i, label) in NOTES.iter().enumerate() {
            let cx = x + 54. + i as f32 * 65.;
            let top = if [0, 2, 4, 5, 7, 9, 11].contains(&i) {
                y + 42.
            } else {
                y + 29.
            };
            let on = view.playing_plate == Some(i);
            let cap = if on {
                AMBER
            } else if view.edit_plate && view.plate == i {
                TEAL
            } else {
                CREAM
            };
            self.fill([cx + 6., top + 3., 48., 66.], 4., WELL);
            self.fill([cx + 6., top, 48., 63.], 3., cap.gamma_multiply(0.65));
            self.border([cx + 6., top, 48., 63.], 3., cap);
            for ridge in 0..9 {
                let py = top + 7. + ridge as f32 * 6.;
                self.line([cx + 10., py], [cx + 50., py], 1.2, WELL);
            }
            let tuning = self.parameter(&format!("plate_{}", i + 1));
            let amount = self.params.value(tuning);
            let note = if (amount - 0.5).abs() <= f32::EPSILON {
                format!("{label}{}", view.octave)
            } else {
                format!(
                    "{label}{} {}",
                    view.octave,
                    engine::value_text(tuning, amount)
                )
            };
            self.text(
                cx + 30.,
                y + 128.,
                &note,
                9.,
                Align2::CENTER_CENTER,
                INK,
                false,
            );
        }
        if self
            .button(
                "plate edit",
                [x + 883., y + 52., 36., 25.],
                "EDIT",
                view.edit_plate,
                Sense::click(),
            )
            .clicked()
        {
            view.edit_plate = !view.edit_plate;
            if !view.edit_plate {
                view.playing_plate = None;
            }
        }
        self.knob(
            &format!("plate_{}", view.plate + 1),
            "NOTE",
            [x + 944., y + 29., 80., 76.],
            55.,
            TEAL,
        );
        self.display(
            [x + 882., y + 117., 142., 15.],
            if view.edit_plate {
                "EDIT: TUNE A PLATE"
            } else {
                "PLAY TOUCH PLATES"
            },
            AMBER,
        );
        view.playing_plate
            .map_or(0, |i| ((view.octave + 1) * 12 + i as i32 + 1) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nih_plug::prelude::{GuiContext, ParamPtr, PluginApi, PluginState};

    struct Offscreen;
    impl GuiContext for Offscreen {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Clap
        }
        fn request_resize(&self) -> bool {
            true
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, _: f32) {}
        unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
        fn get_state(&self) -> PluginState {
            unreachable!()
        }
        fn set_state(&self, _: PluginState) {
            unreachable!()
        }
    }

    fn frame(
        ctx: &egui::Context,
        view: &mut View,
        params: &AmbientParams,
        preview: &Preview,
        size: (f32, f32),
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let setter = ParamSetter::new(&Offscreen);
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size.into())),
                events,
                ..Default::default()
            },
            |ctx| draw(ctx, &setter, view, params, preview),
        )
    }

    #[test]
    fn every_active_synth_parameter_has_a_panel_control_at_each_size() {
        for size in [MIN, (WIDTH as f32, HEIGHT as f32), DESIGN, (1500., 680.)] {
            let ctx = egui::Context::default();
            let params = AmbientParams::default();
            let preview = Preview::default();
            let output = frame(&ctx, &mut View::default(), &params, &preview, size, vec![]);
            assert!(output.shapes.len() > 1200);
            let seen = ctx
                .data(|data| {
                    data.get_temp::<std::collections::BTreeSet<usize>>(egui::Id::new(
                        "ambient controls",
                    ))
                })
                .unwrap();
            let missing: Vec<_> = engine::definitions()
                .iter()
                .enumerate()
                .filter(|(i, def)| !def.name.starts_with("(UNUSED)") && !seen.contains(i))
                .map(|(_, def)| def.id)
                .collect();
            assert!(
                missing.is_empty(),
                "{size:?}: missing panel controls {missing:?}"
            );
            assert_eq!(preview.plate.load(Relaxed), 0);
            assert_eq!(preview.drones.load(Relaxed), 0);
        }
    }

    #[test]
    fn resize_corner_requests_a_larger_editor_from_the_host() {
        let ctx = egui::Context::default();
        let params = Arc::new(AmbientParams::default());
        let preview = Arc::new(Preview::default());
        let plugin_editor = editor(params.clone(), preview.clone()).unwrap();
        let mut view = View::default();
        let size = (WIDTH as f32, HEIGHT as f32);
        let corner = egui::pos2(size.0 - 5., size.1 - 5.);
        let drag = corner + vec2(142., 94.);
        let pointer = |position, pressed| egui::Event::PointerButton {
            pos: position,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            &mut view,
            &params,
            &preview,
            size,
            vec![egui::Event::PointerMoved(corner)],
        );
        frame(
            &ctx,
            &mut view,
            &params,
            &preview,
            size,
            vec![pointer(corner, true)],
        );
        frame(
            &ctx,
            &mut view,
            &params,
            &preview,
            size,
            vec![egui::Event::PointerMoved(drag)],
        );
        let (width, height) = plugin_editor.size();
        assert!(
            width > WIDTH + 110 && height > HEIGHT + 65,
            "{width}x{height}"
        );
        frame(
            &ctx,
            &mut view,
            &params,
            &preview,
            size,
            vec![pointer(drag, false)],
        );
    }
}
