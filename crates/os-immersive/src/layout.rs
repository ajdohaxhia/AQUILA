// Copyright (C) 2026 ArtCraft Team and the SoundCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// SoundCraft 4d1055b5b12f2ccbf3a59d27b3394f2c2350ae79, mix/src/pan.rs
// Converted the stereo fold to frame processing and added a 5.1 monitor bus.

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn order_and_mirrors() {
        for (layout, n, labels) in [
            (Layout::Stereo, 2, "L R"),
            (Layout::FiveOne, 6, "L R C LFE Ls Rs"),
            (Layout::SevenOne, 8, "L R C LFE Lss Rss Lrs Rrs"),
            (Layout::SevenOneTwo, 10, "L R C LFE Lrs Rrs Lss Rss Ltm Rtm"),
            (Layout::SevenOneFour, 12, "L R C LFE Lss Rss Lrs Rrs Ltf Rtf Ltb Rtb"),
            (Layout::NineOneSix, 16, "L R C LFE Lrs Rrs Lw Rw Lss Rss Ltf Rtf Ltr Rtr Ltm Rtm"),
        ] {
            let speakers = layout.speakers();
            assert_eq!(speakers.len(), n);
            assert!(speakers.iter().map(|s| s.label).eq(labels.split_whitespace()));
            assert_eq!(speakers.iter().filter(|s| s.lfe).count(), usize::from(n > 2));
            for s in speakers {
                assert!(
                    speakers.iter().any(|r| r.azimuth == -s.azimuth && r.elevation == s.elevation && r.lfe == s.lfe)
                );
                let [x, y, z] = s.xyz();
                assert!((x * x + y * y + z * z - if s.lfe { 0. } else { 1. }).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn folds_are_symmetric_and_keep_bass_only_in_surround() {
        let layout = Layout::NineOneSix;
        for i in (0..16).step_by(2).filter(|&i| i != 2) {
            let mut input = [0.; 16];
            input[i] = 1.;
            let [l, r] = layout.stereo(&input).unwrap();
            assert!(l > 0. && r == 0.);
            let [a, _, _, _, b, _] = layout.five_one(&input).unwrap();
            input.swap(i, i + 1);
            assert_eq!(layout.stereo(&input), Some([r, l]));
            assert_eq!(layout.five_one(&input), Some([0., a, 0., 0., 0., b]));
        }
        let mut frame = [0.; 6];
        frame[3] = 1.;
        assert_eq!(Layout::FiveOne.five_one(&frame), Some(frame));
        assert_eq!(Layout::FiveOne.stereo(&frame), Some([0.; 2]));
        assert!(layout.stereo(&frame).is_none());
        assert!(layout.five_one(&frame).is_none());
    }
}

use std::f32::consts::FRAC_1_SQRT_2 as HALF_POWER;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Layout {
    Stereo,
    FiveOne,
    SevenOne,
    SevenOneTwo,
    SevenOneFour,
    NineOneSix,
}

/// Angles in degrees, positive azimuth towards the listener's left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speaker {
    pub label: &'static str,
    pub azimuth: f32,
    pub elevation: f32,
    pub lfe: bool,
}

impl Speaker {
    /// Right, front, up. The effects channel has no direction.
    pub fn xyz(&self) -> [f32; 3] {
        if self.lfe {
            return [0.; 3];
        }
        let (sin, cos) = self.azimuth.to_radians().sin_cos();
        let (height, radius) = self.elevation.to_radians().sin_cos();
        [-sin * radius, cos * radius, height]
    }
}

const fn speaker(label: &'static str, azimuth: f32, elevation: f32) -> Speaker {
    Speaker { label, azimuth, elevation, lfe: false }
}

// ITU-R BS.2051-3 Annex 1 §3, Tables 1, 3, 4, 11 and 12 (A, B, I and J).
// Nominal angles in allowed ranges. LFE's angles are unused placeholders.
// 7.1.2 and 9.1.6 follow scraft-format mixer.rs ChannelFormat::speakers
// and Speaker::{azimuth,elevation}, with azimuth sign reversed for ITU.
const L: Speaker = speaker("L", 30., 0.);
const R: Speaker = speaker("R", -30., 0.);
const C: Speaker = speaker("C", 0., 0.);
const LFE: Speaker = Speaker { lfe: true, ..speaker("LFE", 0., 0.) };
const LS: Speaker = speaker("Ls", 110., 0.);
const RS: Speaker = speaker("Rs", -110., 0.);
const LSS: Speaker = speaker("Lss", 90., 0.);
const RSS: Speaker = speaker("Rss", -90., 0.);
const LRS: Speaker = speaker("Lrs", 150., 0.);
const RRS: Speaker = speaker("Rrs", -150., 0.);
const LW: Speaker = speaker("Lw", 60., 0.);
const RW: Speaker = speaker("Rw", -60., 0.);
const LTF: Speaker = speaker("Ltf", 45., 45.);
const RTF: Speaker = speaker("Rtf", -45., 45.);
const LTM: Speaker = speaker("Ltm", 90., 45.);
const RTM: Speaker = speaker("Rtm", -90., 45.);
const LTR: Speaker = speaker("Ltr", 135., 45.);
const RTR: Speaker = speaker("Rtr", -135., 45.);
const LTB: Speaker = Speaker { label: "Ltb", ..LTR };
const RTB: Speaker = Speaker { label: "Rtb", ..RTR };

impl Layout {
    /// Monitor order. Convert by channel label when interchanging beds.
    pub const fn speakers(self) -> &'static [Speaker] {
        match self {
            Self::Stereo => &[L, R],
            Self::FiveOne => &[L, R, C, LFE, LS, RS],
            Self::SevenOne => &[L, R, C, LFE, LSS, RSS, LRS, RRS],
            Self::SevenOneTwo => &[L, R, C, LFE, LRS, RRS, LSS, RSS, LTM, RTM],
            Self::SevenOneFour => &[L, R, C, LFE, LSS, RSS, LRS, RRS, LTF, RTF, LTB, RTB],
            Self::NineOneSix => &[L, R, C, LFE, LRS, RRS, LW, RW, LSS, RSS, LTF, RTF, LTR, RTR, LTM, RTM],
        }
    }

    /// One frame, with headroom left to the host. SoundCraft itu_stereo_fold
    /// (BS.775): omit LFE, split centre and attenuate surround/height by 3 dB.
    pub fn stereo(self, frame: &[f32]) -> Option<[f32; 2]> {
        let speakers = self.speakers();
        if frame.len() != speakers.len() {
            return None;
        }
        let mut out = [0.; 2];
        for (sp, &sample) in speakers.iter().zip(frame) {
            if sp.lfe {
                continue;
            }
            if sp.azimuth == 0. {
                for ear in &mut out {
                    *ear += sample * HALF_POWER;
                }
            } else {
                let gain = if sp.elevation == 0. && sp.azimuth.abs() <= LW.azimuth { 1. } else { HALF_POWER };
                out[usize::from(sp.azimuth < 0.)] += sample * gain;
            }
        }
        Some(out)
    }

    /// Local monitoring policy: preserve the front stage and LFE, collapse
    /// multiple surround feeds per side at equal power, fold heights at -3 dB.
    pub fn five_one(self, frame: &[f32]) -> Option<[f32; 6]> {
        let speakers = self.speakers();
        if frame.len() != speakers.len() {
            return None;
        }
        let mut out = [0.; 6];
        for (sp, &sample) in speakers.iter().zip(frame) {
            let side = usize::from(sp.azimuth < 0.);
            let (channel, gain) = match *sp {
                _ if sp.lfe => (3, 1.),
                _ if sp.azimuth == 0. => (2, 1.),
                _ if sp.azimuth.abs() < LSS.azimuth => (side, if sp.elevation > 0. { HALF_POWER } else { 1. }),
                _ if self == Self::FiveOne => (4 + side, 1.),
                _ => (4 + side, HALF_POWER),
            };
            out[channel] += sample * gain;
        }
        Some(out)
    }
}
