// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::{
    app::{Cursor, EDGE_B, EDGE_L, EDGE_R, EDGE_T},
    playlist::PlTool,
    playlist_tools::{GRAB, GRABBING},
    settings_file, views, win_clamp,
};

const KEY: &str = "midi_routing_window_v1";
const MIN: (f32, f32) = (700., 395.);

#[derive(Clone, Copy)]
struct Drag {
    edges: u8, // Zero means the title bar.
    pointer: (f32, f32),
    start: Rect,
}

#[derive(Default)]
pub(super) struct Window {
    // Temporary screen or interface-scale changes must not erase the user's preferred size.
    preferred: Option<Rect>,
    pub(super) area: Rect,
    screen: Rect,
    drag: Option<Drag>,
}

impl Window {
    pub(super) fn load() -> Self {
        let preferred = settings_file::get(KEY)
            .and_then(|v| serde_json::from_str::<[f32; 4]>(&v).ok())
            .filter(|v| v.iter().all(|n| n.is_finite()) && v[2] > 0. && v[3] > 0.)
            .map(|[x, y, w, h]| Rect::new(x, y, w, h));
        Self {
            preferred,
            ..Self::default()
        }
    }

    fn minimum(&self) -> (f32, f32) {
        (MIN.0.min(self.screen.w), MIN.1.min(self.screen.h))
    }

    pub(super) fn layout(&mut self, (sw, sh): (f32, f32)) -> Rect {
        let screen = Rect::new(0., 0., sw, sh);
        if self.screen != screen {
            self.drag = None;
            self.screen = screen;
        }
        if self.drag.is_none() {
            let w = (sw - 24.).min(1050.);
            let h = (sh - 24.).min(705.);
            let default = Rect::new((sw - w) * 0.5, (sh - h) * 0.5, w, h);
            self.area =
                win_clamp::inside(self.preferred.unwrap_or(default), screen, self.minimum());
        }
        self.area
    }

    fn handle(&self, (x, y): (f32, f32)) -> Option<u8> {
        let r = self.area;
        if r.is_empty() {
            return None;
        }
        if let Some((_, edges)) = views::frame_edges(r)
            .into_iter()
            .rev()
            .find(|(z, _)| z.contains(x, y))
        {
            return Some(edges);
        }
        // Include the visible bottom-right grip and exclude the header buttons.
        if Rect::new(r.right() - 21., r.bottom() - 21., 21., 21.).contains(x, y) {
            return Some(EDGE_R | EDGE_B);
        }
        Rect::new(r.x, r.y, r.w - 216., 46.)
            .contains(x, y)
            .then_some(0)
    }

    pub(super) fn begin(&mut self, pointer: (f32, f32)) -> bool {
        let Some(edges) = self.handle(pointer) else {
            return false;
        };
        self.drag = Some(Drag {
            edges,
            pointer,
            start: self.area,
        });
        true
    }

    pub(super) fn motion(&mut self, (x, y): (f32, f32)) -> bool {
        let Some(Drag {
            edges,
            pointer,
            start,
        }) = self.drag
        else {
            return false;
        };
        let (dx, dy) = (x - pointer.0, y - pointer.1);
        let (mw, mh) = self.minimum();
        let mut r = start;
        if edges == 0 {
            r.x += dx;
            r.y += dy;
            r = win_clamp::inside(r, self.screen, (mw, mh));
        } else {
            if edges & EDGE_L != 0 {
                r.x = (start.x + dx).max(0.).min((start.right() - mw).max(0.));
                r.w = start.right() - r.x;
            }
            if edges & EDGE_R != 0 {
                r.w = (start.w + dx).max(mw).min(self.screen.w - start.x);
            }
            if edges & EDGE_T != 0 {
                r.y = (start.y + dy).max(0.).min((start.bottom() - mh).max(0.));
                r.h = start.bottom() - r.y;
            }
            if edges & EDGE_B != 0 {
                r.h = (start.h + dy).max(mh).min(self.screen.h - start.y);
            }
        }
        self.area = r;
        true
    }

    pub(super) fn finish(&mut self, cancel: bool) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        if cancel {
            self.area = drag.start;
        } else if self.area != drag.start {
            let r = self.area;
            self.preferred = Some(r);
            if let Ok(value) = serde_json::to_string(&[r.x, r.y, r.w, r.h]) {
                settings_file::write(KEY, &value);
            }
        }
        true
    }

    pub(super) fn grips(&self, c: &mut Canvas) {
        let r = self.area;
        let ink = if self.drag.is_some() { BLUE } else { SUB };
        for i in 0..5 {
            for j in 0..2 {
                c.fill_rrect(
                    Rect::new(
                        r.cx() - 13. + i as f32 * 6.,
                        r.y + 21. + j as f32 * 6.,
                        2.5,
                        2.5,
                    ),
                    1.,
                    ink,
                );
            }
        }
        for d in [10., 15., 20.] {
            c.line(
                r.right() - d,
                r.bottom() - 5.,
                r.right() - 5.,
                r.bottom() - d,
                1.5,
                ink,
            );
        }
    }
}

impl Panel {
    pub(crate) fn cursor(&self, mouse: (f32, f32)) -> Cursor {
        if let Some(d) = self.window.drag {
            return if d.edges == 0 {
                Cursor::Playlist(PlTool::Draw, GRABBING)
            } else {
                Cursor::resize(d.edges)
            };
        }
        if self.drag.is_some() || self.canvas.is_moving() {
            return Cursor::Playlist(PlTool::Draw, GRABBING);
        }
        match self.window.handle(mouse) {
            Some(0) => Cursor::Playlist(PlTool::Draw, GRAB),
            Some(e) => Cursor::resize(e),
            None => Cursor::Default,
        }
    }

    pub(crate) fn moving_window(&self) -> bool {
        self.window.drag.is_some()
    }
    pub(crate) fn cancel_window_drag(&mut self) {
        self.window.finish(true);
    }
}
