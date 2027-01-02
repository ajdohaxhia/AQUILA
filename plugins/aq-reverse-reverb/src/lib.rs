// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Reverse Reverb: standalone CLAP/VST3 wrapper around the shared AQ Suite implementation.

pub use aq_suite::plugins::aq_reverse_reverb::Plugin;
pub type ReverseReverb = aq_suite::AqFx<Plugin>;

use nih_plug::prelude::*;
nih_export_clap!(ReverseReverb);
nih_export_vst3!(ReverseReverb);
