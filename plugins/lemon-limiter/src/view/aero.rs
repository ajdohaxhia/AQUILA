// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! FL Aero front panel. All controls share the original host targets.
use super::*;
use os_theme::fl_aero::INK;
use os_ui::aero::{self as glass, ICE, LIME, SKY, WHITE};

const PLOT: Rect = Rect::new(66., 21., 552., 130.);
const GREEN: Color = Color::rgb(0x54f900);
const CYAN: Color = Color::rgb(0x15ffff);
const INPUT: Color = Color::rgb(0x2995ff);
// The signed audio overlay has a linear scale. The detector, gain, ceiling
// and compressor threshold retain the dB scale printed at the left.
const ZERO: f32 = 94.;
const FULL_SCALE: f32 = 55.;
const YELLOW: Color = Color::rgb(0xffed00);

pub(super) fn button(ui: &mut Ui, r: Rect, label: &str, target: Target, lit: bool) {
    let st = ui.state(r, &target);
    glass::glass(
        ui.c,
        r,
        if st.hover || st.pressed {
            SKY
        } else if lit {
            LIME
        } else {
            ICE
        },
        7.,
    );
    ui.c.text_center(Font::new(12).bold(), r, INK, label);
    ui.hit(r, target);
}

fn y_db(db: f32) -> f32 {
    PLOT.y + (6. - db.clamp(-48., 6.)) * PLOT.h / 54.
}
fn level(a: f32) -> f32 {
    y_db(20. * a.max(0.00001).log10())
}
pub(super) fn display_hint(mouse: Option<(f32, f32)>) -> String {
    let Some((_, y)) = mouse.filter(|&(x, y)| PLOT.contains(x, y)) else {
        return String::new();
    };
    let db = 6. - (y - PLOT.y) * 54. / PLOT.h;
    let sample = (ZERO - y) / FULL_SCALE;
    if sample.abs() <= 1. {
        format!("Wave {sample:+.2}   ·   Gain scale {db:.1} dB")
    } else {
        format!("Gain scale {db:.1} dB")
    }
}

fn waveform(c: &mut Canvas, start: f32, cols: &[Column], output: bool, ink: Color) {
    for (i, col) in cols.iter().enumerate() {
        let [lo, hi] = if output {
            col.output_span
        } else {
            col.input_span
        };
        if !lo.is_finite() || !hi.is_finite() || (lo == 0. && hi == 0.) {
            continue;
        }
        let top = ZERO - hi.clamp(-1., 1.) * FULL_SCALE;
        let bottom = ZERO - lo.clamp(-1., 1.) * FULL_SCALE;
        // Adjacent history samples share pixel edges at fractional DPI.
        c.fill_cell(
            Rect::new(start + i as f32, top, 1., (bottom - top).max(1. / c.scale)),
            ink,
        );
    }
}

fn screen(ui: &mut Ui, look: &Look, hint: &str) {
    let c = &mut ui.c;
    glass::well(c, DISPLAY);
    c.fill_rect_gradient(
        DISPLAY.inset(2.),
        Color::rgb(0x075485),
        Color::rgb(0x002f48),
        7.,
    );
    let [input, output, env, marks] = ui.st.layers;
    let cols = &look.history[look.history.len().saturating_sub(PLOT.w as usize)..];
    for i in 0..=16 {
        let x = PLOT.x + PLOT.w * i as f32 / 16.;
        c.line(x, PLOT.y, x, PLOT.bottom(), 1., ICE.with_alpha(17));
    }
    for db in [0, -6, -12, -18, -24, -30, -36, -42, -48] {
        let y = y_db(db as f32);
        c.line(PLOT.x, y, PLOT.right(), y, 1., ICE.with_alpha(58));
        c.text_right(
            Font::new(11).bold(),
            PLOT.x - 4.,
            y - 7.,
            ICE,
            &db.to_string(),
        );
    }
    c.text(
        Font::new(10).bold(),
        DISPLAY.x + 9.,
        DISPLAY.y + 5.,
        ICE,
        "dB",
    );
    let start = PLOT.right() - cols.len() as f32;
    c.push_clip(PLOT);
    if input || output {
        c.line(PLOT.x, ZERO, PLOT.right(), ZERO, 1., CYAN.with_alpha(115));
    }
    if input {
        waveform(c, start, cols, false, INPUT);
    }
    if output {
        waveform(c, start, cols, true, CYAN);
    }
    if env && cols.len() > 1 {
        let path = |gain: bool| {
            cols.iter()
                .enumerate()
                .map(|(i, col)| {
                    (
                        start + i as f32,
                        level(if gain { col.gain } else { col.level }),
                    )
                })
                .collect::<Vec<_>>()
        };
        c.polyline(&path(false), 1., ICE.with_alpha(136));
        c.polyline(&path(true), 2., GREEN);
    }
    if marks {
        let ceil = level(dsp::level(ui.m.plain("ceil").round() as i32, 3.));
        c.line(PLOT.x, ceil, PLOT.right(), ceil, 1.8, YELLOW);
        if comp_on(ui.m) {
            let threshold = level(dsp::level(ui.m.plain("c_thres").round() as i32, 7.));
            c.line(PLOT.x, threshold, PLOT.right(), threshold, 1.3, ICE);
        }
    }
    c.pop_clip();
    if hint.is_empty() {
        c.text(Font::new(14).bold(), PLOT.x, 3., WHITE, "ML Limiter");
        for (on, x, label, ink) in [(input, 180., "In", INPUT), (output, 233., "Out", CYAN)] {
            if on {
                c.line(x, 12., x + 14., 12., 2., ink);
                c.text(Font::new(11).bold(), x + 18., 4., WHITE, label);
            }
        }
        if input || output {
            c.text(Font::new(11), 287., 4., ICE, "Wave ±1");
        }
    } else {
        c.text_clip(
            Font::new(12),
            PLOT.x,
            4.,
            295.,
            WHITE,
            &hint.replace('\t', "  "),
        );
    }
    for (on, x, label, color) in [
        (env, 398., "Gain reduction", GREEN),
        (marks, 536., "Ceiling", YELLOW),
    ] {
        if on {
            c.line(x, 12., x + 20., 12., 2., color);
            c.text(Font::new(11).bold(), x + 24., 4., WHITE, label);
        }
    }
    ui.hit(DISPLAY, Target::AeroDisplay);
}

