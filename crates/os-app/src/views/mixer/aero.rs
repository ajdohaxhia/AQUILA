// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! FL Aero console. Taller windows have room for the original
//! channel processors. Details keeps those processors accessible at any height.
pub(super) mod full;
use super::*;
use os_ui::aero::{self as glass, ICE, SKY, WHITE};

pub(super) fn available(s: &State, height: f32) -> bool {
    s.fl_aero
        && mx::view(s) == mx::WIDE
        && (295.0..620.0).contains(&height)
        && crate::workspace_visibility::shown(mx::AERO_MIXER)
}
pub(super) fn active(s: &State, height: f32) -> bool {
    available(s, height) && !crate::settings_file::flag(mx::AERO_DETAILS, false)
}
const HEADER: f32 = 43.;
const CONTROLS: f32 = 123.;
const END: f32 = 12.;
// Keep a dedicated scroll target below the cable lane. At each strip
// size the entire send knob and its hit box must fit above that target.
pub(super) const FOOTER: f32 = 14.;
pub(super) fn deck_height(scale: f32) -> f32 {
    FOOTER + 4. + 26. * scale
}
pub(super) fn socket_y(bottom: f32, scale: f32) -> f32 {
    bottom - (deck_height(scale) + FOOTER) * 0.5
}
pub(super) fn travel(top: f32, bottom: f32, scale: f32) -> f32 {
    (bottom - deck_height(scale) - CONTROLS - top - HEADER - END * 2.).max(1.)
}

// Quantize once in device pixels. Leave residual space at the ends instead
// of periodically adding a pixel to a lamp or cutting a lamp at a threshold.
pub(super) fn led_rows(c: &mut os_ui::Canvas, face: Rect, mut ink: impl FnMut(f32) -> Color) {
    let k = c.scale;
    let height = (face.h * k).round() as i32;
    if height < 1 || face.w <= 0. {
        return;
    }
    let pitch = ((5. * k).round() as i32).max(2);
    let gap = (k.round() as i32).clamp(1, pitch - 1);
    let lamp = (pitch - gap).min(height);
    let count = (height + gap) / pitch;
    let count = count.max(1);
    let span = (count - 1) * pitch + lamp;
    let bottom = (face.cy() * k + span as f32 * 0.5).round() as i32;
    for i in 0..count {
        let y = bottom - i * pitch - lamp;
        let v = (i as f32 + 0.5) / count as f32;
        c.fill_cell(
            Rect::new(face.x, y as f32 / k, face.w, lamp as f32 / k),
            ink(v),
        );
    }
}

// Adjacent lanes form one continuous lamp wherever both channels are lit.
// Each half still responds to its own signal.
pub(super) fn lanes(face: Rect, scale: f32) -> [Rect; 2] {
    let left = (face.x * scale).round();
    let right = (face.right() * scale).round();
    let half = ((right - left) * 0.5)
        .floor()
        .min((7. * scale).round())
        .max(0.);
    let mid = ((left + right) * 0.5).floor();
    [mid - half, mid].map(|x| Rect::new(x / scale, face.y, half / scale, face.h))
}

pub(super) fn vu_leds(c: &mut os_ui::Canvas, face: Rect, levels: [f32; 2], t: &Palette) {
    let zero = meters::vu_fraction(0.);
    for (lane, level) in lanes(face, c.scale).into_iter().zip(levels) {
        let fraction = meters::vu_fraction(meters::vu_db(level));
        led_rows(c, lane, |v| {
            if v > fraction {
                return Color::rgb(0x0b5253);
            }
            if v > 0.95 {
                t.meter_clip
            } else if v > zero {
                t.meter_high
            } else {
                Color::rgb(0x47e319).mix(t.meter_low, (v / zero).min(1.))
            }
        });
    }
}

