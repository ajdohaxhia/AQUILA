// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML instrument artwork identifiers. These are native metadata, not FL Studio icon numbers.
pub const FIRST: u16 = 0xe000;
pub const COUNT: usize = 16;
pub const fn is_native(id:u16)->bool {id>=FIRST && id<FIRST+COUNT as u16}