fn console(c: &mut Canvas) {
    let lower = Rect::new(3., 159., 620., 138.);
    glass::panel(c, lower, Color::rgb(0xa6e1fa), 9.);
    c.push_clip(lower.inset(2.));
    c.fill_rect_gradient(
        lower.inset(2.),
        Color::rgb(0xe4f7ff),
        Color::rgb(0x9fe5fd),
        8.,
    );
    // The light reflected from the lower lip follows the curve of the glass.
    for (height, phase, width, alpha) in [
        (23., 0., 18., 39),
        (23., 0., 2., 168),
        (15., 0.45, 1.3, 172),
        (18., -0.18, 5., 62),
    ] {
        let ribbon: [(f32, f32); 81] = std::array::from_fn(|i| {
            let x = i as f32 / 80.;
            (
                lower.x + x * lower.w,
                259. + height * (x * 7. + phase).sin() + 14. * (1. - x),
            )
        });
        c.polyline(&ribbon, width, WHITE.with_alpha(alpha));
    }
    c.pop_clip();
}

fn dial(ui: &mut Ui, x: f32, y: f32, id: &str, hot: bool) {
    let c = &mut ui.c;
    for (radius, alpha) in [(35., 14), (32., 25), (30., 49)] {
        c.fill_circle(x + 1., y + 4., radius, INK.with_alpha(alpha));
    }
    let ring = Rect::new(x - 34., y - 34., 68., 68.);
    c.fill_rect_gradient(ring, WHITE, Color::rgb(0x6695b6), 34.);
    c.stroke_circle(x, y, 33.5, 1., Color::rgb(0x71a1bf));
    c.stroke_circle(x, y, 31., 2., WHITE.with_alpha(214));
    for tick in 0..=8 {
        let (dy, dx) = ((0.75 + tick as f32 * 1.5 / 8.) * std::f32::consts::PI).sin_cos();
        c.line(
            x + dx * 30.,
            y + dy * 30.,
            x + dx * 34.,
            y + dy * 34.,
            1.4,
            Color::rgb(0x467c9f),
        );
    }
    let tint = if id == "sat" {
        Color::rgb(0xa8ed00)
    } else if hot {
        Color::rgb(0x00ceff)
    } else {
        Color::rgb(0x009bff)
    };
    glass::orb(c, x, y, 27.5, tint);
    let arc: [(f32, f32); 27] = std::array::from_fn(|i| {
        let (dy, dx) = (3.47 + i as f32 * 0.055).sin_cos();
        (x + dx * 23.5, y + dy * 23.5)
    });
    c.polyline(&arc, 2.1, WHITE.with_alpha(173));
    c.fill_circle(x - 14., y - 16., 3., WHITE.with_alpha(198));
    let (dy, dx) = ((0.75 + 1.5 * ui.m.norm(id).clamp(0., 1.)) * std::f32::consts::PI).sin_cos();
    for (offset, width, ink) in [(1., 4.7, INK.with_alpha(188)), (0., 3.8, WHITE)] {
        c.line(
            x + dx * 5.,
            y + dy * 5. + offset,
            x + dx * 25.,
            y + dy * 25. + offset,
            width,
            ink,
        );
    }
}

