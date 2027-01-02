// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Ring Mod: standalone CLAP/VST3 wrapper around the shared AQ Suite implementation.

pub use aq_suite::plugins::aq_ring_mod::Plugin;
pub type RingMod = aq_suite::AqFx<Plugin>;

use nih_plug::prelude::*;
nih_export_clap!(RingMod);
nih_export_vst3!(RingMod);
