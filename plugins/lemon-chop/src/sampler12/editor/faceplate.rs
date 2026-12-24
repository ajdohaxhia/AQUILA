// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;

#[derive(Clone, Copy)]
pub(super) struct Surface {
    pub(crate) engine: Engine,
    flat: bool,
    texture: TextureId,
    hardware: TextureId,
    bezel: TextureId,
}

impl Surface {
    pub fn new(engine: Engine, texture: TextureId, hardware: TextureId, bezel: TextureId) -> Self {
        Self {
            engine,
            flat: false,
            texture,
            hardware,
            bezel,
        }
    }

    pub fn graphite(engine: Engine) -> Self {
        Self { engine, flat: true, texture: TextureId::default(), hardware: TextureId::default(), bezel: TextureId::default() }
    }

    pub fn load(ctx: &egui::Context, engine: Engine) -> TextureHandle {
        let bytes: &[u8] = match engine {
            Engine::Sp1200 => include_bytes!("sp1200-chassis.png"),
            Engine::S950 => include_bytes!("s950-chassis.png"),
        };
        Self::load_texture(ctx, engine.name(), bytes)
    }

    pub fn load_hardware(ctx: &Context) -> TextureHandle {
        Self::load_texture(
            ctx,
            "ML 12 Bit controls",
            include_bytes!("hardware-controls.png"),
        )
    }

    pub fn load_bezel(ctx: &Context) -> TextureHandle {
        Self::load_texture(
            ctx,
            "ML 12 Bit display frame",
            include_bytes!("display-bezel.png"),
        )
    }

    fn load_texture(ctx: &Context, name: &str, bytes: &[u8]) -> TextureHandle {
        let atlas = tiny_skia::Pixmap::decode_png(bytes).expect("checked-in faceplate texture");
        let size = [atlas.width() as usize, atlas.height() as usize];
        ctx.load_texture(
            name,
            ColorImage::from_rgba_premultiplied(size, atlas.data()),
            TextureOptions::LINEAR,
        )
    }

    pub fn accent(self) -> Color32 {
        if self.flat {
            let ink = os_theme::design::lemon::MAIN;
            return Color32::from_rgb(ink.r, ink.g, ink.b);
        }
        match self.engine {
            Engine::Sp1200 => Color32::from_rgb(158, 179, 155),
            Engine::S950 => Color32::from_rgb(193, 159, 124),
        }
    }

    pub fn display(self) -> Color32 {
        if self.flat {
            let ink = os_theme::design::lemon::MAIN;
            return Color32::from_rgb(ink.r, ink.g, ink.b);
        }
        match self.engine {
            Engine::Sp1200 => Color32::from_rgb(178, 232, 180),
            Engine::S950 => Color32::from_rgb(247, 203, 144),
        }
    }

    fn hardware_uv(slot: u8) -> Rect {
        let min = pos2(f32::from(slot % 2) * 0.5, f32::from(slot / 2) * 0.5);
        Rect::from_min_max(
            min + Vec2::splat(3.0 / 768.0),
            min + Vec2::splat(381.0 / 768.0),
        )
    }

    fn hardware(self, painter: &Painter, rect: Rect, slot: u8, tint: Color32) {
        painter.image(self.hardware, rect, Self::hardware_uv(slot), tint);
    }

    fn button(self, painter: &Painter, rect: Rect, tint: Color32) {
        let uv = Self::hardware_uv(1);
        let cap = (rect.height() * 0.41).min(rect.width() * 0.33);
        let xs = [
            rect.left(),
            rect.left() + cap,
            rect.right() - cap,
            rect.right(),
        ];
        let us = [
            uv.left(),
            uv.left() + uv.width() * 0.13,
            uv.right() - uv.width() * 0.13,
            uv.right(),
        ];
        for i in 0..3 {
            painter.image(
                self.hardware,
                Rect::from_min_max(pos2(xs[i], rect.top()), pos2(xs[i + 1], rect.bottom())),
                Rect::from_min_max(pos2(us[i], uv.top()), pos2(us[i + 1], uv.bottom())),
                tint,
            );
        }
    }

    pub(super) fn fader(self, painter: &Painter, rect: Rect, vertical: bool) {
        if self.flat {
            painter.rect_filled(rect, 0., Color32::from_gray(170));
            let (a,b) = if vertical { (rect.left_center(),rect.right_center()) } else { (rect.center_top(),rect.center_bottom()) };
            painter.line_segment([a,b],Stroke::new(1.,Color32::from_gray(40)));
            return;
        }
        if vertical {
            self.hardware(painter, rect, 3, Color32::WHITE);
        } else {
            // The small horizontal sliders use upright narrow caps, with the same material as the faders.
            let uv = Self::hardware_uv(3);
            painter.image(
                self.hardware,
                rect,
                Rect::from_center_size(uv.center(), vec2(0.14, uv.height())),
                Color32::WHITE,
            );
        }
    }
}

