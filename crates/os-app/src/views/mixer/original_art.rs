// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Independently movable parts sampled from the approved Original mixer artwork.
//! Store decoded sprites and their size variants on the UI thread.
use os_ui::{Canvas, Color, Rect, Sprite};

macro_rules! parts {
    ($($part:ident => $file:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(super) enum Part { $($part),+ }

        impl Part {
            pub(super) fn paint(self, canvas: &mut Canvas, bounds: Rect) {
                if !canvas.visible(bounds) { return; }
                match self {
                    $(Self::$part => {
                        thread_local! {
                            static SPRITE: Sprite = Sprite::png(include_bytes!(concat!(
                                "../../../assets/original-mixer/", $file, ".png"
                            ))).expect(concat!("bundled Original mixer image: ", $file));
                        }
                        SPRITE.with(|sprite| {
                            if matches!(self, Self::Metal | Self::Meter | Self::Plate) {
                                // Fully opaque surfaces can copy a cached row at a time.
                                canvas.sprite_on_solid(bounds, sprite, Color::rgb(0x282c2f));
                            } else {
                                canvas.sprite(bounds, sprite);
                            }
                        });
                    }),+
                }
            }
        }
    };
}

parts! {
    Metal => "enamel", Plate => "plate", Screw => "screw", Key => "key",
    SwitchOn => "rocker-on", SwitchOff => "rocker-off", Fader => "fader",
    Meter => "meter",
    Filter => "knob-filter", Drive => "knob-drive", High => "knob-high",
    Mid => "knob-mid", Low => "knob-low", Dynamics => "knob-dynamics",
    Pan => "knob-pan", Stereo => "knob-stereo",
}

pub(super) fn knob(color: Color) -> Option<Part> {
    match (color.r, color.g, color.b) {
        (0xc8, 0xc2, 0xad) => Some(Part::Filter),
        (0xd1, 0xa7, 0x7e) => Some(Part::Drive),
        (0xc9, 0x8b, 0x73) => Some(Part::High),
        (0x89, 0xb5, 0x93) => Some(Part::Mid),
        (0x84, 0xa7, 0xc1) => Some(Part::Low),
        (0xcb, 0xb5, 0x78) => Some(Part::Dynamics),
        (0xb5, 0xb7, 0xa7) => Some(Part::Pan),
        (0xc2, 0xc7, 0xc9) | (0x9c, 0xae, 0x84) => Some(Part::Stereo),
        _ => None,
    }
}

/// Use a mirrored, seamless piece of enamel at a consistent grain size.
/// Each blit stays small even with an Extra Wide channel at high DPI.
pub(super) fn enamel(canvas: &mut Canvas, r: Rect) {
    if !canvas.visible(r) || r.w <= 0.0 || r.h <= 0.0 { return; }
    canvas.push_clip(r);
    let mut y = r.y;
    while y < r.bottom() {
        let mut x = r.x;
        while x < r.right() {
            Part::Metal.paint(canvas, Rect::new(x, y, 128., 128.));
            x += 128.;
        }
        y += 128.;
    }
    canvas.pop_clip();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Action, App, Win, test_project};
    use crate::knobs::KnobId;
    use crate::mixer::MHit;

    #[test]
    fn original_vu_keeps_one_centered_dial_and_continuous_glass_at_every_strip_size() {
        use crate::mixer::{self, FULL_SIZES, MCmd};
        let mut app = App::new(None);
        *app.state.project = test_project();
        app.state.project.mixer[1].channel_layout = 1;
        app.state.mixer.meters.resize(2, Default::default());
        app.state.z = vec![Win::Mixer];
        app.state.show_browser = false;
        app.state.startup_layout_pending = false;
        app.state.wins[Win::Mixer.slot().unwrap()].maxed = true;
        app.state.mixer.layout = mixer::WIDE;
        app.theme.colors.appearance.mixer = Some(os_theme::appearance::Mixer::Original);

        for (height, dpi) in [(640., 1.), (760., 1.25), (900., 1.5), (1050., 2.)] {
            let mut canvas = Canvas::new((1200. * dpi) as u32, (height * dpi) as u32, dpi).unwrap();
            for (index, &(label, _, _)) in FULL_SIZES.iter().enumerate() {
                mixer::run(&mut app, MCmd::FullSize(index as u8));
                app.state.mixer.meters[1].vu = [0.; 2];
                app.paint(&mut canvas, None);
                let meter = app.hits.iter().find(|h| h.action == Action::Mix(MHit::Meter(1))).unwrap().rect;
                let area = tiny_skia::IntRect::from_xywh((meter.x * dpi).round() as i32,
                    (meter.y * dpi).round() as i32, (meter.w * dpi).round() as u32,
                    (meter.h * dpi).round() as u32).unwrap();
                let idle = canvas.pixmap.clone_rect(area).unwrap();
                app.state.mixer.meters[1].vu = [1.; 2];
                app.paint(&mut canvas, None);
                let hot = canvas.pixmap.clone_rect(area).unwrap();
                let width = idle.width() as usize;
                let mut span = width..0;
                for (i, (a, b)) in idle.pixels().iter().zip(hot.pixels()).enumerate() {
                    if a.red().abs_diff(b.red()) > 40 {
                        span.start = span.start.min(i % width);
                        span.end = span.end.max(i % width);
                    }
                }
                let sweep = span.end.saturating_sub(span.start) as f32 / dpi;
                assert!(sweep > meter.w.min(meter.h * 1.35) * 0.7 && sweep < meter.h * 1.67,
                    "{label} at {dpi}x: needle sweep {sweep} on a {}x{} meter", meter.w, meter.h);
                assert!(((span.start + span.end) as f32 - width as f32).abs() <= 4. * dpi);
                if meter.w > 1.8 * meter.h && meter.w >= 100. {
                    for y in [idle.height() / 3, idle.height() / 2] {
                        let row = &idle.pixels()[y as usize * width..][..width];
                        let margin = span.start.saturating_sub((12. * dpi) as usize).max(1);
                        let paper = row[0];
                        assert!(paper.red() > 175 && paper.green() > paper.blue());
                        assert!(row[..margin].iter().chain(&row[width - margin..]).all(|p| *p == paper),
                            "{label} at {dpi}x: a side border interrupts the amber glass");
                    }
                }
            }
        }
    }

    #[test]
    fn original_hardware_indicators_move_over_fixed_artwork() {
        let mut app = App::new(None);
        *app.state.project = test_project();
        app.state.project.mixer[1].channel_layout = 1;
        app.state.mixer.meters.resize(2, Default::default());
        app.state.z = vec![Win::Mixer];
        app.state.show_browser = false;
        app.state.startup_layout_pending = false;
        app.state.wins[Win::Mixer.slot().unwrap()].maxed = true;
        app.state.mixer.layout = crate::mixer::WIDE;
        app.theme.colors.appearance.mixer = Some(os_theme::appearance::Mixer::Original);

        for scale in [1.0, 1.5] {
            let mut canvas = Canvas::new((1440. * scale) as u32, (900. * scale) as u32, scale).unwrap();
            let pan = KnobId::MixPan(1);
            app.state.set_knob(pan, 0.1);
            app.state.mixer.meters[1].vu = [0.; 2];
            app.paint(&mut canvas, None);
            let hit = |action| app.hits.iter().find(|h| h.action == action).unwrap().rect;
            let meter = hit(Action::Mix(MHit::Meter(1)));
            let knob = hit(Action::Knob(pan));
            let capture = |c: &Canvas, r: Rect| {
                let area = tiny_skia::IntRect::from_xywh((r.x * scale) as i32, (r.y * scale) as i32,
                    (r.w * scale) as u32, (r.h * scale) as u32).unwrap();
                c.pixmap.clone_rect(area).unwrap()
            };
            let before = [capture(&canvas, meter), capture(&canvas, knob)];
            app.state.set_knob(pan, 0.9);
            app.state.mixer.meters[1].vu = [1.; 2];
            app.paint(&mut canvas, None);
            for (idle, moved) in before.iter().zip([capture(&canvas, meter), capture(&canvas, knob)]) {
                let changed = idle.pixels().iter().zip(moved.pixels()).filter(|(a, b)| a != b).count();
                assert!(changed > 4, "needle or pointer did not move at {scale}x");
                assert!(changed < idle.pixels().len() / 4, "static material moved at {scale}x");
            }
        }
    }
}
