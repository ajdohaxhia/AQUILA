// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Shared 3036 materials for Canvas, native and egui stock editors.
use crate::{Color, design::StockEditorLook};
use std::{cell::RefCell, sync::Arc};

// Authored stock editors use everything from palette widgets to painted bitmaps. Map their
// final material by brightness and source hue so the same controls and fonts stay legible.
pub struct StockMaterials {
    ramps: [[[u8; 3]; 256]; 4],
    header: u8,
}

impl StockMaterials {
    /// Rebuild the color ramps only when this UI thread sees a new 3036 look.
    pub fn for_look(look: StockEditorLook) -> Arc<Self> {
        Self::with_look(look, Arc::clone)
    }

    pub(crate) fn with_look<R>(look: StockEditorLook, f: impl FnOnce(&Arc<Self>) -> R) -> R {
        thread_local! {
            static CACHE: RefCell<Option<(StockEditorLook, Arc<StockMaterials>)>> = const { RefCell::new(None) };
        }
        CACHE.with_borrow_mut(|cache| {
            if let Some((previous, materials)) = cache
                && *previous == look
            {
                return f(materials);
            }
            let (_, materials) = cache.insert((look, Arc::new(Self::new(look))));
            f(materials)
        })
    }

    fn new(look: StockEditorLook) -> Self {
        let p = crate::design::neon_with_inks(look.inks);
        // Match authored wells, panels, buttons and captions to the workspace.
        // Interpolate between them to keep knob bevels and text coverage continuous.
        let stops = [
            (0, Color::rgb(0x040207)),
            (24, p.workspace),
            (31, p.time_panel),
            (43, p.window_body),
            (51, p.window_title),
            (70, p.button),
            (92, p.step_b),
            (128, p.grid_bar.mix(p.ruler_text, 0.39)),
            (175, p.ruler_text),
            (230, p.text),
            (255, Color::rgb(0xffffff)),
        ];
        let mut ramps = [[[0; 3]; 256]; 4];
        for pair in stops.windows(2) {
            let [(from, low), (to, high)] = [pair[0], pair[1]];
            for level in from..=to {
                let c = low.mix(high, (level - from) as f32 / (to - from) as f32);
                ramps[3][level] = [c.r, c.g, c.b];
            }
        }
        for (ramp, ink) in ramps.iter_mut().zip(look.inks) {
            for (level, pixel) in ramp.iter_mut().enumerate() {
                *pixel = [ink.r, ink.g, ink.b]
                    .map(|v| ((level as u32 * u32::from(v) + 127) / 255) as u8);
            }
        }
        Self {
            ramps,
            header: look.background.headers.min(100) * 2 / 5,
        }
    }

    pub fn pixel(&self, p: [u8; 4], top: bool) -> [u8; 4] {
        let [r, g, b, _] = p;
        let peak = r.max(g).max(b);
        let low = r.min(g).min(b);
        let chroma = u32::from(peak - low);
        let neutral = self.ramps[3][peak as usize];
        // Ignore the blue-grey cast of the original metal faceplates.
        let chroma = chroma.saturating_sub(18) * 255 / 237;
        let extra = if top {
            u32::from(self.header) * u32::from(128u8.saturating_sub(peak)) / 128
        } else {
            0
        };
        let mut out = p;
        // Crossfade hue families through antialiased boundaries. The stock blue used for
        // active controls belongs with cyan, while deep blues and purples use structure.
        let green = u32::from(g - low);
        let blue = u32::from(b - low);
        let cyan_blue = blue.min(2 * green);
        let weights = [green + cyan_blue, blue - cyan_blue, u32::from(r - low)];
        let total = weights.iter().sum::<u32>();
        for k in 0..3 {
            let paper = u32::from(neutral[k]);
            let value = if total == 0 {
                paper
            } else {
                let ink = weights
                    .iter()
                    .zip(&self.ramps)
                    .map(|(w, ramp)| w * u32::from(ramp[peak as usize][k]))
                    .sum::<u32>()
                    / total;
                let signal = (ink * 7 + u32::from(p[k])) / 8;
                // Preserve the neutral portion of the source. Pastel lettering and the
                // inside edge of a white label must not turn into saturated light.
                (signal * chroma + paper * (u32::from(peak) - chroma)) / u32::from(peak)
            };
            out[k] = (value + extra).min(255) as u8;
        }
        out
    }
}

// Grade the presented shadows after extracting their light. Background lift must not
// create new bloom emitters, nor feed back into damage redraw or scope history.
#[derive(Clone, Copy)]
pub struct ShadowGrade {
    gains: Option<[u16; 3]>,
    lift: u16,
}

impl ShadowGrade {
    pub fn new(bg: crate::design::NeonBackground) -> Option<Self> {
        if bg.tint.is_none() && bg.brightness == 0 {
            return None;
        }
        let gains = bg.tint.map(|color| {
            let channels = [color.r, color.g, color.b].map(u32::from);
            let mean = (channels[0] + channels[1] * 2 + channels[2]) / 4;
            channels.map(|v| ((v + 16) * 256 / (mean + 16)).min(640) as u16)
        });
        // A small floor lets a selected tint show up even on a pure black panel.
        let tint_floor = if gains.is_some() { 6 } else { 0 };
        let lift = u16::from(bg.brightness.min(100)) * 60 / 100 + tint_floor;
        Some(Self { gains, lift })
    }

    pub fn apply(self, mut p: [u8; 4]) -> [u8; 4] {
        let peak = p[0].max(p[1]).max(p[2]);
        if peak >= 128 {
            return p;
        }
        let weight = u32::from((128 - peak).min(64));
        let luma = (u32::from(p[0]) + 2 * u32::from(p[1]) + u32::from(p[2])) / 4;
        let lift = u32::from(self.lift);
        for k in 0..3 {
            let old = u32::from(p[k]);
            let lit = old + lift;
            let target = self.gains.map_or(lit, |gain| {
                // Keep some of the original channel colour underneath the chosen tint.
                (lit + 3 * ((luma + lift) * u32::from(gain[k]) / 256)) / 4
            });
            p[k] = ((old * (64 - weight) + target.min(255) * weight + 32) / 64) as u8;
        }
        p
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stock_neon_panels_follow_the_workspace_and_custom_inks() {
        for inks in [
            crate::design::NEON_INKS,
            [
                Color::rgb(0xffcc44),
                Color::rgb(0x349178),
                Color::rgb(0xf0845b),
            ],
        ] {
            let look = StockEditorLook {
                inks,
                glow: 40,
                spread: 50,
                background: Default::default(),
            };
            let ramp = StockMaterials::for_look(look);
            assert!(Arc::ptr_eq(&ramp, &StockMaterials::for_look(look)));
            let p = crate::design::neon_with_inks(inks);
            for (level, expected) in [
                (24, p.workspace),
                (43, p.window_body),
                (51, p.window_title),
                (70, p.button),
            ] {
                assert_eq!(
                    ramp.pixel([level, level, level, 255], false),
                    [expected.r, expected.g, expected.b, 255]
                );
            }
        }
    }
}