fn meter(ui: &mut Ui, s: &State, n: u16, r: Rect, selected: bool) {
    ui.live(Live::Meter(n), r.outset(3.));
    let m = s.mixer.meters.get(n as usize);
    let clip = m.is_some_and(|m| m.hold.iter().any(|&db| db >= 0.));
    if s.mixer.peak_view.contains(&n) {
        glass::well(ui.c, r);
        let face = r.inset(4.);
        let cfg = &s.mixer.meter_cfg;
        let y = |db| face.bottom() - face.h * meters::frac(db, cfg.v[meters::k::FLOOR_DB], false);
        if let Some(m) = m {
            ui.c.push_clip(face);
            for (i, lane) in lanes(face, ui.c.scale).into_iter().enumerate() {
                meter_bar(
                    ui,
                    lane.x,
                    lane.w,
                    lane.bottom(),
                    m.db[i],
                    m.hold[i],
                    cfg,
                    &y,
                );
            }
            ui.c.pop_clip();
        }
        flat::meter_clip(ui, face, clip);
    } else {
        flat::vu(ui, r, m.map_or([0.; 2], |m| m.vu), clip, selected, false);
    }
    let db = m.map_or([meters::SILENT; 2], |m| {
        if s.mixer.peak_view.contains(&n) {
            m.db
        } else {
            m.vu.map(meters::vu_db)
        }
    });
    ui.hit(
        r,
        Action::Mix(MHit::Meter(n)),
        format!("Switch VU / peak meter · L {:+.1} / R {:+.1}", db[0], db[1]),
    );
}

