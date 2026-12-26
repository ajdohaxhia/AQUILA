// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! How the instruments look from the side, and where a mallet comes to them. Half a drawing's width is 1, its middle is
//! nothing, and down is more.

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::bars::{ALL, Shape};

pub type Point = (f32, f32);

#[derive(Default)]
pub struct Drawing { pub faces: Vec<Vec<Point>>, pub lines: Vec<Vec<Point>>, pub dots: Vec<Point> }

/// Where the cords of a bar go through it: there it does not move.
const CORD: f32 = 0.552;

fn round(x: f32, y: f32, rx: f32, ry: f32, turns: f32) -> Vec<Point> {
    (0..=48).map(|k| { let (s, c) = (TAU * turns * k as f32 / 48.0).sin_cos(); (x + rx * c, y + ry * s) }).collect()
}

fn frame(x: f32, y: f32, w: f32, h: f32) -> Vec<Point> { vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)] }

/// A bar from its top, cut out below by `deep` over `wide` on either side of its middle.
fn bar(top: f32, thick: f32, deep: f32, wide: f32, slant: f32) -> Vec<Point> {
    let under = (0..=60).rev().map(|k| {
        let x = k as f32 / 30.0 - 1.0;
        (x, top + thick - if x.abs() < wide { deep * (FRAC_PI_2 * x / wide).cos().powi(2) } else { 0.0 })
    });
    [(slant - 1.0, top), (1.0 - slant, top)].into_iter().chain(under).collect()
}

/// A half, bent smoothly through its points, and what mirrors it.
fn both(half: &[Point]) -> Vec<Point> {
    let at = |k: isize| half[k.clamp(0, half.len() as isize - 1) as usize];
    let mut side = Vec::new();
    for k in 0..half.len() as isize - 1 {
        let (a, b, c, d) = (at(k - 1), at(k), at(k + 1), at(k + 2));
        for n in 0..6 {
            let t = n as f32 / 6.0;
            let bend = |a: f32, b: f32, c: f32, d: f32| b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)));
            side.push((bend(a.0, b.0, c.0, d.0), bend(a.1, b.1, c.1, d.1)));
        }
    }
    side.push(at(half.len() as isize - 1));
    side.iter().copied().chain(side.iter().rev().map(|(x, y)| (-x, *y))).collect()
}

pub fn drawing(bars: usize) -> Drawing {
    let cords = |y: f32| vec![(-CORD, y), (CORD, y)];
    let plain = |face: Vec<Point>, y: f32| Drawing { faces: vec![face], dots: cords(y), ..Drawing::default() };
    match ALL[bars.min(ALL.len() - 1)].name {
        "Marimba" => plain(bar(-0.14, 0.3, 0.2, 0.66, 0.0), -0.02),
        "Xylophone" => plain(bar(-0.14, 0.32, 0.13, 0.46, 0.0), 0.0),
        "Vibraphone" => plain(bar(-0.12, 0.17, 0.1, 0.6, 0.0), -0.035),
        "Glockenspiel" => plain(bar(-0.12, 0.19, 0.0, 0.5, 0.0), -0.025),
        "Metallophone" => plain(bar(-0.14, 0.2, 0.0, 0.5, 0.13), -0.06),
        "Celesta" => Drawing { faces: vec![bar(-0.1, 0.11, 0.0, 0.5, 0.0), frame(-CORD - 0.08, 0.01, 0.16, 0.12), frame(CORD - 0.08, 0.01, 0.16, 0.12)], ..Drawing::default() },
        "Log drum" => Drawing {
            faces: vec![frame(-1.0, -0.16, 2.0, 0.54)], lines: vec![vec![(-0.86, -0.04), (0.5, -0.04), (0.5, -0.16)], vec![(0.58, -0.16), (0.58, -0.04), (0.86, -0.04)]], dots: vec![],
        },
        "Thumb piano" => Drawing {
            faces: vec![frame(-1.0, 0.16, 2.0, 0.24), frame(-0.5, 0.02, 0.12, 0.14)], lines: vec![vec![(-0.86, 0.1), (-0.44, 0.0), (0.0, -0.06), (0.45, -0.14), (0.9, -0.26)]], dots: vec![(0.62, 0.28)],
        },
        "Tubular bells" => Drawing { faces: vec![frame(-1.0, -0.13, 1.86, 0.24), frame(0.86, -0.17, 0.14, 0.32), round(-1.0, -0.01, 0.045, 0.12, 1.0)], ..Drawing::default() },
        "Church bell" => {
            let half = [(0.0, -0.52), (0.12, -0.52), (0.26, -0.48), (0.34, -0.38), (0.375, -0.22), (0.4, -0.05), (0.44, 0.1), (0.52, 0.24), (0.63, 0.35), (0.72, 0.42), (0.72, 0.48)];
            Drawing { faces: vec![both(&half)], lines: vec![vec![(-0.655, 0.37), (0.655, 0.37)]], dots: vec![] }
        }
        "Singing bowl" => Drawing {
            faces: vec![round(0.0, -0.24, 0.76, 0.62, 0.5), vec![(-0.42, 0.38), (0.42, 0.38), (0.5, 0.46), (0.42, 0.53), (-0.42, 0.53), (-0.5, 0.46)]],
            lines: vec![vec![(-0.755, -0.17), (0.755, -0.17)]], dots: vec![],
        },
        "Gong" => Drawing {
            faces: vec![round(0.0, 0.0, 0.52, 0.52, 1.0), round(0.0, 0.0, 0.15, 0.15, 1.0)],
            lines: vec![round(0.0, 0.0, 0.43, 0.43, 1.0), vec![(-0.2, -0.48), (-0.3, -0.66)], vec![(0.2, -0.48), (0.3, -0.66)]], dots: vec![],
        },
        "Steel pan" => {
            let mut side = round(0.0, -0.2, 0.9, 0.19, -0.5);
            side.reverse();
            side.extend(round(0.0, 0.24, 0.86, 0.16, 0.5));
            let notes = [(-0.42, -0.19, 0.23, 0.07), (0.42, -0.19, 0.23, 0.07), (0.0, -0.12, 0.22, 0.065), (0.0, -0.285, 0.2, 0.05), (0.0, -0.2, 0.9, 0.19)];
            Drawing { faces: vec![side], lines: notes.map(|(x, y, rx, ry)| round(x, y, rx, ry, 1.0)).to_vec(), dots: vec![] }
        }
        _ => {
            let half = [(0.33, -0.56), (0.375, -0.38), (0.37, -0.2), (0.29, -0.03), (0.13, 0.09), (0.035, 0.16), (0.03, 0.42), (0.08, 0.47), (0.33, 0.53)];
            Drawing { faces: vec![both(&half)], lines: vec![round(0.0, -0.56, 0.33, 0.035, 1.0)], dots: vec![] }
        }
    }
}

