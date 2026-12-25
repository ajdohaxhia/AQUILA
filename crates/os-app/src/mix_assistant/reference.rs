// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Built-in, role-specific starting points for measured tonal and dynamics decisions.
use super::{Level, Project, Role, Track, quality};
#[cfg(test)]
use {serde::Deserialize, std::collections::BTreeMap};

mod built_in;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(test, derive(Deserialize), serde(rename_all = "snake_case"))]
pub(super) enum Kind {
    AcousticGuitar,
    ElectricGuitar,
    DistortedGuitar,
    Bass,
    DeepBass,
    SubBass,
    Kick,
    Snare,
    Toms,
    Cymbals,
    Drums,
    Piano,
    ElectricPiano,
    SynthLead,
    SynthPad,
    HighStrings,
    LowStrings,
    HighBrass,
    LowBrass,
    Vocals,
    Dialogue,
    Instrument,
    InstrumentBus,
    DrumBus,
    VocalBus,
    BassBus,
    MixBus,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::AcousticGuitar => "Acoustic guitar",
            Self::ElectricGuitar => "Clean electric guitar",
            Self::DistortedGuitar => "Distorted guitar",
            Self::Bass => "Bass",
            Self::DeepBass => "Deep bass",
            Self::SubBass => "Sub bass",
            Self::Kick => "Kick",
            Self::Snare => "Snare",
            Self::Toms => "Toms",
            Self::Cymbals => "Cymbals",
            Self::Drums => "Drums",
            Self::Piano => "Piano",
            Self::ElectricPiano => "Electric keys",
            Self::SynthLead => "Synth lead",
            Self::SynthPad => "Synth pad",
            Self::HighStrings => "High strings",
            Self::LowStrings => "Low strings",
            Self::HighBrass => "High brass",
            Self::LowBrass => "Low brass",
            Self::Vocals => "Vocals",
            Self::Dialogue => "Dialogue",
            Self::Instrument => "Instrument",
            Self::InstrumentBus => "Instrument bus",
            Self::DrumBus => "Drum bus",
            Self::VocalBus => "Vocal bus",
            Self::BassBus => "Bass bus",
            Self::MixBus => "Mix bus",
        }
    }

    fn named(role: Role, name: &str) -> Option<Self> {
        let lower = name.to_lowercase();
        let words: Vec<_> = lower.split(|c: char| !c.is_alphanumeric()).collect();
        let has = |choices: &[&str]| choices.iter().any(|word| words.contains(word));
        match role {
            Role::AcousticGuitar => Some(Self::AcousticGuitar),
            Role::ElectricGuitar => Some(Self::ElectricGuitar),
            Role::DistortedGuitar => Some(Self::DistortedGuitar),
            Role::Snare | Role::SnareTop | Role::SnareBottom => Some(Self::Snare),
            Role::Overheads => Some(Self::Drums),
            Role::Bass if has(&["808", "sub", "subbass"]) => Some(Self::SubBass),
            Role::Bass if has(&["deep", "synth"]) => Some(Self::DeepBass),
            Role::Drums if has(&["snare", "clap"]) => Some(Self::Snare),
            Role::Drums if has(&["tom", "toms"]) => Some(Self::Toms),
            Role::Drums if has(&["hat", "hats", "hihat", "cymbal", "cymbals", "ride", "crash"]) => {
                Some(Self::Cymbals)
            }
            Role::LeadVocal if has(&["speech", "dialogue", "spoken"]) => Some(Self::Dialogue),
            Role::Music | Role::Lead => {
                if has(&["guitar", "guitars", "git", "gtr"]) {
                    return Some(
                        if has(&["distorted", "distortion", "dist", "crunch", "highgain"]) {
                            Self::DistortedGuitar
                        } else if has(&["acoustic", "ac", "nylon", "steel"]) {
                            Self::AcousticGuitar
                        } else {
                            Self::ElectricGuitar
                        },
                    );
                }
                if has(&["rhodes", "wurlitzer", "wurli", "ep", "organ", "e-piano"])
                    || has(&["electric"]) && has(&["piano", "keys"])
                {
                    Some(Self::ElectricPiano)
                } else if has(&["piano", "grand", "keys"]) {
                    Some(Self::Piano)
                } else if has(&["cello", "contrabass"]) || has(&["low"]) && has(&["strings"]) {
                    Some(Self::LowStrings)
                } else if has(&["strings", "violin", "viola", "violins"]) {
                    Some(Self::HighStrings)
                } else if has(&["tuba", "trombone", "euphonium"])
                    || has(&["low"]) && has(&["brass"])
                {
                    Some(Self::LowBrass)
                } else if has(&["brass", "trumpet", "flugelhorn"]) {
                    Some(Self::HighBrass)
                } else if has(&["pad", "pads"]) {
                    Some(Self::SynthPad)
                } else if has(&["synth", "synths", "synthlead"]) {
                    Some(Self::SynthLead)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn fallback(role: Role) -> Option<Self> {
        Some(match role {
            Role::Bass => Self::Bass,
            Role::Kick => Self::Kick,
            Role::Snare | Role::SnareTop | Role::SnareBottom => Self::Snare,
            Role::AcousticGuitar => Self::AcousticGuitar,
            Role::ElectricGuitar => Self::ElectricGuitar,
            Role::DistortedGuitar => Self::DistortedGuitar,
            Role::Drums | Role::Overheads => Self::Drums,
            Role::LeadVocal | Role::BackingVocal => Self::Vocals,
            Role::Pad => Self::SynthPad,
            Role::Music | Role::Lead => Self::Instrument,
            Role::InstrumentBus => Self::InstrumentBus,
            Role::VocalBus => Self::VocalBus,
            Role::BassBus => Self::BassBus,
            Role::DrumBus => Self::DrumBus,
            Role::MixBus | Role::Bus => Self::MixBus,
            Role::Unknown | Role::Return | Role::General => return None,
        })
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Deserialize), serde(deny_unknown_fields))]
pub(super) struct Dynamics {
    pub ratio: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
}

#[cfg_attr(test, derive(Deserialize), serde(deny_unknown_fields))]
struct Tonal {
    centre: [f64; quality::HZ.len()],
    upper: [f64; quality::HZ.len()],
}

#[cfg_attr(test, derive(Deserialize), serde(deny_unknown_fields))]
pub(super) struct Profile {
    tonal: Option<Tonal>,
    pub dynamics: Option<Dynamics>,
}

#[cfg(test)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pack {
    profiles: BTreeMap<Kind, Profile>,
}

#[derive(Default)]
pub(super) enum Library {
    #[default]
    BuiltIn,
    #[cfg(test)]
    Absent,
    #[cfg(test)]
    Loaded(Pack),
}
impl Library {
    pub fn status(&self) -> &'static str {
        match self {
            Self::BuiltIn => "27 built-in references",
            #[cfg(test)]
            Self::Absent | Self::Loaded(_) => "",
        }
    }

    pub fn count(&self) -> usize {
        match self {
            Self::BuiltIn => built_in::PROFILES.len(),
            #[cfg(test)]
            Self::Absent => 0,
            #[cfg(test)]
            Self::Loaded(pack) => pack.profiles.len(),
        }
    }

    pub fn get(&self, track: &Track, project: &Project) -> Option<(Kind, &Profile)> {
        let role = track.role;
        let kind = Kind::named(role, &track.name)
            .or_else(|| {
                let mut suggestions = project
                    .channels
                    .iter()
                    .filter(|ch| ch.enabled && ch.mixer_track == track.id)
                    .filter_map(|ch| {
                        Kind::named(role, ch.name.as_deref().unwrap_or_default()).or_else(|| {
                            let name = ch.sample_path.as_deref()?.rsplit(['/', '\\']).next()?;
                            Kind::named(role, name)
                        })
                    });
                let first = suggestions.next()?;
                suggestions.all(|kind| kind == first).then_some(first)
            })
            .or_else(|| Kind::fallback(role))?;
        match self {
            Self::BuiltIn => Some((kind, &built_in::PROFILES[kind as usize])),
            #[cfg(test)]
            Self::Absent => None,
            #[cfg(test)]
            Self::Loaded(pack) => pack.profiles.get(&kind).map(|profile| (kind, profile)),
        }
    }
}

