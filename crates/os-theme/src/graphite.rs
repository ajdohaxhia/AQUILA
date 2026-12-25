// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

/// Map authored editor artwork into the same neutral tonal range as the host.
/// Neutral shadows, panel midtones and white lettering retain their ordering.
/// Saturated meter bands, warnings and analyzer traces retain their hue.
pub fn pixel([r, g, b, _]: [u8; 4], ink: crate::Color, panel: crate::Color) -> [u8; 3] {
    let [red, green, blue] = [r, g, b].map(u32::from);
    let luma = (54 * red + 183 * green + 19 * blue) >> 8;
    let gray = 21 + (luma * 7 / 8) + luma.min(255 - luma).min(42) / 3;
    let chroma = u32::from(r.max(g).max(b) - r.min(g).min(b));
    let saturation = chroma.saturating_sub(24).min(112);
    // The stock control painters use azure for selected tabs, values and knob arcs.
    // Keep cyan traces, deep blue bands and red overload indicators distinct.
    let azure = blue > green && green > red
        && (green - red) * 100 >= (blue - red) * 34
        && (green - red) * 100 <= (blue - red) * 78;
    let amber = red > green && green > blue && green - blue > (red - green) / 2;
    let color = if azure || amber {
        let level = red.max(blue);
        [ink.r, ink.g, ink.b].map(|channel| level * u32::from(channel) / 255)
    } else { [red, green, blue] };
    if panel == crate::Color::rgb(0x494949) {
        return color.map(|v| ((gray * (112 - saturation) + v * saturation) / 112) as u8);
    }
    let face = [panel.r, panel.g, panel.b];
    // Taper the panel tint to zero at white and black so glyph coverage stays monotonic.
    std::array::from_fn(|i| {
        let weight = gray.min(255 - gray).min(73) as i32;
        let tinted = (gray as i32 + (i32::from(face[i]) - 73) * weight / 73).clamp(0,255) as u32;
        ((tinted * (112 - saturation) + color[i] * saturation) / 112) as u8
    })
}