/// Where a mallet meets it at `place`, and the direction it comes from.
pub fn contact(bars: usize, place: f32) -> (Point, Point) {
    let p = place;
    match ALL[bars.min(ALL.len() - 1)].name {
        "Marimba" | "Xylophone" => ((p, -0.14), (0.0, -1.0)),
        "Vibraphone" | "Glockenspiel" => ((p, -0.12), (0.0, -1.0)),
        "Celesta" => ((p, -0.1), (0.0, -1.0)),
        "Metallophone" => ((0.87 * p, -0.14), (0.0, -1.0)),
        "Log drum" => ((0.44 - 0.62 * p, -0.16), (0.0, -1.0)),
        "Thumb piano" => ((0.86 - 0.6 * p, 0.12 * p - 0.25), (0.0, -1.0)),
        "Tubular bells" => ((0.93 - 0.62 * p, if p < 0.12 { -0.17 } else { -0.13 }), (0.0, -1.0)),
        "Church bell" => ((0.405 + 0.26 * p.powf(1.3), 0.38 * p - 0.02), (0.86, -0.5)),
        "Singing bowl" => ((0.6 + 0.155 * p, 0.14 - 0.34 * p), (0.9, -0.43)),
        "Gong" => ((0.47 * p, -0.02), (0.5, -0.86)),
        "Steel pan" => ((0.02 + 0.72 * p, -0.13 - 0.04 * p), (0.35, -0.94)),
        _ => ((0.372 - 0.03 * p, -0.2 - 0.32 * p), (0.93, -0.37)),
    }
}

/// A point of it while it swings by `far`; `line`: it belongs to a line and not to a face.
pub fn swung(bars: usize, (x, y): Point, far: f32, line: bool) -> Point {
    match ALL[bars.min(ALL.len() - 1)].shape {
        Shape::Free => (x, y + far * (FRAC_PI_2 * x / CORD).cos()),
        Shape::Tube => (x, y + 0.6 * far * (4.0 * FRAC_PI_2 * x).cos()),
        // Its tongue alone moves, the more the nearer to the tip.
        Shape::Tongue => (x, if line { y + 1.4 * far * ((x + 0.44).max(0.0) / 1.3).powi(2) } else { y }),
        Shape::Round => (x * (1.0 + 0.6 * far), y),
    }
}