pub(super) fn strip(ui: &mut Ui, s: &State, n: u16, left: f32, top: f32, bottom: f32) {
    let scale = mx::full_size(s).2;
    let body = Rect::new(
        left,
        top,
        channel_width(s, n),
        bottom - top - deck_height(scale),
    );
    let x = body.cx();
    let name = mx::name(s, n);
    let selected = mx::is_selected(s, n) || s.selected_mixer == n;
    let hovered = ui.hit(body, Action::Mix(MHit::Strip(n)), name.clone());
    let tint = mx::track(s, n)
        .and_then(|tr| tr.color)
        .map(crate::views::rgb);
    let face = if selected {
        Color::rgb(0x63d5fc)
    } else {
        Color::rgb(0x84cee3)
    };
    glass::panel(ui.c, body.inset(0.5), face.with_alpha(222), 7.);
    // Light through the glass at the base of each strip, behind pan and M/S.
    let light = Rect::new(
        body.x + 2.,
        body.bottom() - CONTROLS,
        body.w - 4.,
        CONTROLS - 2.,
    );
    ui.c.fill_rect_gradient(light, WHITE.with_alpha(0), WHITE.with_alpha(154), 5.);
    let head = Rect::new(left + 2., top + 2., body.w - 4., HEADER - 3.);
    // The host invalidates MixerNumber on strip hover. Keep the effect
    // inside that header so meter repaints never change the body tint.
    let bg = if selected {
        SKY
    } else if hovered {
        Color::rgb(0xa6e6ff)
    } else {
        Color::rgb(0xd0eeff)
    };
    glass::glass(ui.c, head, tint.map_or(bg, |c| bg.mix(c, 0.42)), 6.);
    if let Some(c) = tint {
        ui.c.fill_rrect(Rect::new(head.x + 2., head.y + 4., 3., head.h - 8.), 1.5, c);
    }
    ui.live(Live::MixerName(n), head);
    ui.live(Live::MixerNumber(n), head);
    let number = if n == 0 {
        "M".to_string()
    } else {
        n.to_string()
    };
    ui.c.text_center(
        Font::new(14).bold(),
        Rect::new(head.x, head.y, head.w, 19.),
        ui.t.text,
        &number,
    );
    let label = Rect::new(head.x + 6., head.y + 17., head.w - 12., 20.);
    let font = label_font(ui.c, Font::new(14).bold(), &name, label.w);
    ui.c.push_clip(label);
    ui.c.text_center(font, label, ui.t.text, &name);
    ui.c.pop_clip();
    channel_lock(
        ui,
        s,
        n,
        Rect::new(head.right() - 20., head.y + 2., 16., 16.),
    );
    if n != 0 {
        let r = Rect::new(head.x + 5., head.y + 2., 16., 16.);
        let hot = ui.hit(r, Action::Mix(MHit::Disk(n)), "Arm channel for recording");
        glass::orb(
            ui.c,
            r.cx(),
            r.cy(),
            6.,
            if s.mixer.recording.armed.contains(&n) {
                Color::rgb(0xf83228)
            } else if hot {
                Color::rgb(0xff9f90)
            } else {
                ICE
            },
        );
    }
    let bars = crate::workspace_visibility::shown("visible_mixer-meters");
    let offset = if bars { (body.w * 0.195).min(32.) } else { 0. };
    let y = top + HEADER;
    let span = travel(top, bottom, scale);
    let h = span + 2. * END;
    if bars {
        meter(ui, s, n, Rect::new(x - offset - 14., y, 28., h), selected);
    }
    let fx = x + offset;
    let rail = Rect::new(fx - 4., y + 7., 8., h - 14.);
    let value = s.displayed_volume(n);
    let hot = ui.hit(
        Rect::new(fx - 17., y, 34., h),
        Action::Fader(n),
        mx::level_text("Volume", value),
    );
    // Recess the rail in the glass without changing the knob travel.
    ui.c.fill_rrect(rail.outset(2.), 5., Color::rgb(0x065375).with_alpha(66));
    ui.c.fill_rrect(rail.outset(1.), 4., WHITE.with_alpha(200));
    ui.c.fill_rect_gradient(rail, Color::rgb(0x295a6d), Color::rgb(0x3e7487), 3.);
    ui.c.fill_rrect(
        Rect::new(fx + 1., rail.y + 2., 2., rail.h - 4.),
        1.,
        WHITE.with_alpha(74),
    );
    let unity = y + END + span * 0.2;
    ui.c.line(fx - 10., unity, fx - 5., unity, 1., ui.t.text_dim);
    let center = y + END + span * (1. - value as f32);
    let handle = Rect::new(fx - 14., center - 11., 28., 22.);
    silver_cap(ui, handle, hot);
    let gain = Rect::new(x - 35., y + h + 3., 70., 20.);
    let text = fader_db_text(value);
    ui.live(Live::MixerGainReadout(n), gain.outset(1.));
    let hover = ui.hit(gain, Action::Mix(MHit::GainField(n)), "Type a gain in dB");
    glass::glass(ui.c, gain, if hover { SKY } else { ICE }, 10.);
    ui.c.text_center(Font::new(13).bold(), gain, ui.t.text, &text);

    let pan = KnobId::MixPan(n);
    let py = gain.bottom() + 24.;
    let dial = Rect::new(x - 22., py - 22., 44., 44.);
    ui.live(Live::MixerStripControls(n), dial.outset(3.));
    let hover = ui.hit(dial, Action::Knob(pan), s.knob_hint(pan));
    for i in 0..=8 {
        let (dy, dx) = (PI * (0.75 + 1.5 * i as f32 / 8.)).sin_cos();
        ui.c.line(
            x + dx * 19.,
            py + dy * 19.,
            x + dx * 22.,
            py + dy * 22.,
            1.,
            ui.t.text_dim,
        );
    }
    let hot = ui.knob_highlight(pan, hover);
    glass::dial(ui.c, x, py, 19., s.knob(pan), hot, false);
    for (dx, title) in [(-24., "L"), (0., "C"), (24., "R")] {
        ui.c.text_center(
            Font::new(11).bold(),
            Rect::new(x + dx - 8., py + 21., 16., 14.),
            ui.t.text,
            title,
        );
    }
    let solo = s.mixer.solo.as_ref().is_some_and(|(v, _)| v.contains(&n));
    for (dx, label, action, on, hint) in [
        (
            -33.,
            "M",
            Action::Mix(MHit::Led(n)),
            !mx::audible(s, n),
            "Mute channel · right-click to solo",
        ),
        (3., "S", Action::MixerSolo(n), solo, "Solo channel"),
    ] {
        let button = Rect::new(x + dx, body.bottom() - 35., 30., 28.);
        let hover = ui.hit(button, action, hint);
        // Keep the bevel inside the strip, including its lower reflection.
        let shadow = Rect::new(button.x, button.y + 2., button.w, button.h);
        ui.c.fill_rrect(shadow.outset(2.), 8., Color::rgb(0x155176).with_alpha(36));
        ui.c.fill_rrect(shadow.outset(1.), 7., Color::rgb(0x155176).with_alpha(62));
        glass::glass(
            ui.c,
            button,
            if on {
                glass::lime(ui.c)
            } else if hover {
                SKY
            } else {
                Color::rgb(0xc4e4f6)
            },
            6.,
        );
        ui.c.text_center(Font::new(16).bold(), button, ui.t.text, label);
    }
    draw_routing(ui, s, n, x, bottom, body.w, scale, true);
}