/// Repaint the stock vector controls before tessellation. Each editor supplies its primary
/// accent so kit categories and multi-band analyzer traces can retain their own colors.
#[cfg(feature = "egui")]
pub fn install_editor(ctx: &egui::Context, accent: egui::Color32) {
    #[cfg(windows)]
    crate::editor_preview::install(ctx);
    use egui::{Color32, CornerRadius, Shape};
    use crate::stock_materials::{StockMaterials, ShadowGrade};
    type Neon = (crate::design::StockEditorLook, Option<ShadowGrade>);
    fn neon_color((look, grade): Neon, rgba: [u8; 4]) -> [u8; 3] {
        let p = StockMaterials::with_look(look, |m| m.pixel(rgba, false));
        let [r, g, b, _] = grade.map_or(p, |g| g.apply(p));
        [r, g, b]
    }
    fn style_shape(shape: &mut Shape, accent: Color32, selection: egui::style::Selection, palette: &crate::Palette, neon: Option<Neon>) {
        if let Shape::Text(text) = shape {
            // An ink override leaves the font atlas, glyph metrics and cached galley mesh intact.
            // Keep mixed-color text (for example status and note names) authored.
            if !palette.style.ml_smooth && !palette.style.ml_clear && !palette.style.fl_aero && neon.is_none() { return; }
            let sections = &text.galley.job.sections;
            let source = if let Some(color) = text.override_text_color { color }
                else if let Some(first) = sections.first().filter(|first|
                    sections.iter().all(|s| s.format.color == first.format.color)) {
                    if first.format.color == Color32::PLACEHOLDER { text.fallback_color } else { first.format.color }
                } else { return };
            let [r,g,b,a] = source.to_srgba_unmultiplied();
            if a != 0 && source != Color32::PLACEHOLDER {
                let rgb = if palette.style.fl_aero {
                    // Blue-grey captions in Drums and other originally dark
                    // editors need dark ink on the pale glass. Retain the hue
                    // of coloured status labels while reducing their luminance.
                    let authored = crate::Color { r, g, b, a };
                    let c = if source == selection.stroke.color {
                        crate::fl_aero::INK
                    } else if r.max(g).max(b) - r.min(g).min(b) < 55 {
                        if (80..=180).contains(&r) { crate::Color::rgb(0x174269) }
                        else { crate::fl_aero::INK }
                    } else if 54 * r as u32 + 183 * g as u32 + 19 * b as u32 > 95 * 256 {
                        authored.mix(crate::fl_aero::INK, 0.69)
                    } else { authored };
                    [c.r, c.g, c.b]
                } else if r.abs_diff(accent.r()).max(g.abs_diff(accent.g())).max(b.abs_diff(accent.b())) <= 6 {
                    [palette.knob_ring.r, palette.knob_ring.g, palette.knob_ring.b]
                } else if let Some(look) = neon { neon_color(look, [r,g,b,a]) }
                else if palette.style.ml_clear { crate::ml_clear::editor_pixel([r,g,b,a]) }
                else { crate::ml_smooth::editor_pixel([r,g,b,a]) };
                text.override_text_color = Some(Color32::from_rgba_unmultiplied(rgb[0],rgb[1],rgb[2],a));
            }
            return;
        }
        if let Shape::Vec(shapes) = shape {
            for s in shapes { style_shape(s, accent, selection, palette, neon); }
            return;
        }
        if let Shape::Rect(r) = shape {
            if palette.style.fl_aero {
                // Selected labels inherit dark Aero ink. Replace only the authored
                // selection face, leaving image tints and signal colours alone.
                if r.brush.is_none() && r.fill == selection.bg_fill && r.fill.a() == 255 {
                    r.fill = Color32::from_rgb(157, 238, 58);
                }
                // Preserve image tints, circular pads and capsules. Only the
                // authored control surface receives a glass rim.
                let side = r.rect.width().min(r.rect.height());
                if side >= 10. && r.fill.a() >= 230 && r.brush.is_none() {
                    if (r.corner_radius.nw as f32 + 1.) * 2. < side {
                        r.corner_radius = CornerRadius::same(if side >= 32. { 6 } else { 4 });
                    }
                    if r.stroke.width == 0. {
                        r.stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(63, 135, 174));
                    }
                }
            } else if !palette.style.ml_smooth && neon.is_none() {
                r.corner_radius = CornerRadius::ZERO;
            } else if r.corner_radius.nw as f32 + 1.0 < r.rect.width().min(r.rect.height()) * 0.5 {
                // Keep circular controls and capsules; give pane and button corners the host radius.
                r.corner_radius = r.corner_radius.at_most(4);
            }
        }
        let aero = palette.style.fl_aero;
        let (ink, panel, smooth, clear) = (palette.accent, palette.toolbar, palette.style.ml_smooth, palette.style.ml_clear);
        egui::epaint::shape_transform::adjust_colors(shape, move |color| {
            if *color == Color32::PLACEHOLDER || color.a() == 0 || *color == Color32::WHITE { return; }
            let [r,g,b,a] = color.to_srgba_unmultiplied();
            let rgb = if r.abs_diff(accent.r()).max(g.abs_diff(accent.g())).max(b.abs_diff(accent.b())) <= 6 {
                [ink.r, ink.g, ink.b]
            } else if let Some(look) = neon { neon_color(look, [r,g,b,a]) }
            else if aero {
                let c = crate::fl_aero::editor_paint(crate::Color { r, g, b, a });
                [c.r, c.g, c.b]
            }
            else if clear { crate::ml_clear::editor_pixel([r,g,b,a]) }
            else if smooth { crate::ml_smooth::editor_pixel([r,g,b,a]) }
            else { pixel([r,g,b,a], ink, panel) };
            *color = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a);
        });
        if aero && let Shape::Rect(r) = shape {
            let rect = r.rect;
            let inset = f32::from(r.corner_radius.nw).max(3.);
            if r.brush.is_none() && r.fill.a() >= 230 && rect.width() >= 22. && rect.height() >= 13.
                && rect.width() > inset * 2. + 4. && r.fill.b() >= 140 {
                let y = rect.top() + 1.5;
                let highlight = Shape::line_segment(
                    [egui::pos2(rect.left() + inset, y), egui::pos2(rect.right() - inset, y)],
                    egui::Stroke::new(1.0_f32, Color32::from_white_alpha(192)));
                *shape = Shape::Vec(vec![Shape::Rect(r.clone()), highlight]);
            }
        }
    }
    ctx.on_end_pass("ML Studio stock editor appearance", std::sync::Arc::new(move |ctx| {
        let palette = crate::current();
        let changed = ctx.data_mut(|d| {
            let previous = d.get_temp_mut_or_default::<Option<std::sync::Arc<crate::Palette>>>(
                egui::Id::new("ML Studio editor palette"));
            if previous.as_ref().is_some_and(|p| std::sync::Arc::ptr_eq(p, &palette)) { return false; }
            *previous = Some(palette.clone());
            true
        });
        if changed { ctx.request_repaint(); }
        let theme = palette.stock_editor_theme();
        if theme == crate::StockEditorTheme::Original { return; }
        let neon = match theme {
            crate::StockEditorTheme::Neon(look) => Some((look, ShadowGrade::new(look.background))),
            _ => None,
        };
        let selection = ctx.style().visuals.selection;
        let layers = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
        ctx.graphics_mut(|g| {
            for layer in layers {
                if let Some(list) = g.get_mut(layer) {
                    for i in 0..list.next_idx().0 {
                        list.mutate_shape(egui::layers::ShapeIdx(i), |s| style_shape(&mut s.shape, accent, selection, &palette, neon));
                    }
                }
            }
        });
    }));
}

