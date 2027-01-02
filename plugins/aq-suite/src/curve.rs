// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A curve one draws by hand over a loop: points with straight or bent lines between them, and steps where two points
//! share a place. The sound reads it on the audio thread, so it has a fixed size and never allocates.

/// Points a curve may have.
pub const MOST: usize = 64;
/// Places and heights are kept in parts that every grid divides: quarters, triplets and 128ths fall exactly on one.
const PARTS: f64 = 57_600.0;
/// The bend is kept in this many parts each way: a third, which makes a parabola, is one of them.
const BENDS: f32 = 96.0;

/// A place in the loop (0 to 1), a height (0 to 1), and how the line to the next point bends (-1 to 1, 0 is straight).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub bend: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    n: usize,
    points: [Point; MOST],
}

fn exact(v: f64) -> f64 {
    (v.clamp(0.0, 1.0) * PARTS).round() / PARTS
}

impl Curve {
    /// The first point is where the loop starts and the last where it ends; a missing one is as high as its neighbour.
    pub fn new(points: &[(f64, f64, f32)]) -> Curve {
        let mut c = Curve { n: 0, points: [Point::default(); MOST] };
        for &(x, y, bend) in points.iter().take(MOST - 2) {
            let p = Point { x: exact(x), y: exact(y), bend: (bend.clamp(-1.0, 1.0) * BENDS).round() / BENDS };
            if c.n == 0 && p.x > 0.0 { c.push(Point { x: 0.0, bend: 0.0, ..p }); }
            c.push(p);
        }
        if c.n == 0 { c.push(Point::default()); }
        let last = c.points[c.n - 1];
        if last.x < 1.0 || c.n < 2 { c.push(Point { x: 1.0, bend: 0.0, ..last }); }
        c
    }

    pub fn flat(y: f64) -> Curve {
        Curve::new(&[(0.0, y, 0.0), (1.0, y, 0.0)])
    }

    /// `heights.len()` steps of the same length.
    pub fn steps(heights: &[f64]) -> Curve {
        let n = heights.len().min(MOST / 2 - 1);
        let mut points = [(0.0, 0.0, 0.0); MOST];
        for (k, h) in heights[..n].iter().enumerate() {
            points[2 * k] = (k as f64 / n as f64, *h, 0.0);
            points[2 * k + 1] = ((k + 1) as f64 / n as f64, *h, 0.0);
        }
        Curve::new(&points[..2 * n])
    }

    fn push(&mut self, p: Point) {
        if self.n < MOST {
            self.points[self.n] = p;
            self.n += 1;
        }
    }

    pub fn points(&self) -> &[Point] {
        &self.points[..self.n]
    }

    /// The line that holds at `x`: the last point at or before it. At a step that is the one after the step.
    pub fn line(&self, x: f64) -> usize {
        self.points().partition_point(|p| p.x <= x).clamp(1, self.n - 1) - 1
    }

    /// The height at `x` along line `i`, also when another line has taken over there.
    pub fn on(&self, i: usize, x: f64) -> f64 {
        let (a, b) = (self.points[i], self.points[i + 1]);
        let way = b.x - a.x;
        if way <= 0.0 { return b.y; }
        let t = ((x - a.x) / way).clamp(0.0, 1.0);
        a.y + (b.y - a.y) * if a.bend == 0.0 { t } else { bent(t, a.bend) }
    }

    pub fn value(&self, x: f64) -> f64 {
        self.on(self.line(x), x)
    }

    /// The run without steps that holds at `x`: its first and last line.
    pub fn run(&self, x: f64) -> (usize, usize) {
        let here = self.line(x);
        let step = |i: usize| self.points[i].x == self.points[i - 1].x;
        let mut a = here;
        while a > 0 && !step(a) { a -= 1; }
        let mut b = here;
        while b + 2 < self.n && !step(b + 2) && self.points[b + 2].x > self.points[b + 1].x { b += 1; }
        // Between two points of one step there is no line to stand on.
        (a, b.max(a))
    }

    // ------------------------------------------------------------------------------------------ with the mouse

