// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Tall FL Aero Full Mixer and Details mode. Share the standard mixer hit
//! targets, control bank, meter/fader balance and routing deck.
use super::*;

pub(crate) fn backdrop(ui: &mut Ui, rect: Rect) {
    ui.c.push_clip(rect);
    crate::wallpaper::aero(ui);
    ui.c.fill_rect_gradient(
        rect,
        Color::rgb(0x399fc9).with_alpha(120),
        Color::rgb(0x1d7d9d).with_alpha(139),
        0.,
    );
    ui.c.pop_clip();
}

pub(crate) fn strip(ui: &mut Ui, panel: Rect, tint: Option<Color>, selected: bool) {
    let base = if selected {
        Color::rgb(0x4fc9ff)
    } else {
        Color::rgb(0xa6dbea)
    };
    let face = tint.map_or(base, |color| base.mix(color, 0.28));
    glass::panel(ui.c, panel.inset(0.5), face.with_alpha(174), 7.);
    // The light at the foot of the strip continues underneath the cable deck.
    let bottom = Rect::new(
        panel.x + 2.,
        panel.bottom() - panel.h * 0.41,
        panel.w - 4.,
        panel.h * 0.41 - 2.,
    );
    ui.c.fill_rect_gradient(bottom, WHITE.with_alpha(0), ICE.with_alpha(176), 6.);
    if selected {
        let inset = panel.inset(2.);
        ui.c.stroke_rrect(inset, 6., 1.5, Color::rgb(0x0088e1));
    }
}

pub(crate) fn head(ui: &mut Ui, r: Rect, selected: bool, tint: Option<Color>) {
    let face = if selected {
        Color::rgb(0x42caff)
    } else {
        Color::rgb(0xccefff)
    };
    glass::glass(ui.c, r, tint.map_or(face, |c| face.mix(c, 0.37)), 6.);
}
pub(crate) fn insert(ui: &mut Ui, well: Rect, selected: bool) {
    glass::panel(
        ui.c,
        well,
        if selected {
            SKY.with_alpha(135)
        } else {
            ICE.with_alpha(114)
        },
        7.,
    );
}

pub(crate) fn processor(ui: &mut Ui, row: Rect) {
    if row.h < 28. {
        return;
    }
    let face = Rect::new(row.x + 1., row.y, row.w - 2., row.h - 1.);
    ui.c.fill_rect_gradient(
        face,
        WHITE.with_alpha(144),
        Color::rgb(0x71c8f2).with_alpha(116),
        5.,
    );
    ui.c.stroke_rrect(
        face.inset(0.5),
        5.,
        1.,
        Color::rgb(0x337daa).with_alpha(125),
    );
    ui.c.stroke_rrect(face.inset(1.5), 4., 1., WHITE.with_alpha(152));
}

pub(crate) fn rail(ui: &mut Ui, r: Rect) {
    let well = Rect::new(r.cx() - 3.5, r.y, 7., r.h);
    ui.c.fill_rrect(well.outset(1.), 4., WHITE.with_alpha(218));
    ui.c.fill_rect_gradient(well, Color::rgb(0x1b506a), Color::rgb(0x548fa9), 3.);
    ui.c.fill_rrect(
        Rect::new(well.cx() + 1., well.y + 2., 1.5, well.h - 4.),
        1.,
        WHITE.with_alpha(84),
    );
}

// Grow into the space above the control bank without dropping fixed value
// labels or moving the switch, pan, polarity, fader or routing controls.
pub(crate) fn extra_height(available: f32, vocal: bool) -> f32 {
    let keep = if vocal { 400. } else { 328. };
    ((available - keep) * 0.75).clamp(0., 50.)
}

pub(crate) fn meter(ui: &mut Ui, s: &State, n: u16, area: Rect, peak: bool, clipped: bool) {
    if !ui.c.visible(area.outset(4.)) || area.h < 4. {
        return;
    }
    let levels = s.mixer.meters.get(n as usize);
    let cfg = &s.mixer.meter_cfg;
    let floor = cfg.v[meters::k::FLOOR_DB];
    let well = Rect::new(area.cx() - 14., area.y, 28., area.h);
    let face = well.inset(if well.h >= 32. { 5. } else { 3. });
    let fraction = |db| {
        if peak {
            meters::frac(db, floor, false)
        } else {
            meters::vu_fraction(db)
        }
    };
    let y = |db| face.bottom() - face.h * fraction(db);
    glass::well(ui.c, well);
    let vu = levels.map_or([0.; 2], |m| m.vu);
    let db = if peak {
        levels.map_or([meters::SILENT; 2], |m| m.db)
    } else {
        vu.map(meters::vu_db)
    };
    if peak {
        let hold = levels.map_or([meters::SILENT; 2], |m| m.hold);
        ui.c.push_clip(face);
        for (i, lane) in lanes(face, ui.c.scale).into_iter().enumerate() {
            meter_bar(ui, lane.x, lane.w, lane.bottom(), db[i], hold[i], cfg, &y);
        }
        ui.c.pop_clip();
    } else {
        vu_leds(ui.c, face, vu, ui.t);
    }
    flat::meter_clip(ui, well.inset(2.), clipped);
    if area.h < 32. || area.w < 55. {
        return;
    }
    let ink = ui.t.text;
    // Calibrated ticks on the left. VU and peak use different transfer laws.
    let marks: &[i32] = if peak {
        &[6, 0, -6, -12, -24, -36, -48, -60]
    } else {
        &[0, -3, -6, -12, -18, -24]
    };
    let mut last = area.y - 10.;
    for &value in marks {
        if peak && (value as f32) < floor {
            continue;
        }
        let py = y(value as f32);
        if py - last < 10. || py + 5. > area.bottom() {
            continue;
        }
        let tick = well.x - 1.;
        ui.c.line(tick - 4., py, tick, py, 1., ink.with_alpha(166));
        let label = Rect::new(area.x, py - 5., tick - area.x - 4., 10.);
        ui.c.text_center(Font::new(9), label, ink, &value.to_string());
        last = py;
    }
    let right = Rect::new(
        well.right() + 1.,
        area.y,
        area.right() - well.right() - 1.,
        area.h,
    );
    ui.c.text_center(
        Font::new(9).bold(),
        Rect::new(right.x, right.y + 1., right.w, 12.),
        ink,
        if peak { "dB" } else { "VU" },
    );
    if area.h >= 59. {
        let h = ((right.h - 14.) * 0.5).min(35.);
        for (i, side) in ["L", "R"].into_iter().enumerate() {
            let top = right.cy() + 6. - h + i as f32 * h;
            ui.c.text_center(
                Font::new(9).bold(),
                Rect::new(right.x, top, right.w, 10.),
                ink,
                side,
            );
            let value = if db[i] <= -100. {
                "–".to_owned()
            } else if db[i].abs() < 0.5 {
                "0".to_owned()
            } else {
                format!("{:+.0}", db[i])
            };
            ui.c.text_center(
                Font::new(10).bold(),
                Rect::new(right.x, top + 10., right.w, 12.),
                ink,
                &value,
            );
        }
    }
}
