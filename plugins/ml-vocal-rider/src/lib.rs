// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

pub use aquila_fx::MlVocalRider;
#[cfg(not(feature = "linked"))]
use nih_plug::prelude::*;
#[cfg(not(feature = "linked"))]
nih_export_clap!(MlVocalRider);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(MlVocalRider);
os_plugkit::linked_clap_entry!(MlVocalRider);
