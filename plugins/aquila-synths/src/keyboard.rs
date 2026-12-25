// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The keys at the foot of an instrument's window: they show what sounds, and the mouse plays them.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

use os_ui::{Canvas, Color, Rect};

/// How much of the window they take.
pub const HEIGHT: f32 = 62.0;
/// C2 to C7.
const LOWEST: u8 = 36;
const WHITE: usize = 36;
const TONES: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];

/// What the window and the sound tell each other about the keys.
#[derive(Default)]
pub struct Keys {
    lit: [AtomicU64; 2],
    /// The presses so far, how hard the last one was and on which key, and whether it is still held.
    mouse: AtomicU32,
}

const HELD: u32 = 1 << 15;

impl Keys {
    pub fn show(&self, bits: [u64; 2]) { for (lit, bits) in self.lit.iter().zip(bits) { lit.store(bits, Relaxed); } }
    pub fn lit(&self, key: u8) -> bool { self.lit[usize::from(key >> 6 & 1)].load(Relaxed) >> (key & 63) & 1 == 1 }

    pub fn press(&self, key: u8, velocity: f32) {
        let hard = (velocity.clamp(0.0, 1.0) * 255.0) as u32 >> 1;
        let count = (self.mouse.load(Relaxed) >> 16).wrapping_add(1);
        // Seven bits each for the key and the velocity.
        self.mouse.store(count << 16 | HELD | hard << 7 | u32::from(key & 127), Relaxed);
    }

    /// Onto another key, if it is one.
    pub fn slide(&self, key: u8, velocity: f32) { if self.mouse.load(Relaxed) & 127 != u32::from(key) { self.press(key, velocity); } }
    pub fn held(&self) -> bool { self.mouse.load(Relaxed) & HELD != 0 }
    /// Whether one was held.
    pub fn release(&self) -> bool { self.mouse.fetch_and(!HELD, Relaxed) & HELD != 0 }

    /// The presses so far, the key and strength of the last one, and whether it is held.
    pub fn mouse(&self) -> (u16, u8, f32, bool) {
        let v = self.mouse.load(Relaxed);
        ((v >> 16) as u16, (v & 127) as u8, (v >> 7 & 127) as f32 / 127.0, v & HELD != 0)
    }
}

fn place((w, h): (u32, u32)) -> Rect { Rect::new(0.0, h as f32 - HEIGHT, w as f32, HEIGHT) }

/// The key's place, and whether it is a black one.
fn face(size: (u32, u32), key: u8) -> (Rect, bool) {
    let r = place(size);
    let each = r.w / WHITE as f32;
    let (octave, tone) = (usize::from((key - LOWEST) / 12), (key - LOWEST) % 12);
    let white = TONES.iter().rposition(|t| *t <= tone).unwrap_or(0);
    let x = r.x + (octave * 7 + white) as f32 * each;
    if TONES[white] == tone { return (Rect::new(x, r.y, each, r.h), false); }
    // Off the middle, as on a piano.
    let lean = match tone { 1 | 6 => -0.08, 3 | 10 => 0.08, _ => 0.0 };
    (Rect::new(x + each * (0.7 + lean), r.y, each * 0.6, r.h * 0.6), true)
}

pub fn key_at(size: (u32, u32), x: f32, y: f32) -> Option<(u8, f32)> {
    if !place(size).contains(x, y) { return None; }
    let last = LOWEST + 60;
    let of = |black: bool| (LOWEST..=last).filter_map(|key| Some(face(size, key)).filter(|(r, b)| *b == black && r.contains(x, y)).map(|(r, _)| (key, r))).next();
    let (key, r) = of(true).or_else(|| of(false))?;
    // Harder towards the front.
    Some((key, (0.35 + 0.65 * (y - r.y) / r.h).clamp(0.0, 1.0)))
}

pub fn draw(c: &mut Canvas, size: (u32, u32), keys: &Keys, accent: Color) {
    let r = place(size);
    c.fill_rect(r, Color::rgb(0x0f1013));
    let last = LOWEST + 60;
    for black in [false, true] {
        for key in LOWEST..=last {
            let (r, b) = face(size, key);
            if b != black { continue; }
            let lit = keys.lit(key);
            if black {
                c.fill_rrect(Rect::new(r.x, r.y - 3.0, r.w, r.h + 3.0), 2.5, Color::rgb(0x0f1013));
                c.fill_rrect(Rect::new(r.x + 1.0, r.y - 3.0, r.w - 2.0, r.h + 1.0), 2.0, if lit { accent } else { Color::rgb(0x2b2d33) });
            } else {
                c.fill_rrect(Rect::new(r.x + 0.5, r.y - 3.0, r.w - 1.0, r.h + 1.5), 2.5, if lit { accent } else { Color::rgb(0xe4e5e9) });
            }
        }
    }
    c.fill_rect(Rect::new(r.x, r.y - 3.0, r.w, 3.0), Color::rgb(0x0f1013));
}