#[test]
fn aero_meter_has_equal_lamps_and_independent_levels() {
    use os_ui::Canvas;
    let palette = os_theme::fl_aero::palette();
    let cfg = meters::Settings::default();
    for scale in [0.75f32, 1., 1.25, 1.5, 1.75, 2.] {
        let mut c = Canvas::new((100. * scale) as u32, (120. * scale) as u32, scale).unwrap();
        c.fl_aero = true;
        for height in [63., 88., 89.5, 97., 101.25] {
            for peak in [false, true] {
                c.begin_frame(None);
                c.clear(Color::rgb(0));
                let face = Rect::new(4.5, 6.25, 18., height);
                let lanes = lanes(face, scale);
                if peak {
                    let y = |db| {
                        face.bottom() - face.h * meters::frac(db, cfg.v[meters::k::FLOOR_DB], false)
                    };
                    for lane in lanes {
                        paint_meter_bar(
                            &mut c,
                            lane.x,
                            lane.w,
                            lane.bottom(),
                            12.,
                            meters::SILENT,
                            &cfg,
                            &y,
                            &MeterPaint::legacy(palette),
                        );
                    }
                } else {
                    vu_leds(&mut c, face, [1.; 2], palette);
                }
                let x = (lanes[1].x * scale).round() as u32;
                let mut runs = Vec::<(u32, u32)>::new();
                for y in 0..c.pixmap.height() {
                    let pix = c.pixmap.pixel(x, y).unwrap();
                    for sample in [
                        (lanes[0].x * scale).round() as u32,
                        x - 1,
                        (lanes[1].right() * scale).round() as u32 - 1,
                    ] {
                        assert_eq!(
                            pix,
                            c.pixmap.pixel(sample, y).unwrap(),
                            "stereo seam at {scale}x"
                        );
                    }
                    if pix.red() == 0 && pix.green() == 0 && pix.blue() == 0 {
                        continue;
                    }
                    if let Some((_, end)) = runs.last_mut()
                        && *end == y
                    {
                        *end += 1;
                    } else {
                        runs.push((y, y + 1));
                    }
                }
                let gap = scale.round() as u32;
                let lamp = (5. * scale).round() as u32 - gap;
                assert!(runs.len() >= 10, "missing rows at {scale}x");
                assert!(
                    runs.iter().all(|(a, b)| b - a == lamp),
                    "{scale}x {height} peak={peak}: {runs:?}"
                );
                assert!(runs.windows(2).all(|pair| pair[1].0 - pair[0].1 == gap));
            }
        }
        c.begin_frame(None);
        c.clear(ICE);
        for (i, levels) in [[0.15, 0.15], [0.12, 0.06], [0.05, 0.11]]
            .into_iter()
            .enumerate()
        {
            let r = Rect::new(4. + 32. * i as f32, 6., 28., 108.);
            glass::well(&mut c, r);
            let area = r.inset(5.);
            vu_leds(&mut c, area, levels, palette);
            let bright = lanes(area, scale).map(|lane| {
                (0..c.pixmap.height())
                    .filter(|&y| {
                        let p = c.pixmap.pixel((lane.cx() * scale) as u32, y).unwrap();
                        p.green() > 175 && p.blue() < 100
                    })
                    .count()
            });
            assert_eq!(
                bright[0].cmp(&bright[1]),
                levels[0].partial_cmp(&levels[1]).unwrap()
            );
        }
        if let Some(folder) = std::env::var_os("OS_SHOT_DIR") {
            c.save_presented_png(
                std::path::PathBuf::from(folder)
                    .join(format!("Meter {}.png", (scale * 100.) as u32)),
            )
            .unwrap();
        }
    }
}

pub(super) fn silver_cap(ui: &mut Ui, handle: Rect, hot: bool) {
    for i in 1..=4 {
        let d = i as f32;
        ui.c.fill_rrect(
            Rect::new(
                handle.x + 1. - d,
                handle.y + 4. - d,
                handle.w + 2. * d,
                handle.h + 2. * d,
            ),
            4. + d,
            Color::rgb(0x033557).with_alpha(31),
        );
    }
    glass::fader(ui.c, handle, hot);
    ui.c.fill_rrect(
        Rect::new(handle.x + 2., handle.y + 3., handle.w - 4., 3.),
        1.,
        WHITE.with_alpha(182),
    );
}
