// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One frame from the bundled editor being rendered in the disposable preview worker.
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

struct Capture {
    ready: Instant,
    image: Mutex<Option<egui::ColorImage>>,
}

static CAPTURE: OnceLock<Capture> = OnceLock::new();

pub fn request() {
    CAPTURE.get_or_init(|| Capture {
        ready: Instant::now() + Duration::from_millis(650),
        image: Mutex::default(),
    });
}

pub fn take() -> Option<egui::ColorImage> {
    CAPTURE.get()?.image.lock().ok()?.take()
}

pub fn install(ctx: &egui::Context) {
    let Some(capture) = CAPTURE.get() else { return };
    ctx.on_end_pass(
        "ML Studio plugin picture",
        Arc::new(move |ctx| {
            if let Some(wait) = capture.ready.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(wait);
                return;
            }
            // Grids need a sizing pass before egui paints their cells. Never
            // save that incomplete frame when loading a large stock instrument.
            if ctx.will_discard() || ctx.cumulative_pass_nr() < 3 {
                ctx.request_repaint();
                return;
            }
            let callback = egui_glow::CallbackFn::new(move |info, painter| {
                let [w, h] = info.screen_size_px;
                if (32..=4096).contains(&w)
                    && (24..=4096).contains(&h)
                    && let Ok(mut image) = capture.image.try_lock()
                    && image.is_none()
                {
                    *image = Some(painter.read_screen_rgba([w, h]));
                }
            });
            ctx.debug_painter().add(egui::PaintCallback {
                rect: ctx.screen_rect(),
                callback: Arc::new(callback),
            });
        }),
    );
}
