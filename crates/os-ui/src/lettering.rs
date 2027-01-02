// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA Studio: https://github.com/ajdohaxhia/AQUILA

//! Words as shapes, for pictures of any size: a cover is three thousand pixels wide, and its letters are as sharp there as
//! they are in a window. They are Barlow's, as far apart as its makers wanted each pair of them; what Barlow has no letters
//! for comes from Cuprum, and after that from Noto.

use swash::scale::ScaleContext;
use swash::shape::ShapeContext;
use swash::text::Script;
use swash::zeno::Verb;
use swash::FontRef;
use tiny_skia::{Path, PathBuilder};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hand { Bold, Regular, Narrow }

impl Hand {
    fn face(self) -> &'static [u8] {
        match self {
            Hand::Bold => include_bytes!("../fonts/Barlow/BarlowSemiCondensed-SemiBold.ttf"),
            Hand::Regular => include_bytes!("../fonts/Barlow/BarlowSemiCondensed-Regular.ttf"),
            Hand::Narrow => include_bytes!("../fonts/Barlow/BarlowCondensed-Medium.ttf"),
        }
    }
}

/// A line of letters. Its baseline begins at (0, 0) and goes to the right; above it `y` is negative.
#[derive(Clone, Debug)]
pub struct Line {
    pub path: Path,
    pub wide: f32,
    /// How high its capitals are.
    pub high: f32,
}

/// `size` is the em in pixels, `apart` how much of it is added between the letters. `None` where there is nothing to see.
pub fn line(words: &str, hand: Hand, size: f32, apart: f32) -> Option<Line> {
    let fonts: Vec<FontRef<'static>> = [hand.face(), crate::text::CUPRUM, crate::text::CJK].into_iter().filter_map(|face| FontRef::from_index(face, 0)).collect();
    let letters: Vec<(char, usize)> = words.chars().filter(|c| !c.is_control()).map(|c| (c, fonts.iter().position(|f| f.charmap().map(c) != 0).unwrap_or(0))).collect();
    let (mut shapes, mut sizes, mut path) = (ShapeContext::new(), ScaleContext::new(), PathBuilder::new());
    let (mut x, mut from) = (0.0f32, 0);
    while let Some(&(_, of)) = letters.get(from) {
        let run: String = letters[from..].iter().take_while(|l| l.1 == of).map(|l| l.0).collect();
        from += run.chars().count();
        let mut glyphs = Vec::new();
        let mut shaper = shapes.builder(fonts[of]).script(Script::Latin).size(size).build();
        shaper.add_str(&run);
        shaper.shape_with(|cluster| {
            for g in cluster.glyphs {
                glyphs.push((g.id, x + g.x, -g.y));
                x += g.advance;
            }
            x += apart * size;
        });
        let mut scaler = sizes.builder(fonts[of]).size(size).build();
        for (id, dx, dy) in glyphs {
            let Some(outline) = scaler.scale_outline(id) else { continue };
            let mut points = outline.points().iter().map(|p| (dx + p.x, dy - p.y));
            let mut next = || points.next().unwrap_or_default();
            for verb in outline.verbs() {
                match verb {
                    Verb::MoveTo => { let p = next(); path.move_to(p.0, p.1); }
                    Verb::LineTo => { let p = next(); path.line_to(p.0, p.1); }
                    Verb::QuadTo => { let (a, p) = (next(), next()); path.quad_to(a.0, a.1, p.0, p.1); }
                    Verb::CurveTo => { let (a, b, p) = (next(), next(), next()); path.cubic_to(a.0, a.1, b.0, b.1, p.0, p.1); }
                    Verb::Close => path.close(),
                }
            }
        }
    }
    let high = fonts.first()?.metrics(&[]).scale(size).cap_height;
    Some(Line { path: path.finish()?, wide: x - apart * size, high })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_as_wide_and_as_high_as_it_says_at_every_size() {
        for (words, hand) in [("OTTO BATTUTE", Hand::Bold), ("Perché no?", Hand::Regular), ("MILANO", Hand::Narrow), ("Привет 東京", Hand::Bold)] {
            let small = line(words, hand, 40.0, 0.0).unwrap();
            let large = line(words, hand, 400.0, 0.0).unwrap();
            assert!((large.wide / small.wide - 10.0).abs() < 0.05, "{words}: {} {}", small.wide, large.wide);
            let b = large.path.bounds();
            assert!(b.left() > -12.0 && b.right() < large.wide + 12.0 && b.right() > 0.94 * large.wide, "{words}: {b:?} of {}", large.wide);
        }
        let milan = line("MILANO", Hand::Narrow, 400.0, 0.0).unwrap();
        assert!((-milan.path.bounds().top() - milan.high).abs() < 12.0, "{:?} {}", milan.path.bounds(), milan.high);
        assert!(line("MILANO", Hand::Narrow, 400.0, 0.2).unwrap().wide > milan.wide + 395.0);
    }

    #[test]
    fn letters_that_lean_on_each_other_stand_closer_and_nothing_is_nothing() {
        let wide = |w: &str| line(w, Hand::Bold, 400.0, 0.0).unwrap().wide;
        assert!(wide("AVAVAV") < wide("AAA") + wide("VVV") - 20.0);
        assert!(line("", Hand::Bold, 40.0, 0.0).is_none() && line("  \n", Hand::Bold, 40.0, 0.0).is_none());
    }
}
