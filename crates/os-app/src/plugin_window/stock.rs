// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{BORDER, State};
use os_host::Meter;
use os_theme::Palette;
use os_ui::{Canvas, Color, Font, Rect, kit::lemon};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) const HEIGHT: f32 = 34.0;
const FLOOR: f32 = -60.0;
const INTERVAL: Duration = Duration::from_millis(50);

pub(super) struct Strip {
    meter: Option<Arc<Meter>>,
    pub(super) effect: bool,
    pub(super) visible: bool,
    watching: bool,
    next: Instant,
    levels: [i8; 4],
}

impl Strip {
    pub(super) fn new(meter: Option<Arc<Meter>>, effect: bool) -> Self {
        Self {
            meter,
            effect,
            visible: false,
            watching: false,
            next: Instant::now(),
            levels: [FLOOR as i8; 4],
        }
    }

    pub(super) fn refresh(&mut self, visible: bool, enabled: bool, now: Instant) -> bool {
        self.visible = visible;
        let watching = visible && enabled;
        if self.watching != watching {
            self.watching = watching;
            if let Some(meter) = &self.meter {
                meter.watch_signal(watching);
            }
            self.next = now;
        }
        if now < self.next && watching {
            return false;
        }
        self.next = now + INTERVAL;
        let peaks = self
            .meter
            .as_ref()
            .filter(|_| watching)
            .map_or([0.0; 4], |meter| meter.take_signal());
        let levels = std::array::from_fn(|i| {
            let db = (20.0 * peaks[i].max(0.001).log10())
                .clamp(FLOOR, 24.0)
                .ceil() as i8;
            if watching {
                db.max(self.levels[i] - 3)
            } else {
                FLOOR as i8
            }
        });
        std::mem::replace(&mut self.levels, levels) != levels
    }
}

impl Drop for Strip {
    fn drop(&mut self) {
        if let Some(meter) = &self.meter {
            meter.watch_signal(false);
        }
    }
}

pub(super) fn accent(name: &str, p: &Palette) -> Color {
    if super::themed_frame(p) {
        return p.accent;
    }
    let rgb = match name {
        "ML Reverb" | "ML Hall" | "ML Orbit" | "ML Width" | "ML Space" | "ML Delay" | "ML Multiband Delay" => 0x54b8f5,
        "ML Limiter"
        | "ML Press"
        | "ML 11766"
        | "ML LA2AA"
        | "ML De-Esser"
        | "ML Transient Processor"
        | "ML Bus Comp"
        | ml_utility_core::ott::NAME => 0xf1ad71,
        "ML Soft Clipper" | "ML Fast Distortion" | "ML Waveshaper" | "ML Tape" | "ML Amp" | "ML Pedals" | "ML Saturator" => {
            0xf58d79
        }
        "ML EQ" | "ML Filter" | "ML Split" | "ML Spacer" | "ML Gate" | "ML Denoise" => 0x67d9c0,
        "ML Chorus" | "ML Time Shaper" | "TIME-12" | "ML Phase" | "ML Frequency Shift"
        | "ML Riser" | "ML Low End" => 0xb9a3f6,
        "ML Vocal Tune" | "ML Tuner" | "ML Pitch Shift" | "ML Vocoder" | "ML Vocals" => 0xf39ec7,
        "ML Sampler" | "ML Pure Player" | "ML Drums" | "ML Chop" => 0x7dd5b5,
        "ML Wave" | "ML Plasma" | "ML Trio" | "ML Citrus" => 0x8cbeff,
        "ML Analog" => 0xf08a4b,
        "ML Keys" => 0x5fb7a6,
        "ML Organ" => 0xd9a441,
        "ML Pluck" => 0xc7a35a,
        "ML Mallet" => 0x7aa7e8,
        "ML Drum Synth" => 0xe2564f,
        "ML Vocal Rider" => 0x46c8f5,
        "ML Air" => 0x7ad7ff,
        "ML Breath" => 0xf27d8b,
        "ML Doubler" => 0xa78bfa,
        _ => 0x89c4eb,
    };
    p.brand_lit(Color::rgb(rgb))
}

