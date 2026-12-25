// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Adapt foreign editor pixel layouts to the same display transform as a stock Canvas.
use std::cell::RefCell;
use os_theme::design::StockEditorLook;

/// A native editor owns this surface, including row padding and alpha.
pub fn graphite_native(data: &mut [u8], width: usize, stride: usize, bgra: bool) {
    let palette = os_theme::current();
    map_native(data, width, stride, bgra, |pixel| os_theme::graphite::pixel(pixel, palette.accent, palette.toolbar));
}

pub fn aero_native(data: &mut [u8], width: usize, stride: usize, bgra: bool) {
    map_native(data, width, stride, bgra, os_theme::fl_aero::editor_pixel);
}

pub fn clear_native(data: &mut [u8], width: usize, stride: usize, bgra: bool) {
    map_native(data, width, stride, bgra, os_theme::ml_clear::editor_pixel);
}

pub fn smooth_native(data: &mut [u8], width: usize, stride: usize, bgra: bool) {
    map_native(data, width, stride, bgra, os_theme::ml_smooth::editor_pixel);
}

/// Stock editor transforms depend only on straight RGB. Flat panels, text and
/// controls reuse colors frequently. Keep the table local to one presentation
/// so changing palettes never requires invalidation or synchronization.
pub(super) fn cached_rgb(map: impl Fn([u8; 4]) -> [u8; 3]) -> impl FnMut([u8; 4]) -> [u8; 3] {
    let mut entries = [(u32::MAX, [0; 3]); 512];
    move |pixel: [u8; 4]| {
        let key = u32::from_be_bytes([0, pixel[0], pixel[1], pixel[2]]);
        let slot = &mut entries[(key.wrapping_mul(0x9E37_79B9) >> 23) as usize];
        if slot.0 != key {
            *slot = (key, map(pixel));
        }
        slot.1
    }
}

fn map_native(data: &mut [u8], width: usize, stride: usize, bgra: bool, map: impl Fn([u8; 4]) -> [u8; 3]) {
    let mut map = cached_rgb(map);
    for row in data.chunks_exact_mut(stride) {
        for p in row[..4 * width].as_chunks_mut::<4>().0 {
            let [r, g, b, a] = *p;
            let source = if bgra { [b, g, r, a] } else { *p };
            if a == 0 { continue; }
            let straight = |c: u8| ((u32::from(c) * 255 + u32::from(a)/2) / u32::from(a)).min(255) as u8;
            let source = if a == 255 { source } else { [straight(source[0]),straight(source[1]),straight(source[2]),a] };
            let rgb = map(source);
            let [r,g,b] = if a == 255 { rgb } else { rgb.map(|c| ((u32::from(c)*u32::from(a)+127)/255) as u8) };
            *p = if bgra { [b, g, r, a] } else { [r, g, b, a] };
        }
    }
}

thread_local! {
    static SCRATCH: RefCell<(Vec<[u8; 4]>, Vec<u32>)> = RefCell::new((Vec::new(), Vec::new()));
}

pub fn stock_pixels(data: &mut [u8], width: usize, height: usize, stride: usize, scale: f32,
                    bgra: bool, bottom_up: bool, look: StockEditorLook) {
    SCRATCH.with_borrow_mut(|(source, result)| {
        source.resize(width * height, [0; 4]);
        result.resize(width * height, 0);
        let rows = |y| if bottom_up { height - 1 - y } else { y };
        for (y, line) in data.chunks_exact(stride).enumerate() {
            let start = rows(y) * width;
            for (dst, p) in source[start..start + width].iter_mut().zip(line.chunks_exact(4)) {
                *dst = if bgra { [p[2], p[1], p[0], p[3]] } else { [p[0], p[1], p[2], p[3]] };
            }
        }
        super::bloom::present_stock_rgba(source, result, width, height, scale, look);
        for (y, line) in data.chunks_exact_mut(stride).enumerate() {
            let start = rows(y) * width;
            for (rgb, p) in result[start..start + width].iter().zip(line.chunks_exact_mut(4)) {
                let [_, r, g, b] = rgb.to_be_bytes();
                let alpha = p[3];
                let channels = if bgra { [b,g,r] } else { [r,g,b] };
                p[..3].copy_from_slice(&channels.map(|v| v.min(alpha)));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_native_editor_colors_preserve_premultiplication_and_stride() {
        let width = 32;
        let stride = width * 4 + 7;
        for bgra in [false, true] {
            let mut input = vec![0x71; stride * 8];
            let mut expected = input.clone();
            for i in 0..256 {
                let offset = i / width * stride + i % width * 4;
                let alpha = i as u8;
                let pack = |[r, g, b]: [u8; 3]| {
                    if bgra { [b, g, r, alpha] } else { [r, g, b, alpha] }
                };
                // Every nonzero alpha recovers the same straight RGB.
                let source = pack([0, alpha, alpha]);
                input[offset..offset + 4].copy_from_slice(&source);
                let color = os_theme::ml_smooth::editor_pixel([0, 255, 255, alpha]);
                let scaled = color.map(|v| ((u32::from(v) * u32::from(alpha) + 127) / 255) as u8);
                expected[offset..offset + 4].copy_from_slice(&pack(scaled));
            }
            smooth_native(&mut input, width, stride, bgra);
            assert_eq!(input, expected);
        }
    }
}
