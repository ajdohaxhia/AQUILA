// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Dynamics, Kind, Profile, Tonal};

// Original ML Studio starting points. The six values are relative ceilings
// at 100, 250, 650, 1600, 4000 and 9000 Hz. Corrections still require measured
// excess and a successful render check.
const fn profile(upper: [f64; 6], ratio: f64, attack_ms: f64, release_ms: f64) -> Profile {
    Profile {
        tonal: Some(Tonal {
            centre: [
                upper[0] - 8.,
                upper[1] - 8.,
                upper[2] - 8.,
                upper[3] - 8.,
                upper[4] - 8.,
                upper[5] - 8.,
            ],
            upper,
        }),
        dynamics: Some(Dynamics {
            ratio,
            attack_ms,
            release_ms,
        }),
    }
}

pub(super) static PROFILES: [Profile; Kind::MixBus as usize + 1] = {
    use Kind::*;
    let mut profiles = [const { profile([-3., -3., -3., -3., -4., -6.], 1.5, 20., 130.) };
        Kind::MixBus as usize + 1];
    profiles[AcousticGuitar as usize] = profile([-7., -5., -3., -4., -7., -11.], 1.8, 22., 115.);
    profiles[ElectricGuitar as usize] = profile([-9., -4., -3., -3., -6., -12.], 1.7, 16., 115.);
    profiles[DistortedGuitar as usize] = profile([-8., -4., -3., -3., -5., -11.], 1.4, 22., 140.);
    profiles[Bass as usize] = profile([0., -3., -7., -11., -15., -19.], 2.3, 18., 135.);
    profiles[DeepBass as usize] = profile([0., -5., -10., -13., -17., -21.], 2.1, 24., 165.);
    profiles[SubBass as usize] = profile([0., -6., -12., -16., -20., -24.], 1.8, 30., 190.);
    profiles[Kick as usize] = profile([0., -6., -9., -11., -9., -14.], 2.4, 24., 90.);
    profiles[Snare as usize] = profile([-8., -3., -5., -4., -4., -8.], 2.3, 19., 85.);
    profiles[Toms as usize] = profile([-2., -3., -6., -8., -7., -12.], 2.1, 20., 115.);
    profiles[Cymbals as usize] = profile([-14., -12., -9., -6., -3., -3.], 1.4, 12., 140.);
    profiles[Drums as usize] = profile([-2., -4., -5., -5., -4., -7.], 1.7, 24., 120.);
    profiles[Piano as usize] = profile([-4., -3., -3., -4., -7., -11.], 1.6, 26., 145.);
    profiles[ElectricPiano as usize] = profile([-6., -3., -3., -5., -8., -13.], 1.7, 20., 135.);
    profiles[SynthLead as usize] = profile([-5., -4., -3., -3., -5., -9.], 1.6, 16., 110.);
    profiles[SynthPad as usize] = profile([-5., -3., -3., -4., -6., -9.], 1.4, 34., 205.);
    profiles[HighStrings as usize] = profile([-13., -8., -4., -3., -4., -9.], 1.45, 26., 165.);
    profiles[LowStrings as usize] = profile([-3., -3., -4., -6., -9., -13.], 1.55, 28., 180.);
    profiles[HighBrass as usize] = profile([-13., -8., -4., -3., -4., -8.], 1.7, 22., 130.);
    profiles[LowBrass as usize] = profile([-4., -3., -4., -5., -8., -13.], 1.7, 24., 145.);
    profiles[Vocals as usize] = profile([-9., -4., -4., -4., -5., -9.], 2.35, 11., 105.);
    profiles[Dialogue as usize] = profile([-11., -5., -4., -3., -6., -10.], 2.5, 8., 120.);
    profiles[InstrumentBus as usize] = profile([-3., -3., -3., -4., -5., -8.], 1.45, 28., 165.);
    profiles[DrumBus as usize] = profile([-2., -4., -5., -5., -4., -7.], 1.6, 28., 120.);
    profiles[VocalBus as usize] = profile([-9., -4., -4., -4., -5., -9.], 1.65, 19., 150.);
    profiles[BassBus as usize] = profile([0., -3., -6., -10., -13., -18.], 1.7, 25., 170.);
    profiles[MixBus as usize] = profile([-3., -3., -4., -4., -5., -8.], 1.35, 32., 190.);
    profiles
};