impl Face {
    pub(super) fn chassis(self, ui: &Ui) {
        if self.surface.flat {
            ui.painter().rect_filled(self.rect([0.,0.,WIDTH as f32,HEIGHT as f32]), 0., Color32::from_gray(47));
            return;
        }
        ui.painter().image(
            self.surface.texture,
            self.rect([0.0, 0.0, WIDTH as f32, HEIGHT as f32]),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    pub(super) fn display_frame(self, ui: &Ui, [x, y, w, h]: [f32; 4], fill: Color32) {
        let painter = ui.painter();
        painter.rect_filled(self.rect([x, y, w, h]), 4.0 * self.scale, fill);
        if self.surface.flat {
            painter.rect_stroke(self.rect([x,y,w,h]),0.,Stroke::new(self.scale,Color32::from_gray(25)),StrokeKind::Inside);
            return;
        }
        painter.image(
            self.surface.bezel,
            self.rect([x - 7.0, y - 7.0, w + 14.0, h + 14.0]),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    pub(super) fn shade(self, painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
        let mut mesh = Mesh::default();
        for (pos, color) in [
            (rect.left_top(), top),
            (rect.right_top(), top),
            (rect.right_bottom(), bottom),
            (rect.left_bottom(), bottom),
        ] {
            mesh.colored_vertex(pos, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
    }

    fn contact_shadow(self, painter: &Painter, rect: Rect, radius: f32) {
        for extension in [2.25, 1.25, 0.45] {
            painter.rect_filled(
                rect.translate(vec2(0.7, 1.8) * self.scale)
                    .expand(extension * self.scale),
                (radius + extension) * self.scale,
                Color32::from_black_alpha(42),
            );
        }
    }

    pub(super) fn keycap(
        self,
        ui: &Ui,
        [x, y, w, h]: [f32; 4],
        selected: bool,
        hovered: bool,
        down: bool,
    ) {
        let paint = ui.painter();
        let sink = if down { 0.8 } else { 0.0 };
        let front = self.rect([x, y + sink, w, h - sink]);
        if self.surface.flat {
            paint.rect_filled(front, 0., Color32::from_gray(if down { 54 } else if hovered { 92 } else { 72 }));
            if selected { paint.rect_filled(Rect::from_min_size(front.min,vec2(2.*self.scale,front.height())),0.,self.surface.accent()); }
            return;
        }
        self.contact_shadow(paint, front, 2.8);
        self.surface.button(
            paint,
            front,
            if hovered {
                Color32::WHITE
            } else {
                Color32::from_gray(234)
            },
        );
        if selected {
            self.lamp(ui, x + 5.0, y + h * 0.5, 1.65, true, self.surface.display());
        }
    }

    pub(super) fn pad_cap(
        self,
        ui: &Ui,
        x: f32,
        selected: bool,
        active: bool,
        down: bool,
        variant: usize,
    ) {
        let paint = ui.painter();
        let sink = if down { 1.4 } else { 0.0 };
        let face = self.rect([x, 461.0 + sink, PAD_SIZE, 57.0 - sink]);
        if self.surface.flat {
            paint.rect_filled(face, 0., if active || down { self.surface.accent() } else { Color32::from_gray(if selected { 105 } else { 72 }) });
            return;
        }
        self.contact_shadow(paint, face, 4.8);
        let brightness = if active || selected {
            255
        } else {
            247 + (variant * 5 % 8) as u8
        };
        let tint = match self.surface.engine {
            Engine::Sp1200 => Color32::from_rgb(brightness - 12, brightness - 5, brightness),
            Engine::S950 => Color32::from_gray(brightness),
        };
        self.surface.hardware(paint, face, 2, tint);
    }

    pub(super) fn knob_cap(self, ui: &Ui, center: Pos2, radius: f32, angle: f32) {
        let paint = ui.painter();
        if matches!(os_theme::stock_editor_theme(), os_theme::StockEditorTheme::FlAero) {
            os_theme::fl_aero::dial_cap(paint, center, radius, Vec2::angled(angle));
            return;
        }
        let cap = Rect::from_center_size(
            center + vec2(0.3, 0.3) * self.scale,
            Vec2::splat(radius * 2.08),
        );
        if self.surface.flat {
            paint.circle_filled(center, radius, Color32::from_gray(73));
            paint.circle_stroke(center, radius, Stroke::new(self.scale, Color32::from_gray(20)));
        } else {
            self.contact_shadow(paint, cap.shrink(1.5 * self.scale), radius / self.scale);
            self.surface.hardware(paint, cap, 0, Color32::WHITE);
        }
        let mark = Vec2::angled(angle) * radius;
        paint.line_segment(
            [center + mark * 0.46, center + mark * 0.72],
            Stroke::new(1.7 * self.scale, Color32::from_rgb(237, 216, 172)),
        );
    }

    pub(super) fn lamp(self, ui: &Ui, x: f32, y: f32, r: f32, on: bool, hue: Color32) {
        let paint = ui.painter();
        let p = self.pos(x, y);
        let r = r * self.scale;
        paint.circle_filled(p + vec2(0.0, 0.4) * self.scale, r + self.scale, NEAR_BLACK);
        if on {
            paint.circle_filled(p, r * 2.3, hue.gamma_multiply(0.16));
        }
        paint.circle_filled(p, r, if on { hue } else { hue.gamma_multiply(0.28) });
        paint.circle_filled(
            p - vec2(0.25, 0.4) * r,
            r * 0.27,
            Color32::from_white_alpha(if on { 205 } else { 48 }),
        );
    }
}
