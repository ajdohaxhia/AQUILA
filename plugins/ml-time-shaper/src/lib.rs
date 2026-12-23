// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

#![allow(semicolon_in_expressions_from_non_local_macros)]
#[cfg(not(feature = "linked"))]
use nih_plug::prelude::*;
pub type Effect = ml_performance_core::time::TimeShaper;
pub use os_plugkit::visibility::TIME_SHAPER_VISUALS as VISIBILITY;
pub use os_plugkit::visibility::TIME_SHAPER_LIBRARY as LIBRARY_VISIBILITY;
pub use os_plugkit::visibility::TIME_SHAPER_RHYTHM as RHYTHM_VISIBILITY;
#[cfg(not(feature = "linked"))]
nih_export_clap!(Effect);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(Effect);
os_plugkit::linked_clap_entry!(Effect);
