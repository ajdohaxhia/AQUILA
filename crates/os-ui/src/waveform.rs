// SPDX-License-Identifier: GPL-3.0-or-later
//! Coverage for the Playlist's snapped, two-sided waveform envelopes only.
//! Follow tiny-skia 0.11.4's fixed-point step and four subrows per pixel.
//! The last full subrow contributes 63 instead of 64. Partials contribute
//! 16 per quarter pixel. Use tiny-skia for ambiguous ties, clipping or
//! expensive jagged input. All blending and mask caching stay in Canvas.
//
// Rasterization conventions adapted from tiny-skia (BSD-3-Clause).
// Copyright (c) 2011 Google Inc. All rights reserved.
// Copyright (c) 2020 Yevhenii Reizner All rights reserved.
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are
// met:
//
//   * Redistributions of source code must retain the above copyright
//     notice, this list of conditions and the following disclaimer.
//
//   * Redistributions in binary form must reproduce the above copyright
//     notice, this list of conditions and the following disclaimer in
//     the documentation and/or other materials provided with the
//     distribution.
//
//   * Neither the name of the copyright holder nor the names of its
//     contributors may be used to endorse or promote products derived
//     from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
// "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
// LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
// A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
// OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
// LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
// DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
// THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
// (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
// OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use tiny_skia::Path;

