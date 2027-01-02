// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The journey: a story that teaches to make music ([`story`]), six places between a bedroom and a stadium, and the cover
//! that greets whoever opens AQUILA. The work of the story brings virtual money, and money the next place. It buys
//! nothing, opens nothing and is said to nobody: it is a picture of how far one has come.

pub mod board;
pub mod ear;
pub mod film;
pub mod intro;
pub mod listen;
pub mod missions;
pub mod scene;
pub mod story;

pub use story::{Export, Progress, Story};

/// A place, and the money with which one gets there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place { pub name: &'static str, pub from: u32 }

pub const PLACES: [Place; 6] = [
    Place { name: "Bedroom", from: 0 },
    Place { name: "Garage", from: 500 },
    Place { name: "Studio", from: 3_000 },
    Place { name: "Club", from: 10_000 },
    Place { name: "Festival", from: 22_000 },
    Place { name: "Stadium", from: 40_000 },
];

/// Where `cash` leads, as an index into [`PLACES`].
pub fn place(cash: u32) -> usize { PLACES.iter().rposition(|p| cash >= p.from).unwrap_or(0) }

/// How much of the way to the next place is done, 0 to 1; 1 at the last.
pub fn way(cash: u32) -> f32 {
    let here = place(cash);
    PLACES.get(here + 1).map_or(1.0, |next| (cash - PLACES[here].from) as f32 / (next.from - PLACES[here].from) as f32)
}

/// Money as one reads it: "€12,500".
pub fn money(cash: u32) -> String {
    let digits = cash.to_string();
    let mut out = String::from("\u{20ac}");
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 { out.push(','); }
        out.push(d);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_leads_from_place_to_place() {
        assert_eq!((place(0), place(499), place(500), place(39_999), place(u32::MAX)), (0, 0, 1, 4, 5));
        assert_eq!((way(0), way(250), way(500), way(40_000)), (0.0, 0.5, 0.0, 1.0));
        assert!(PLACES.windows(2).all(|p| p[0].from < p[1].from));
        assert_eq!([0, 999, 1_000, 1_234_567].map(money), ["€0", "€999", "€1,000", "€1,234,567"]);
    }
}