#[cfg(test)]
impl Pack {
    pub(super) fn parse(data: &[u8]) -> Result<Self, ()> {
        let pack: Self = serde_json::from_slice(data).map_err(|_| ())?;
        if pack.profiles.is_empty()
            || !pack.profiles.values().all(|p| {
                (p.tonal.is_some() || p.dynamics.is_some())
                    && p.tonal.as_ref().is_none_or(|t| {
                        t.centre
                            .into_iter()
                            .zip(t.upper)
                            .all(|(c, u)| (-90.0..=0.0).contains(&c) && (c..=6.0).contains(&u))
                    })
                    && p.dynamics.is_none_or(|d| {
                        (1.0..=4.0).contains(&d.ratio)
                            && (1.0..=80.0).contains(&d.attack_ms)
                            && (40.0..=300.0).contains(&d.release_ms)
                    })
            })
        {
            return Err(());
        }
        Ok(pack)
    }
}

impl Profile {
    /// Compare relative band energy on active windows. A cut requires sustained
    /// excess over the upper reference bound and a second audible band. This
    /// avoids treating a single fundamental or a short drum hit as a tonal fault.
    pub(super) fn excess(
        &self,
        level: &Level,
        skip: [bool; quality::HZ.len()],
    ) -> Option<(usize, f64)> {
        let tonal = self.tonal.as_ref()?;
        let gate = (level.rms(0.5) - 14.).max(-60.) as f32;
        let frames: Vec<_> = level.frames.iter().filter(|f| f.rms > gate).collect();
        if frames.len() < 25 {
            return None;
        }
        let observed = std::array::from_fn::<_, { quality::HZ.len() }, _>(|band| {
            quality::quantile(frames.iter().map(|f| f64::from(f.bands[band] - f.rms)), 0.5)
        });
        if observed.iter().filter(|&&db| db > -15.).count() < 2 {
            return None;
        }
        observed
            .into_iter()
            .zip(tonal.upper)
            .enumerate()
            .filter_map(|(band, (measured, upper))| {
                let excess = measured - upper;
                (!skip[band] && measured > -16. && tonal.centre[band] > -35. && excess > 2.5)
                    .then_some((band, excess))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

pub(super) fn label(kind: Kind) -> &'static str {
    kind.label()
}

pub(crate) fn startup_profile_count() -> usize {
    Library::default().count()
}
