// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Expose six physical strings to a single-channel SFZ renderer. Private keys
//! select a sample zone. Project notes and the Piano Roll retain concert pitch.
use std::{fs, io, path::Path};
const TUNING: [u8; 6] = [40, 45, 50, 55, 59, 64];
pub fn prepare(path: &Path) -> io::Result<()> {
    let text = fs::read_to_string(path)?;
    let mut map = String::new();
    let mut channel = 0usize;
    for line in text.lines() {
        if let Some(value) = line.trim().strip_prefix("<master> lochan=") {
            channel = value
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            if !(1..=7).contains(&channel) {
                return Err(io::Error::other("Invalid guitar string zone"));
            }
            if channel > 1 {
                map.push_str("<master>\n");
            }
            continue;
        }
        if channel == 1 {
            continue;
        }
        if let Some(region) = line.trim_start().strip_prefix("<region> key=") {
            let (pitch, rest) = region
                .split_once(' ')
                .ok_or_else(|| io::Error::other("Invalid string region"))?;
            let key: u8 = pitch.parse().map_err(io::Error::other)?;
            let string = channel
                .checked_sub(2)
                .ok_or_else(|| io::Error::other("Missing string zone"))?;
            let fret = key
                .checked_sub(TUNING[string])
                .filter(|&f| f <= 20)
                .ok_or_else(|| io::Error::other("Unexpected fret"))?;
            map.push_str(&format!(
                "<region> key={} {rest}\n",
                string * 21 + usize::from(fret)
            ));
        } else {
            map.push_str(line);
            map.push('\n');
        }
    }
    if channel != 7 {
        return Err(io::Error::other("Incomplete guitar map"));
    }
    fs::write(path.with_extension("mlstrings.sfz"), map)
}
pub struct Strings {
    allowed: [bool; 126],
    held: [Option<u8>; 6],
}
impl Strings {
    pub fn read(path: &Path) -> io::Result<Self> {
        let mut allowed = [false; 126];
        for line in fs::read_to_string(path)?.lines() {
            if let Some(value) = line.strip_prefix("<region> key=") {
                let index: usize = value
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .parse()
                    .map_err(io::Error::other)?;
                *allowed
                    .get_mut(index)
                    .ok_or_else(|| io::Error::other("Invalid private string key"))? = true;
            }
        }
        Ok(Self {
            allowed,
            held: [None; 6],
        })
    }
    pub fn reset(&mut self) {
        self.held.fill(None);
    }
    pub fn key(&mut self, pitch: u8, on: bool) -> Option<u8> {
        let current = self.held.iter().position(|p| *p == Some(pitch));
        let string = if on {
            current.or_else(|| {
                (0..6)
                    .filter(|&i| {
                        pitch
                            .checked_sub(TUNING[i])
                            .is_some_and(|f| f <= 20 && self.allowed[i * 21 + usize::from(f)])
                    })
                    .min_by_key(|&i| (self.held[i].is_some(), pitch - TUNING[i]))
            })?
        } else {
            current?
        };
        self.held[string] = on.then_some(pitch);
        Some(string as u8 * 21 + (pitch - TUNING[string]))
    }
}