    /// A new point; the line it splits keeps its bend only where it is straight. Returns its number.
    pub fn add(&mut self, x: f64, y: f64) -> Option<usize> {
        if self.n >= MOST { return None; }
        let at = self.line(x) + 1;
        self.points.copy_within(at..self.n, at + 1);
        self.n += 1;
        self.points[at - 1].bend = 0.0;
        self.points[at] = Point { x: exact(x), y: exact(y), bend: 0.0 };
        Some(at)
    }

    /// Moves point `i` between its neighbours; the two at the ends only go up and down.
    pub fn place(&mut self, i: usize, x: f64, y: f64) {
        if i >= self.n { return; }
        let x = match i {
            0 => 0.0,
            _ if i == self.n - 1 => 1.0,
            _ => exact(x).clamp(self.points[i - 1].x, self.points[i + 1].x),
        };
        self.points[i].x = x;
        self.points[i].y = exact(y);
    }

    pub fn bend(&mut self, i: usize, bend: f32) {
        if i + 1 < self.n { self.points[i].bend = (bend.clamp(-1.0, 1.0) * BENDS).round() / BENDS; }
    }

    /// Takes a point away; the ends stay.
    pub fn remove(&mut self, i: usize) {
        if i > 0 && i + 1 < self.n {
            self.points.copy_within(i + 1..self.n, i);
            self.n -= 1;
        }
    }

    /// A flat step from `a` to `b`: what was between is gone, the rest stays as it was.
    pub fn level(&mut self, a: f64, b: f64, y: f64) {
        let (a, b, y) = (exact(a), exact(b), exact(y));
        if b <= a { return; }
        let (before, after) = (self.on(self.line((a - 1e-9).max(0.0)), a), self.value(b));
        let old = *self;
        let mut new = Curve { n: 0, points: [Point::default(); MOST] };
        old.points().iter().filter(|p| p.x < a).for_each(|p| new.push(*p));
        // A bent line that is cut short stays straight to the place of the cut.
        if let Some(p) = new.n.checked_sub(1).map(|k| &mut new.points[k]) { p.bend = 0.0; }
        if a > 0.0 { new.push(Point { x: a, y: before, bend: 0.0 }); }
        new.push(Point { x: a, y, bend: 0.0 });
        new.push(Point { x: b, y, bend: 0.0 });
        if b < 1.0 { new.push(Point { x: b, y: after, bend: 0.0 }); }
        old.points().iter().filter(|p| p.x > b).for_each(|p| new.push(*p));
        new.tidy();
        if new.points[new.n - 1].x == 1.0 { *self = new; }
    }

    /// Points that change nothing go away.
    fn tidy(&mut self) {
        let mut i = 1;
        while i + 1 < self.n {
            let (a, p, b) = (self.points[i - 1], self.points[i], self.points[i + 1]);
            let flat = a.y == p.y && p.y == b.y && a.bend == 0.0 && p.bend == 0.0;
            let stacked = a.x == p.x && p.x == b.x;
            if flat || stacked || (p == a && p.x < 1.0) { self.remove(i); } else { i += 1; }
        }
    }

    // ------------------------------------------------------------------------------------------ in the saved state

    pub fn write(&self, out: &mut Vec<u8>) {
        out.push(self.n as u8);
        for p in self.points() {
            out.extend_from_slice(&((p.x * PARTS).round() as u16).to_le_bytes());
            out.extend_from_slice(&((p.y * PARTS).round() as u16).to_le_bytes());
            out.push((p.bend * BENDS).round() as i8 as u8);
        }
    }

    /// The curve at the start of `from`, which moves past it. `None` when the bytes are no curve.
    pub fn read(from: &mut &[u8]) -> Option<Curve> {
        let (&n, rest) = from.split_first()?;
        let n = n as usize;
        if !(2..=MOST).contains(&n) || rest.len() < 5 * n { return None; }
        let mut c = Curve { n, points: [Point::default(); MOST] };
        for (p, b) in c.points.iter_mut().zip(rest.chunks_exact(5)).take(n) {
            let part = |k: usize| (f64::from(u16::from_le_bytes([b[k], b[k + 1]])) / PARTS).min(1.0);
            *p = Point { x: part(0), y: part(2), bend: (f32::from(b[4] as i8) / BENDS).clamp(-1.0, 1.0) };
        }
        *from = &rest[5 * n..];
        let ordered = c.points().windows(2).all(|w| w[0].x <= w[1].x);
        (ordered && c.points[0].x == 0.0 && c.points[n - 1].x == 1.0).then_some(c)
    }
}