pub(super) fn paint(c: &mut Canvas, st: &State, cell: Rect) {
    let strip = st.stock.as_ref().unwrap();
    let p = &st.frame_palette;
    let ink = accent(&st.info.name, p);
    let themed = p.style.fl_aero || p.style.ml_smooth || p.style.neon_3036;
    if p.style.studio() {
        c.fill_rrect(cell, 6.0, p.window_body);
        c.stroke_rrect(cell.inset(0.5), 5.5, 1.0, p.window_border);
    } else if p.style.fl_aero {
        os_ui::aero::panel(c, cell, os_ui::aero::ICE, 6.);
    } else if super::themed_frame(p) {
        c.fill_rrect(cell, 4., p.window_body);
        c.stroke_rrect(cell.inset(0.5), 3.5, 1., p.window_border);
    } else {
        c.fill_rect_gradient(cell, p.s(0x252c34), p.s(0x1a2027), 5.0);
        c.stroke_rrect(cell.inset(0.5), 4.5, 1.0, p.s(0x35414b));
    }
    let wide = cell.w >= 362.0;
    let logo = "AQUILA";
    // The word stands alone in the Studio look.
    let mark_x = cell.x + if p.style.studio() && wide { 2.0 } else { 14.0 };
    if p.style.studio() && wide {
    } else if p.style.fl_aero {
        let tint = if st.info.enabled { os_ui::aero::lime(c) } else { os_ui::aero::SKY };
        os_ui::aero::orb(c, mark_x, cell.cy(), 5.5, tint);
    } else if p.style.ml_clear {
        c.fill_circle(mark_x,cell.cy(),5.0,p.window_border);
        c.fill_circle(mark_x,cell.cy(),3.6,if st.info.enabled { ink } else { p.button_hi });
    } else {
        lemon::lemon_mark(c, mark_x, cell.cy(), 5.2, ink);
    }
    if wide {
        lemon::spaced(
            c,
            Font::new(10).bold(),
            mark_x + 12.0,
            cell.cy() - 6.0,
            if themed { p.text } else { p.tx(0xdce9f1) },
            logo,
            0.7,
        );
    }
    let start = mark_x + if wide { 80.0 } else { 14.0 };
    let right = cell.right() - if st.resizable() { 17.0 } else { 8.0 };
    if let Some(status) = if !st.info.enabled {
        Some("Bypassed")
    } else if strip.meter.is_none() {
        Some("Signal unavailable")
    } else {
        None
    } {
        c.text_clip(
            Font::new(11),
            start,
            cell.cy() - 6.0,
            (right - start).max(0.0),
            if themed { p.text_dim } else { p.tx(0xa6b8c5) },
            status,
        );
        return;
    }
    let columns = if strip.effect { 2 } else { 1 };
    let width = (right - start - 9.0 * (columns - 1) as f32) / columns as f32;
    for (i, label) in (if strip.effect {
        &["IN", "OUT"][..]
    } else {
        &["OUT"][..]
    })
    .iter()
    .enumerate()
    {
        let r = Rect::new(start + i as f32 * (width + 9.0), cell.y, width, cell.h);
        let levels = &strip.levels[if *label == "IN" { 0..2 } else { 2..4 }];
        stereo(c, p, r, label, [levels[0], levels[1]], ink);
    }
}

fn stereo(c: &mut Canvas, p: &Palette, r: Rect, label: &str, db: [i8; 2], col: Color) {
    let themed = p.style.fl_aero || p.style.ml_smooth || p.style.neon_3036;
    let font = Font::new(10).bold();
    c.text_clip(font, r.x, r.cy() - 6.0, r.w, if themed { p.text } else { p.tx(0xc3d1db) }, label);
    let show_value = r.w >= 106.0;
    let x = r.x + 34.0;
    let w = r.right() - x - if show_value { 53.0 } else { 0.0 };
    for (i, level) in db.into_iter().enumerate() {
        let y = r.cy() - 7.0 + 8.0 * i as f32;
        c.text_clip(
            Font::new(8),
            x - 8.0,
            y - 2.0,
            7.0,
            if themed { p.text_dim } else { p.tx(0xa6b8c5) },
            if i == 0 { "L" } else { "R" },
        );
        let rect = Rect::new(x, y, w.max(0.0), 5.0);
        if rect.w >= 10.0 {
            c.fill_rrect(rect, 2.0, if themed { p.trad_meter_well } else { p.s(0x12181e) });
            let fraction = ((f32::from(level) - FLOOR) / -FLOOR).clamp(0.0, 1.0);
            let peak = if super::themed_frame(p) {
                if level > 0 { p.meter_clip } else if level >= -6 { p.meter_high } else { p.meter_low }
            } else if level > 0 { p.h(0xff776a) } else { col };
            if fraction > 0.0 {
                let fill = Rect::new(x, y, w * fraction, 5.0);
                c.fill_rect_gradient(
                    fill,
                    peak.mix(Color::rgb(0xffffff), 0.20),
                    peak.shade(-0.25),
                    2.0,
                );
            }
            for tick in [0.5, 0.75, 0.9] {
                c.line(
                    x + w * tick,
                    y + 1.0,
                    x + w * tick,
                    y + 4.0,
                    0.65,
                    (if themed { p.text_dim } else { p.tx(0xaab8c4) }).with_alpha(105),
                );
            }
        }
    }
    if show_value {
        let peak = db[0].max(db[1]);
        let value = if peak <= FLOOR as i8 {
            "– dBFS".into()
        } else {
            format!("{peak:+} dBFS")
        };
        let ink = if peak > 0 {
            if themed { p.meter_clip } else { p.h(0xff776a) }
        } else {
            if themed { p.text_dim } else { p.tx(0xa6b8c5) }
        };
        c.text_clip(
            Font::new(10),
            r.right() - 47.0,
            r.cy() - 6.0,
            47.0,
            ink,
            &value,
        );
    }
}
