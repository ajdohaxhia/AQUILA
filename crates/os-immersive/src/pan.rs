// Copyright (C) 2026 ArtCraft Team and the SoundCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// SoundCraft 4d1055b5b12f2ccbf3a59d27b3394f2c2350ae79, crates/dsp/src/pan.rs
// Keep constant power and exclude LFE. Use Cartesian distances and continuous size.

use crate::{layout::Layout, place::Position};

// SoundCraft crates/dsp/src/pan.rs, MAX_SPEAKERS: 9 + 1 + 6.
pub const MAX_CHANNELS: usize = 16;

/// Return amplitude multipliers for one mono object in layout order.
/// Unused entries and LFE stay silent. Size varies from a point (0)
/// to equal power on every full-range channel (1).
///
/// The renderer uses inverse squared distance in room coordinates. Scaling
/// every weight by the nearest squared distance avoids division overflow.
/// At the origin, all equidistant floor speakers share the sound.
pub fn gains(layout: Layout, position: Position, size: f32) -> [f32; MAX_CHANNELS] {
    let speakers = layout.speakers();
    let mut weights = [0.; MAX_CHANNELS];
    let mut nearest = f32::INFINITY;
    let mut count = 0;
    let clean = |v: f32| if v.is_finite() { v.clamp(-1., 1.) } else { 0. };
    let x = clean(position.x);
    let y = clean(position.y);
    let z = clean(position.z).max(0.);
    let size = clean(size).max(0.);
    let elevated = speakers.iter().any(|s| !s.lfe && s.elevation > 0.);

    for (weight, speaker) in weights.iter_mut().zip(speakers) {
        if speaker.lfe {
            continue;
        }
        let [sx, sy, sz] = speaker.xyz();
        *weight = (x - sx).powi(2) + (y - sy).powi(2) + (z - sz).powi(2);
        nearest = nearest.min(*weight);
        count += 1;
    }

    // Fade out the height layer at ear level. With no height speakers,
    // a source directly overhead still has a nonzero horizontal mix.
    let mut power = 0.;
    for (weight, speaker) in weights.iter_mut().zip(speakers) {
        if speaker.lfe {
            continue;
        }
        let layer = if !elevated {
            1.
        } else if speaker.elevation > 0. {
            z
        } else {
            1. - z
        };
        *weight = if *weight == 0. { 1. } else { layer * (nearest / *weight) };
        power += *weight * *weight;
    }

    // Interpolate powers, so squared gains sum to (1-size) + size.
    let diffuse = size / count as f32;
    for (weight, speaker) in weights.iter_mut().zip(speakers) {
        if !speaker.lfe {
            *weight = ((1. - size) * (*weight * *weight / power) + diffuse).sqrt();
        }
    }
    weights
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const LAYOUTS: [Layout; 6] = [
        Layout::Stereo,
        Layout::FiveOne,
        Layout::SevenOne,
        Layout::SevenOneTwo,
        Layout::SevenOneFour,
        Layout::NineOneSix,
    ];

    #[test]
    fn point_lands_on_one_speaker_and_full_size_spreads_evenly() {
        for layout in LAYOUTS {
            let speakers = layout.speakers();
            for (i, speaker) in speakers.iter().enumerate().filter(|(_, s)| !s.lfe) {
                let [x, y, z] = speaker.xyz();
                let p = Position { x, y, z };
                let point = gains(layout, p, 0.);
                let wide = gains(layout, p, 1.);
                for (j, other) in speakers.iter().enumerate() {
                    assert_eq!(point[j], if i == j { 1. } else { 0. });
                    if other.lfe {
                        assert_eq!(wide[j], 0.);
                    } else {
                        assert!(wide[j] > 0.);
                        assert_eq!(wide[j], wide[i]);
                    }
                }
                assert!(point[speakers.len()..].iter().all(|&g| g == 0.));
            }
        }
    }

    #[test]
    fn motion_preserves_energy_and_continuity_across_the_seam() {
        for layout in LAYOUTS {
            for size in [0., 0.5, 1.] {
                let mut previous = None::<[f32; MAX_CHANNELS]>;
                for step in 0..=3600 {
                    let phase = step as f32 * TAU / 3600.;
                    let (x, y) = phase.sin_cos();
                    let current = gains(layout, Position { x, y, z: x.abs() }, size);
                    let energy: f32 = current.iter().map(|g| g * g).sum();
                    assert!((10. * energy.log10()).abs() <= 0.5);
                    for (i, speaker) in layout.speakers().iter().enumerate() {
                        if speaker.lfe {
                            assert_eq!(current[i], 0.);
                        }
                        if let Some(last) = previous {
                            assert!((current[i] - last[i]).abs() < 0.05);
                        }
                    }
                    previous = Some(current);
                }
            }
        }
    }
}