fn add(row: &mut [u8], start: u16, stop: u16, weight: u8) {
    if start == stop {
        return;
    }
    let (a, b) = (usize::from(start), usize::from(stop));
    let (mut l, r) = (a / 4, b / 4);
    if l == r {
        row[l] = row[l].saturating_add(((b - a) * 16) as u8);
        return;
    }
    if a & 3 != 0 {
        row[l] = row[l].saturating_add(((4 - (a & 3)) * 16) as u8);
        l += 1;
    }
    for p in &mut row[l..r] {
        *p = p.saturating_add(weight);
    }
    if b & 3 != 0 {
        row[r] = row[r].saturating_add(((b & 3) * 16) as u8);
    }
}
pub(super) fn coverage(path: &Path, w: usize, h: usize) -> Option<Vec<u8>> {
    use tiny_skia::PathSegment::*;
    if w < 2 || h < 2 || w > 8191 || h > 8191 || w * h > 1 << 20 {
        return None;
    }
    let pts = path.points();
    if pts.len() < 128 || path.verbs().len() != pts.len() + 1 {
        return None;
    }
    let bounds = path.bounds();
    if bounds.left() < 0.
        || bounds.top() < 0.
        || bounds.right() > w as f32
        || bounds.bottom() > h as f32
    {
        return None;
    }
    // Reject extremely jagged input before allocating variable-sized lists.
    let mut budget = (w * 16 + 8192).min(160000);
    let mut prev = ((pts.last()?.y * 256.) as i32 + 32) >> 6;
    for q in pts {
        let next = ((q.y * 256.) as i32 + 32) >> 6;
        budget = budget.checked_sub(next.abs_diff(prev) as usize)?;
        prev = next;
    }
    // A subscanline holds ordered intersections instead of moving a large general-purpose edge.
    if !path.segments().enumerate().all(|(i, v)| match v {
        MoveTo(_) => i == 0,
        LineTo(_) => i > 0 && i < pts.len(),
        Close => i == pts.len(),
        _ => false,
    }) {
        return None;
    }
    // Pack x, tie-breaking order, and winding direction into one sortable key.
    let mut rows = vec![Vec::<u64>::new(); h * 4];
    let mut p = pts.first()?;
    for (index, q) in pts[1..].iter().chain(pts.first()).enumerate() {
        let (a, b, dir) = if p.y > q.y {
            (q, p, 1u32)
        } else {
            (p, q, 0u32)
        };
        p = q;
        let y = (a.y * 256.) as i32;
        let y1 = (b.y * 256.) as i32;
        let first = (y + 32) >> 6;
        let end = (y1 + 32) >> 6;
        if first == end {
            continue;
        }
        let x = (a.x * 256.) as i32;
        let dx = (b.x * 256.) as i32 - x;
        let step = i32::try_from((i64::from(dx) << 16) / i64::from(y1 - y)).ok()?;
        let inc = ((i64::from(step) * i64::from(first * 64 + 32 - y)) >> 16) as i32;
        let mut at = (x + inc).checked_mul(1024)?;
        // Tied survivors sort by previous x, tied new edges by source order.
        // A mixed tie depends on the scanline insertion cursor, so guard it below.
        let mut rank = 0x80000000u32.checked_add(u32::try_from(index).ok()?)?;
        for bucket in rows.get_mut(first as usize..end as usize)? {
            let col = (at.checked_add(32768)?) >> 16;
            if col < 0 || col as usize > w * 4 {
                return None;
            }
            if at < 0 {
                return None;
            }
            bucket.push(((at as u64) << 33) + (u64::from(rank) << 1) + u64::from(dir));
            rank = at as u32;
            at = at.wrapping_add(step);
        }
    }
    let mut out = vec![0u8; w * h];
    for (i, bucket) in rows.iter_mut().enumerate() {
        if bucket.is_empty() {
            continue;
        }
        let y = i / 4;
        let row = &mut out[y * w..(y + 1) * w];
        let value = if i % 4 == 3 { 63 } else { 64 };
        if !bucket.is_sorted() {
            bucket.sort_unstable();
        }
        let mut winding = 0i32;
        let mut left = 0u16;
        let mut previous = None;
        for &v in bucket.iter() {
            let col = (((v >> 33) + 32768) >> 16) as u16;
            // A tie inside a pixel on the fourth subrow depends on the stable edge ordering.
            if value == 63
                && col % 4 != 0
                && previous.is_some_and(|last: u64| {
                    last >> 1 == v >> 1
                        || (last >> 33 == v >> 33 && ((last ^ v) & (1u64 << 32)) != 0)
                })
            {
                return None;
            }
            previous = Some(v);
            if winding == 0 {
                left = col;
            }
            winding += if v & 1 == 1 { 1 } else { -1 };
            if winding == 0 {
                add(row, left, col, value);
            }
        }
        if winding != 0 {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::{FillRule, Mask, PathBuilder, Transform};
    fn seed(s: &mut u32) -> f32 {
        *s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        (*s >> 8) as f32 / 16777216.
    }
    fn make(w: usize, h: usize, style: usize, id: u32) -> Path {
        let mut s = id;
        let mid = h as f32 * 0.5;
        let scale = mid - 1.6;
        let mut top = Vec::new();
        let mut bottom = Vec::new();
        let quant = |v: f32| (v * 64.).round() / 64.;
        let dx = quant(seed(&mut s) * 0.875);
        let push = |pts: &mut Vec<(f32, f32)>, x: f32, y: f32| {
            let n = pts.len();
            if n >= 2 && pts[n - 1].1 == y && pts[n - 2].1 == y {
                pts[n - 1].0 = x;
            } else {
                pts.push((x, y));
            }
        };
        for i in 0..w - 3 {
            let x = i as f32 + 1. + dx;
            let frac = i as f32 / (w - 3) as f32;
            let z = 0.18
                + 0.68
                    * ((i as f32 * 12000. / (w as f32) + id as f32 * 11.) * 0.013)
                        .sin()
                        .abs();
            let (hi, lo) = match style {
                0 => (z, -z),
                1 => (seed(&mut s), -seed(&mut s)),
                2 => {
                    let v = 0.87 * (x * 0.137).sin();
                    (v + 0.04, v - 0.04)
                }
                3 => (z * frac * frac, -z * (1. - frac)),
                4 => {
                    let v = (x * 0.35).sin() * 0.8;
                    (v, v)
                }
                5 => {
                    let v = seed(&mut s) * 1.6 - 0.8;
                    (v + 0.1, v - 0.1)
                }
                6 => {
                    let v = if i % 8 < 4 { 0.20 } else { 0.95 };
                    (v, -v)
                }
                7 => {
                    let r = (w - 4 - i) as f32;
                    let v = 0.18
                        + 0.68
                            * ((r * 12000. / w as f32 + id as f32 * 11.) * 0.013)
                                .sin()
                                .abs();
                    (v * 0.9, -v)
                }
                8 => {
                    let v = (z * 1.6).min(1.0);
                    (v, -v)
                }
                9 => {
                    let v = if i % 32 < 16 { 0.0 } else { 0.83 };
                    (v, -v)
                }
                10 => (0., 0.),
                _ => (0.95, -0.95),
            };
            let mut a = mid - hi * scale;
            let mut b = mid - lo * scale;
            if b - a < 0.7 {
                let v = (a + b) * 0.5;
                a = v - 0.35;
                b = v + 0.35;
            }
            a = quant(a);
            b = quant(b);
            if i == 0 {
                push(&mut top, x - 0.5, a);
                push(&mut bottom, x - 0.5, b);
            }
            push(&mut top, x, a);
            push(&mut bottom, x, b);
            if i == w - 4 {
                push(&mut top, x + 0.5, a);
                push(&mut bottom, x + 0.5, b);
            }
        }
        let mut pb = PathBuilder::new();
        pb.move_to(top[0].0, top[0].1);
        for &(x, y) in top.iter().skip(1).chain(bottom.iter().rev()) {
            pb.line_to(x, y);
        }
        pb.close();
        pb.finish().unwrap()
    }

    #[test]
    fn waveform_masks_match_reference_including_fades_reverse_and_clipping() {
        let mut fast = 0;
        let mut fallback = 0;
        for id in 0..400u32 {
            let w = 160 + (id as usize * 53) % 1201;
            let h = 8 + ((id as usize * 19) % 103);
            let path = make(w, h, id as usize % 10, id);
            if let Some(actual) = coverage(&path, w, h) {
                let mut mask = Mask::new(w as u32, h as u32).unwrap();
                mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
                assert!(actual == mask.data(), "waveform {id} differs");
                fast += 1;
            } else {
                fallback += 1;
            }
        }
        assert!(fast > 100 && fallback > 0);
        let path = make(256, 48, 0, 1);
        assert!(coverage(&path, 128, 48).is_none());
        assert!(coverage(&path, 8192, 48).is_none());
        assert!(coverage(&path, 512, 3000).is_none());
    }

    #[test]
    fn waveform_canvas_matches_general_fill_on_transparent_and_opaque_surfaces() {
        use crate::{Canvas, Color};
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for id in 0..40 {
                let outline: Vec<_> = make(420, 48, id as usize % 10, id)
                    .points()
                    .iter()
                    .map(|p| (p.x + 0.25, p.y + 1.75))
                    .collect();
                for alpha in [0, 121, 255] {
                    let mut a = Canvas::new(900, 110, scale).unwrap();
                    let mut b = Canvas::new(900, 110, scale).unwrap();
                    let ink = Color {
                        r: 231,
                        g: 108,
                        b: 21,
                        a: if id % 2 == 0 { 157 } else { 255 },
                    };
                    for c in [&mut a, &mut b] {
                        c.pixmap
                            .data_mut()
                            .chunks_exact_mut(4)
                            .for_each(|p| p.copy_from_slice(&[0, 0, 0, alpha]));
                    }
                    a.fill_polygon(&outline, ink);
                    b.fill_waveform(&outline, ink);
                    assert!(
                        a.pixmap.data() == b.pixmap.data(),
                        "waveform {id}, scale {scale}, alpha {alpha}"
                    );
                }
            }
        }
    }
}
