// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Acid Bass: standalone CLAP/VST3 wrapper around the shared AQ Suite implementation.

pub use aq_suite::plugins::aq_acid_bass::Plugin;
pub type AcidBass = aq_suite::AqInstrument<Plugin>;

use nih_plug::prelude::*;
nih_export_clap!(AcidBass);
nih_export_vst3!(AcidBass);
