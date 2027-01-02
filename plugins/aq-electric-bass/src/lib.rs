// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Electric Bass: standalone CLAP/VST3 wrapper around the shared AQ Suite implementation.

pub use aq_suite::plugins::aq_electric_bass::Plugin;
pub type ElectricBass = aq_suite::AqInstrument<Plugin>;

use nih_plug::prelude::*;
nih_export_clap!(ElectricBass);
nih_export_vst3!(ElectricBass);
