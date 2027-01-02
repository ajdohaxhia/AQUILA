// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Spectrum Lab: standalone CLAP/VST3 wrapper around the shared AQ Suite implementation.

pub use aq_suite::plugins::aq_spectrum_lab::Plugin;
pub type SpectrumLab = aq_suite::AqFx<Plugin>;

use nih_plug::prelude::*;
nih_export_clap!(SpectrumLab);
nih_export_vst3!(SpectrumLab);