#[cfg(all(test, feature = "egui"))]
mod tests {
    use egui::{Color32, Context, CornerRadius, LayerId, Rect, Shape, pos2, vec2};

    #[test]
    fn smooth_vector_controls_switch_in_place_and_preserve_round_controls() {
        let before = crate::current();
        let ctx = Context::default();
        let accent = Color32::from_rgb(225, 160, 80);
        super::install_editor(&ctx, accent);
        let sample = || {
            let frame = ctx.run(Default::default(), |ctx| {
                let p = ctx.layer_painter(LayerId::background());
                p.rect_filled(Rect::from_min_size(pos2(0.,0.), vec2(100.,40.)), 8, accent);
                p.rect_filled(Rect::from_min_size(pos2(0.,50.), vec2(24.,24.)), 12, Color32::GRAY);
                p.text(pos2(32.,50.), egui::Align2::LEFT_TOP, "Gain", egui::FontId::default(), accent);
            });
            if crate::stock_editor_theme() == crate::StockEditorTheme::Smooth {
                assert!(frame.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                    if t.override_text_color == Some(Color32::from_rgb(98,178,239)))));
            }
            frame.shapes.into_iter().filter_map(|s| if let Shape::Rect(r) = s.shape {
                Some((r.fill, r.corner_radius))
            } else { None }).collect::<Vec<_>>()
        };
        crate::set_current(crate::ml_smooth::palette());
        let smooth = sample();
        assert_eq!(smooth[0], (Color32::from_rgb(57,119,207), CornerRadius::same(4)));
        assert_eq!(smooth[1].1, CornerRadius::same(12));
        crate::set_current(crate::ml_smooth::with_stock_editors(false));
        assert_eq!(sample()[0], (accent, CornerRadius::same(8)));
        let mut neon = crate::design::neon_3036().clone();
        neon.style.stock_editor = Some(crate::design::StockEditorLook {
            inks: crate::design::NEON_INKS, glow: 50, spread: 50, background: Default::default(),
        });
        crate::set_current(&neon);
        let lit = sample();
        let ink = neon.accent;
        assert_eq!(lit[0], (Color32::from_rgb(ink.r, ink.g, ink.b), CornerRadius::same(4)));
        assert_eq!(lit[1].1, CornerRadius::same(12));
        assert_ne!(lit[1].0, smooth[1].0);
        neon.style.stock_editor = None;
        crate::set_current(&neon);
        assert_eq!(sample()[0], (accent, CornerRadius::same(8)));
        crate::set_current(&before);
    }
}