/// From 0 to 1 by a power: up late for a positive bend, up early for a negative one. A third is a parabola, the way of
/// a tape that stops evenly.
fn bent(t: f64, bend: f32) -> f64 {
    let power = 2f64.powf(3.0 * f64::from(bend.abs()));
    if bend > 0.0 { t.powf(power) } else { 1.0 - (1.0 - t).powf(power) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_lines_bends_and_steps() {
        let c = Curve::new(&[(0.0, 0.0, 0.0), (0.5, 0.5, 0.0), (0.5, 1.0, 1.0 / 3.0), (1.0, 0.0, 0.0)]);
        assert_eq!((c.value(0.25), c.value(0.5), c.value(1.0)), (0.25, 1.0, 0.0));
        // The last of the line before a step, and a parabola after it.
        assert_eq!(c.on(0, 0.5), 0.5);
        assert!((c.value(0.75) - 0.75).abs() < 1e-6);
        assert_eq!((c.run(0.2), c.run(0.5), c.run(0.9)), ((0, 0), (2, 2), (2, 2)));
        let steps = Curve::steps(&[1.0, 0.0, 0.5, 0.5]);
        assert_eq!([0.0, 0.24, 0.25, 0.5, 0.99].map(|x| steps.value(x)), [1.0, 1.0, 0.0, 0.5, 0.5]);
        assert_eq!(Curve::flat(0.3).points().len(), 2);
        assert_eq!(Curve::new(&[]).value(0.5), 0.0);
    }

    #[test]
    fn the_mouse_adds_moves_bends_paints_and_removes() {
        let mut c = Curve::flat(0.0);
        let i = c.add(0.5, 1.0).unwrap();
        assert_eq!((i, c.value(0.25), c.value(0.75)), (1, 0.5, 0.5));
        // A point stays between its neighbours and the ends stay at the ends.
        c.place(1, 7.0, 0.5);
        assert_eq!(c.points()[1], Point { x: 1.0, y: 0.5, bend: 0.0 });
        c.place(0, 0.4, 0.2);
        assert_eq!(c.points()[0], Point { x: 0.0, y: 0.2, bend: 0.0 });
        c.remove(1);
        c.remove(0);
        assert_eq!(c.points().len(), 2);
        // Painted steps replace what was there and join when they are as high.
        let mut c = Curve::flat(1.0);
        c.level(0.25, 0.5, 0.0);
        assert_eq!([0.2, 0.25, 0.49, 0.5, 0.9].map(|x| c.value(x)), [1.0, 0.0, 0.0, 1.0, 1.0]);
        c.level(0.5, 0.75, 0.0);
        assert_eq!(c.points().len(), 6, "{:?}", c.points());
        c.level(0.0, 1.0, 1.0);
        assert_eq!(c, Curve::flat(1.0));
        // However much is painted, it stays a curve.
        for k in 0..400 {
            let a = f64::from(k * 37 % 128) / 128.0;
            c.level(a, a + 1.0 / 128.0, f64::from(k * 53 % 100) / 100.0);
            let p = c.points();
            assert!(p.len() <= MOST && p[0].x == 0.0 && p[p.len() - 1].x == 1.0 && p.windows(2).all(|w| w[0].x <= w[1].x));
        }
    }

    #[test]
    fn it_comes_back_from_the_saved_state_and_refuses_other_bytes() {
        let c = Curve::new(&[(0.0, 0.1, 0.5), (1.0 / 3.0, 1.0, -1.0), (0.7, 0.25, 0.0), (0.7, 0.0, 0.0), (1.0, 1.0, 0.0)]);
        let mut bytes = Vec::new();
        c.write(&mut bytes);
        bytes.push(9);
        let mut from = &bytes[..];
        assert_eq!(Curve::read(&mut from), Some(c));
        assert_eq!(from, [9]);
        for wrong in [&[][..], &[1, 0, 0, 0, 0, 0], &[200], &bytes[..8]] {
            assert_eq!(Curve::read(&mut &*wrong), None);
        }
    }
}
