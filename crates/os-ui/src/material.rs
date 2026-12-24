// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Device-size samples of immutable straight-alpha control artwork.
use super::{Canvas, Fx, Lru, Rect, taps};
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

/// A new material gets a new identity, even when replacing a custom colour
/// with another texture of the same dimensions at the same memory address.
pub struct Material {
    id: u64,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

#[derive(PartialEq, Eq, Hash)]
struct SampleKey {
    source: u64,
    width: usize,
    height: usize,
    offset: [u32; 2],
    step: [u32; 2],
}

type Samples = Vec<[f32; 4]>;
thread_local! {
    static FILTERED: RefCell<Lru<(SampleKey, Samples)>> = RefCell::new(Lru::new(8 << 20));
}

impl Material {
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        assert!(width > 0 && height > 0);
        assert_eq!(
            width.checked_mul(height).and_then(|n| n.checked_mul(4)),
            Some(rgba.len())
        );
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            width,
            height,
            rgba,
        }
    }

    // Keep the exact accumulation order and precision of Canvas::image_rgba.
    // The background is deliberately excluded. Pre-rounding a sampled pixel
    // would change the edges of a knob laid over a different strip colour.
    fn filter(&self, key: &SampleKey) -> Samples {
        let [dx, dy] = key.offset.map(f32::from_bits);
        let [fx, fy] = key.step.map(f32::from_bits);
        let xs: Vec<_> = (0..key.width)
            .map(|x| taps(x as f32 + 0.5 + dx, fx, self.width))
            .collect();
        let mut pixels = Vec::with_capacity(key.width * key.height);
        for y in 0..key.height {
            let ty = taps(y as f32 + 0.5 + dy, fy, self.height);
            for tx in &xs {
                let mut rgba = [0f32; 4];
                for &(sy, wy) in &ty {
                    for &(sx, wx) in tx {
                        let off = (sy * self.width + sx) * 4;
                        let a = self.rgba[off + 3] as f32 / 255.;
                        let weight = wx * wy;
                        for j in 0..3 {
                            rgba[j] += self.rgba[off + j] as f32 * a * weight;
                        }
                        rgba[3] += a * weight;
                    }
                }
                pixels.push(rgba);
            }
        }
        pixels
    }
}

impl Canvas {
    /// Like image_rgba, with a bounded cache for small repeatedly painted controls.
    pub fn material(&mut self, r: Rect, source: &Material) {
        let k = self.scale;
        let (left, top) = (r.x * k, r.y * k);
        let (x, y) = (left.round() as i32, top.round() as i32);
        let (right, bottom) = (
            (r.right() * k).round() as i32,
            (r.bottom() * k).round() as i32,
        );
        if !self.reaches(x, y, right, bottom) || x >= right || y >= bottom {
            return;
        }
        let (width, height) = ((right - x) as usize, (bottom - y) as usize);
        if width > 256 || height > 256 {
            return self.image_rgba(r, source.width, source.height, &source.rgba);
        }
        let key = SampleKey {
            source: source.id,
            width,
            height,
            offset: [(x as f32 - left).to_bits(), (y as f32 - top).to_bits()],
            step: [
                (source.width as f32 / (r.w * k).max(1.)).to_bits(),
                (source.height as f32 / (r.h * k).max(1.)).to_bits(),
            ],
        };
        let mut hash = Fx::default();
        key.hash(&mut hash);
        let hash = hash.finish();
        FILTERED.with_borrow_mut(|cache| {
            if let Some((old, pixels)) = cache.get(hash)
                && *old == key
            {
                self.paint_material(x, y, old, pixels);
                return;
            }
            let pixels = source.filter(&key);
            self.paint_material(x, y, &key, &pixels);
            let bytes = 128 + pixels.len() * size_of::<[f32; 4]>();
            cache.insert(hash, (key, pixels), bytes);
        });
    }

    fn paint_material(&mut self, x: i32, y: i32, key: &SampleKey, pixels: &Samples) {
        let stride = self.pixmap.width() as usize;
        for i in 0..self.clip_count() {
            let (left, top, right, bottom) = self.clip_at(i);
            let (x0, x1) = (x.max(left), (x + key.width as i32).min(right));
            let (y0, y1) = (y.max(top), (y + key.height as i32).min(bottom));
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            self.mark(x0, y0, x1, y1);
            let data = self.pixmap.data_mut();
            let len = (x1 - x0) as usize;
            for row in y0..y1 {
                let src = (row - y) as usize * key.width + (x0 - x) as usize;
                let dst = (row as usize * stride + x0 as usize) * 4;
                let out = data[dst..dst + len * 4].as_chunks_mut::<4>().0;
                for (d, rgba) in out.iter_mut().zip(&pixels[src..src + len]) {
                    let inv = 1. - rgba[3];
                    for j in 0..3 {
                        d[j] = (rgba[j] + d[j] as f32 * inv).round().clamp(0., 255.) as u8;
                    }
                    d[3] = (255. * rgba[3] + d[3] as f32 * inv).round().clamp(0., 255.) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn cached_material_matches_rgba_across_dpi_clips_and_colours() {
    let make = |n: usize, seed| {
        Material::new(
            n,
            n,
            (0..n * n * 4).map(|i| (i * 37 + seed) as u8).collect(),
        )
    };
    let materials = [
        make(192, 1usize),
        make(192, 9usize),
        make(96, 17usize),
        make(8, 24usize),
    ];
    for scale in [0.75, 1., 1.25, 1.5, 1.75, 2.] {
        let mut expected = Canvas::new(208, 134, scale).unwrap();
        let mut actual = Canvas::new(208, 134, scale).unwrap();
        for material in &materials {
            for clipped in [false, true] {
                for c in [&mut expected, &mut actual] {
                    c.begin_frame(None);
                    c.fill_rect(
                        Rect::new(0., 0., 320., 256.),
                        super::Color::rgb(if clipped { 0x986743 } else { 0x253142 }),
                    );
                    if clipped {
                        c.begin_region(&[
                            Rect::new(0., 1., 18., 36.),
                            Rect::new(39., 15., 64., 37.),
                        ]);
                        c.push_clip(Rect::new(3., 8., 87., 72.));
                    }
                }
                for r in [
                    Rect::new(-1.3, 10.1, 21., 21.),
                    Rect::new(34.85, 6.2, 22.3, 24.7),
                    Rect::new(62., 18., 22., 22.),
                    Rect::new(76.5, 18., 22., 22.),
                ] {
                    expected.image_rgba(r, material.width, material.height, &material.rgba);
                    actual.material(r, material);
                }
                assert!(
                    expected.pixmap.data() == actual.pixmap.data(),
                    "scale {scale}, clipped {clipped}"
                );
                assert_eq!(expected.take_drawn(), actual.take_drawn());
            }
        }
    }
}