fn sidechain(ui: &mut Ui, label: &str) {
    let r = Rect::new(99., 268., 121., 24.);
    let state = ui.state(r, &Target::Sidechain);
    glass::glass(
        ui.c,
        r,
        if state.hover || state.pressed {
            SKY
        } else {
            ICE
        },
        10.,
    );
    ui.c.text(Font::new(13).bold(), r.x + 10., r.y + 4., INK, label);
    // Keep the existing nine-pixel step buttons at the far right.
    let x = r.right() - 5.;
    for sign in [-1., 1.] {
        let y = r.cy() + sign * 3.;
        ui.c.fill_polygon(&[(x - 3., y), (x + 3., y), (x, y + sign * 3.5)], INK);
    }
    os_ui::kit::triangle(
        ui.c,
        r.right() - 22.,
        r.cy(),
        5.,
        os_ui::kit::Dir::Down,
        INK,
    );
    ui.hit(r, Target::Sidechain);
}

pub(super) fn compact(ui: &mut Ui, look: &Look, hint: &str) {
    let previous = ui.c.set_clean_typography(true);
    screen(ui, look, hint);
    console(ui.c);
    for (i, (id, label)) in [
        ("gain", "GAIN"),
        ("ceil", "CEIL"),
        ("att", "ATT"),
        ("rel", "REL"),
        ("sat", "SAT"),
    ]
    .into_iter()
    .enumerate()
    {
        let target = Target::Knob(id.into());
        let x = 65. + 124. * i as f32;
        let y = 198.;
        let r = Rect::new(x - 35., y - 35., 70., 70.);
        let st = ui.state(r, &target);
        dial(ui, x, y, id, st.hover || st.pressed);
        ui.centred(Font::new(14).bold(), x, 240., INK, label);
        let value = ui.m.text(id);
        let brief = value.split("  ").next().unwrap_or(&value);
        ui.centred(Font::new(12).bold(), x, 255., INK, brief);
        ui.hit(r, target);
    }
    ui.centred(Font::new(13).bold(), 51., 280., INK, "Sidechain");
    let label = if look.sidechain == 0 {
        "None".to_owned()
    } else {
        look.sidechain.to_string()
    };
    sidechain(ui, &label);
    for (i, label) in ["LIMIT", "COMP", "CLIP"].into_iter().enumerate() {
        if i == 2 && !os_plugkit::visibility::stock_dsp_controls() {
            continue;
        }
        button(
            ui,
            Rect::new(238. + 51. * i as f32, 268., 50., 24.),
            label,
            Target::Page(i as u8),
            i == 0,
        );
    }
    button(
        ui,
        Rect::new(420., 268., 83., 24.),
        "Details",
        Target::AeroDetails,
        false,
    );
    let gr = look
        .history
        .iter()
        .rev()
        .take(REDUCTION_HOLD)
        .map(|p| p.gain)
        .reduce(f32::min);
    let reduction = match gr {
        Some(g) if g > 0. => format!("GR {:.1} dB", 20. * g.log10()),
        Some(_) => "GR -INF dB".into(),
        None => "GR --".into(),
    };
    ui.centred(Font::new(12).bold(), 562., 280., INK, &reduction);
    ui.c.set_clean_typography(previous);
}

#[test]
fn signed_waveforms_preserve_polarity_and_fill_each_column() {
    let col = Column {
        input_span: [0.3, 0.8],
        output_span: [-0.7, -0.2],
        ..Default::default()
    };
    for scale in [1., 1.25, 1.5, 2.] {
        let mut c = Canvas::new(240, 320, scale).unwrap();
        for output in [false, true] {
            c.begin_frame(None);
            c.clear(Color::rgb(0));
            waveform(&mut c, 80., &[col; 10], output, INPUT);
            for x in (80. * scale) as u32..(90. * scale).floor() as u32 {
                for sample in [-0.5, 0., 0.5] {
                    let y = ((ZERO - sample * FULL_SCALE) * scale) as u32;
                    assert_eq!(
                        c.pixmap.pixel(x, y).unwrap().blue() > 0,
                        if output { sample < 0. } else { sample > 0. }
                    );
                }
            }
        }
    }
    assert!(display_hint(Some((80., ZERO))).contains("Wave +0.00"));
    assert!(display_hint(Some((80., ZERO + FULL_SCALE * 0.5))).contains("Wave -0.50"));
    assert!(display_hint(Some((80., PLOT.y + 1.))).starts_with("Gain scale"));
}
