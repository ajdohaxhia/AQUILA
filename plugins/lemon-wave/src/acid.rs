// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The acid voice and its persistent 16-step pattern.
use serde::{Deserialize, Serialize};

mod enhanced;
mod factory;
mod filter;
pub(crate) mod voice;

pub(crate) use factory::{FACTORY, Factory};

pub const FIELD: &str = "ml-wave-acid-v1";
pub(crate) const PAGE: usize = 3;
pub(crate) const STEPS: usize = 16;
pub(crate) const KEYS: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];
pub(crate) const SCALES: [(&str, &[u8]); 8] = [
    ("Minor", &[0, 2, 3, 5, 7, 8, 10]),
    ("Major", &[0, 2, 4, 5, 7, 9, 11]),
    ("Dorian", &[0, 2, 3, 5, 7, 9, 10]),
    ("Phrygian", &[0, 1, 3, 5, 7, 8, 10]),
    ("Minor Pentatonic", &[0, 3, 5, 7, 10]),
    ("Harmonic Minor", &[0, 2, 3, 5, 7, 8, 11]),
    ("Phrygian Dominant", &[0, 1, 4, 5, 7, 8, 10]),
    ("Chromatic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
];
pub(crate) const RATES: [(&str, f64); 6] = [
    ("1/8", 0.5),
    ("1/16", 0.25),
    ("1/16T", 1. / 6.),
    ("1/32", 0.125),
    ("1/4", 1.0),
    ("1/8T", 1. / 3.),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Step {
    pub(crate) offset: u8,
    pub(crate) gate: bool,
    pub(crate) slide: bool,
    pub(crate) accent: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Engine {
    #[default]
    Legacy,
    Enhanced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pattern {
    pub(crate) enabled: bool,
    // The original saved Acid patterns had no engine field.
    #[serde(default)]
    pub(crate) engine: Engine,
    pub(crate) oscillator: bool,
    pub(crate) square: bool,
    pub(crate) filter: bool,
    pub(crate) key: u8,
    pub(crate) scale: u8,
    pub(crate) rate: u8,
    pub(crate) steps: [Step; STEPS],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) voicing: Option<Voicing>,
}

/// Additional controls carried by imported patches. The original Acid controls
/// remain automatable under the same parameter IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Voicing {
    pub(crate) length: u8,
    pub(crate) extra_steps: [[Step; STEPS]; 3],
    pub(crate) gate: u8,
    pub(crate) swing: u8,
    pub(crate) coarse: i8,
    pub(crate) cents: i8,
    pub(crate) width: u8,
    pub(crate) sub_wave: u8,
    pub(crate) sub_octave: u8,
    pub(crate) sub_level: u8,
    pub(crate) bass: u8,
    pub(crate) accent_attack: u8,
    pub(crate) dist_type: u8,
    pub(crate) dist_mix: u8,
    pub(crate) vibrato: u64,
    pub(crate) vibrato_rate: u8,
    pub(crate) vibrato_depth: u8,
}

impl Default for Pattern {
    fn default() -> Self {
        FACTORY[0].pattern(false)
    }
}

impl Pattern {
    pub(crate) fn encode(self) -> String {
        serde_json::to_string(&self).expect("fixed-size acid state")
    }

    pub(crate) fn decode(raw: &str) -> Result<Self, String> {
        if raw.len() > 8192 {
            return Err("Acid pattern exceeds the state limit.".into());
        }
        let pattern: Self = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        if pattern.key >= KEYS.len() as u8
            || pattern.scale >= SCALES.len() as u8
            || pattern.rate >= RATES.len() as u8
            || (pattern.rate >= 4 && pattern.voicing.is_none())
            || pattern
                .steps
                .iter()
                .any(|step| step.offset > pattern.max_offset())
            || pattern.voicing.is_some_and(|v| {
                pattern.engine != Engine::Enhanced
                    || !(1..=64).contains(&v.length)
                    || v.extra_steps
                        .iter()
                        .flatten()
                        .any(|step| step.offset > pattern.max_offset())
                    || v.coarse.unsigned_abs() > 12
                    || v.cents.unsigned_abs() > 99
                    || v.sub_wave > 2
                    || v.sub_octave > 2
                    || v.dist_type > 13
            })
        {
            return Err("Invalid Acid pattern.".into());
        }
        Ok(pattern)
    }

    pub(crate) fn pitch(&self, offset: u8) -> u8 {
        (36i16 + self.key as i16 + offset as i16 + self.voicing.map_or(0, |v| v.coarse as i16))
            .clamp(0, 127) as u8
    }

    pub(crate) fn max_offset(&self) -> u8 {
        if self.voicing.is_some() { 47 } else { 24 }
    }

    pub(crate) fn length(&self) -> usize {
        self.voicing.map_or(STEPS, |v| v.length as usize)
    }

    pub(crate) fn page(&self, page: usize) -> &[Step; STEPS] {
        if page == 0 {
            &self.steps
        } else {
            &self.voicing.as_ref().expect("extended pattern").extra_steps[page - 1]
        }
    }

    pub(crate) fn page_mut(&mut self, page: usize) -> &mut [Step; STEPS] {
        if page == 0 {
            &mut self.steps
        } else {
            &mut self.voicing.as_mut().expect("extended pattern").extra_steps[page - 1]
        }
    }

    pub(crate) fn step(&self, index: usize) -> Step {
        self.page(index / STEPS)[index % STEPS]
    }

    pub(crate) fn set_scale(&mut self, scale: u8) {
        self.scale = scale;
        let degrees = SCALES[scale as usize].1;
        let max = self.max_offset();
        for page in 0..self.length().div_ceil(STEPS) {
            for step in self.page_mut(page) {
                step.offset = (0..=max)
                    .filter(|&offset| degrees.contains(&(offset % 12)))
                    .min_by_key(|&offset| offset.abs_diff(step.offset))
                    .unwrap_or(0);
            }
        }
    }

    pub(crate) fn reroll(&mut self, mut seed: u64) {
        if let Some(voice) = &mut self.voicing {
            voice.length = STEPS as u8;
            voice.extra_steps = [[Step::default(); STEPS]; 3];
            voice.vibrato = 0;
        }
        let previous = self.steps;
        let degrees = SCALES[self.scale as usize].1;
        let mut pick = |limit| {
            // SplitMix64 makes each seed reproducible in tests.
            seed = seed.wrapping_add(0x9e3779b97f4a7c15);
            let mut word = seed;
            word = (word ^ (word >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            word = (word ^ (word >> 27)).wrapping_mul(0x94d049bb133111eb);
            ((word ^ (word >> 31)) % limit) as usize
        };
        let density = 61 + pick(21);
        let mut motif = [0; 4];
        for offset in &mut motif[1..] {
            *offset = degrees[pick(degrees.len() as u64)];
        }
        for (i, step) in self.steps.iter_mut().enumerate() {
            let anchor = i == 0 || (i == 8 && pick(100) < 73);
            let offset = if anchor {
                0
            } else if pick(100) < 67 {
                motif[i % 4]
            } else {
                degrees[pick(degrees.len() as u64)]
            };
            let gate = anchor || i == 1 || pick(100) < density;
            *step = Step {
                offset: offset + if !anchor && pick(100) < 20 { 12 } else { 0 },
                gate,
                accent: gate && (anchor || pick(100) < 25),
                slide: false,
            };
        }
        let rest = &mut self.steps[2 + pick(6)];
        rest.gate = false;
        rest.accent = false;
        for i in 0..STEPS {
            let next = self.steps[(i + 1) % STEPS];
            self.steps[i].slide = self.steps[i].gate
                && next.gate
                && self.steps[i].offset != next.offset
                && pick(100) < 38;
        }
        if !self.steps.iter().any(|step| step.slide) {
            self.steps[1].offset = degrees[1];
            self.steps[0].slide = true;
        }
        if self.steps == previous {
            self.steps[1].accent = !self.steps[1].accent;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rerolls_are_in_scale_and_generate_musical_articulations() {
        for (scale, (_, degrees)) in SCALES.iter().enumerate() {
            let mut p = Pattern {
                scale: scale as u8,
                ..Pattern::default()
            };
            for seed in 0..200 {
                let previous = p;
                p.reroll(seed);
                assert_ne!(previous.steps, p.steps);
                assert!(p.steps.iter().any(|s| !s.gate));
                assert!(p.steps.iter().any(|s| s.slide));
                assert!(p.steps.iter().any(|s| s.accent));
                for (i, step) in p.steps.iter().enumerate() {
                    assert!(degrees.contains(&(step.offset % 12)));
                    assert!(!step.accent || step.gate);
                    assert!(!step.slide || (step.gate && p.steps[(i + 1) % STEPS].gate));
                }
            }
        }
    }
}
