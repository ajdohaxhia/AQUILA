// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! AQ Suite runtime and plugin catalog.

extern crate self as aq_suite;

pub mod audit;
pub mod bench;
pub mod bend;
pub mod core;
pub mod curve;
pub mod drumset;
pub mod finish;
pub mod gate1;
pub mod graph;
#[macro_use]
pub mod kit;
pub mod loudness;
pub mod machine;
pub mod picture;
pub mod presets;
pub mod runtime;
pub mod shots;
pub mod tape;
pub mod voices;
pub mod plugins;
pub mod registry;

pub use runtime::{AqEffectPlugin, AqInstrument, AqFx, AqFxCore, AqInstrumentPlugin, AqPluginMeta};
pub use nih_plug;
