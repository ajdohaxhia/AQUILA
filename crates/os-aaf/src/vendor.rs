// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Read-only extraction. See vendor/README.md for provenance and scope.
#![allow(dead_code)]

#[path = "../vendor/aaf/mod.rs"]
pub mod aaf;
#[path = "../vendor/cfb/mod.rs"]
pub mod cfb;
#[path = "../vendor/error.rs"]
mod error;
#[path = "../vendor/model.rs"]
pub mod model;
#[path = "../vendor/path.rs"]
mod path;
#[path = "../vendor/report.rs"]
mod report;
#[path = "../vendor/time.rs"]
pub mod time;

pub use error::{Error, Result};
pub use report::Report;
