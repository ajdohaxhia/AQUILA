// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Project placement data. Times are relative to the start of the object.

use crate::layout::Layout;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Track {
    Bed(Layout),
    Object(Object),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BinauralMode {
    Off,
    Near,
    Mid,
    Far,
}

/// ITU-R BS.2076-3, Annex 1 §8: positive axes point right, forward, up.
/// The editor restricts the unit cube to the upper half (floor to ceiling).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Position {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn is_valid(self) -> bool {
        (-1.0..=1.0).contains(&self.x) && (-1.0..=1.0).contains(&self.y) && (0.0..=1.0).contains(&self.z)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub seconds: f64,
    pub position: Position,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub points: Vec<Point>,
    /// Internal spread control from a point source to full spread.
    pub size: f32,
    pub mode: BinauralMode,
}

impl Object {
    /// Check once on load or after an edit, before handing the track to a renderer.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(0.0..=1.0).contains(&self.size) {
            return Err("Object size must be in [0, 1]");
        }
        if self.points.is_empty() {
            return Err("An object requires a position");
        }
        for point in &self.points {
            if !point.position.is_valid() || !point.seconds.is_finite() || point.seconds < 0. {
                return Err("Invalid object position or time");
            }
        }
        if self.points.windows(2).any(|pair| pair[0].seconds >= pair[1].seconds) {
            return Err("Point times must be strictly increasing");
        }
        Ok(())
    }

    /// Linear Cartesian automation with constant extension on both sides.
    /// Search without allocations so a seek needs no prior playback state.
    pub fn position_at(&self, seconds: f64) -> Position {
        let next = self.points.partition_point(|p| p.seconds <= seconds);
        if next == 0 {
            return self.points.first().map_or_else(Position::default, |p| p.position);
        }
        let start = self.points[next - 1];
        let Some(end) = self.points.get(next) else {
            return start.position;
        };
        let fraction = (seconds - start.seconds) / (end.seconds - start.seconds);
        let lerp = |a: f32, b: f32| (f64::from(a) + fraction * (f64::from(b) - f64::from(a))) as f32;
        let (a, b) = (start.position, end.position);
        Position::new(lerp(a.x, b.x), lerp(a.y, b.y), lerp(a.z, b.z))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moving() -> Object {
        Object {
            points: vec![
                Point { seconds: 1., position: Position::new(-1., 1., 0.) },
                Point { seconds: 3., position: Position::new(1., -1., 1.) },
                Point { seconds: 4., position: Position::new(1., 1., 0.) },
            ],
            size: 0.5,
            mode: BinauralMode::Near,
        }
    }

    #[test]
    fn holds_edges_and_interpolates_in_seconds() {
        let object = moving();
        assert_eq!(object.validate(), Ok(()));
        assert_eq!(object.position_at(0.), object.points[0].position);
        assert_eq!(object.position_at(1.5), Position::new(-0.5, 0.5, 0.25));
        assert_eq!(object.position_at(3.), object.points[1].position);
        assert_eq!(object.position_at(3.5), Position::new(1., 0., 0.5));
        assert_eq!(object.position_at(6.), object.points[2].position);
        let still = Object { points: vec![object.points[1]], ..object };
        assert_eq!(still.position_at(10.), still.points[0].position);
    }

    #[test]
    fn rejects_invalid_project_data() {
        let object = moving();
        for points in [
            vec![],
            vec![object.points[0], object.points[0]],
            vec![object.points[1], object.points[0]],
            vec![Point { seconds: -1., ..object.points[0] }],
            vec![Point { seconds: f64::NAN, ..object.points[0] }],
            vec![Point { seconds: 0., position: Position::new(2., 0., 0.) }],
            vec![Point { seconds: 0., position: Position::new(0., f32::NAN, 0.) }],
            vec![Point { seconds: 0., position: Position::new(0., 0., -1.) }],
        ] {
            assert!(Object { points, ..object }.validate().is_err());
        }
        assert!(Object { size: f32::INFINITY, ..object }.validate().is_err());
    }
}
