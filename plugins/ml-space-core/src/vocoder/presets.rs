// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Settings, VOCODER};
use std::path::PathBuf;
pub const NAMES: [&str; 10] = [
    "Midnight Choir",
    "Chrome Robot",
    "Sunset Talkbox",
    "Glass Cathedral",
    "Whisper Circuit",
    "Wide Harmonies",
    "Radio Operator",
    "Frozen Halo",
    "Analog Brass",
    "Classic 16",
];
pub fn factory(index: usize) -> Settings {
    let mut p: Settings = std::array::from_fn(|i| VOCODER.settings[i].start);
    // The carrier starts on a fixed root so playing a vocal immediately produces sound.
    let values: &[(usize, i32)] = match index {
        0 => &[
            (14, 20),
            (15, 68),
            (16, 115),
            (19, 3),
            (20, 14),
            (21, 18),
            (22, 7),
            (23, 10),
            (28, 8),
            (29, 32),
            (30, 14),
            (31, 26),
            (8, -10),
        ],
        1 => &[
            (1, 43),
            (4, 740),
            (12, 2),
            (13, 45),
            (14, -25),
            (15, 45),
            (18, 1),
            (28, 48),
        ],
        2 => &[
            (10, 2),
            (12, 4),
            (13, 76),
            (14, 17),
            (15, 60),
            (18, 3),
            (27, 35),
            (28, 30),
            (29, 13),
        ],
        3 => &[
            (9, 2),
            (11, 1),
            (12, 25),
            (13, 420),
            (19, 4),
            (20, 23),
            (23, 15),
            (31, 68),
            (30, 22),
        ],
        4 => &[
            (9, 2),
            (12, 3),
            (13, 75),
            (22, 93),
            (15, 86),
            (16, 150),
            (29, 20),
        ],
        5 => &[
            (11, 1),
            (23, 9),
            (19, 5),
            (16, 170),
            (20, 31),
            (12, 21),
            (13, 200),
            (29, 45),
            (31, 38),
        ],
        6 => &[
            (9, 0),
            (2, 0),
            (3, 68),
            (4, 760),
            (5, 540),
            (28, 45),
            (6, 430),
        ],
        7 => &[
            (9, 2),
            (13, 740),
            (14, 50),
            (23, 16),
            (22, 25),
            (30, 44),
            (31, 63),
        ],
        8 => &[
            (23, 3),
            (21, 32),
            (19, 3),
            (27, 44),
            (12, 36),
            (29, 22),
            (28, 12),
        ],
        _ => &[(9, 0)],
    };
    if index == 0 {
        // Smooth low-mid boost, midrange dip and a presence peak for the choir.
        p[35..].copy_from_slice(&[
            -28, -19, -7, 5, 15, 18, 11, 3, -8, -18, -27, -29, -21, -4, 13, 26, 33, 29, 15, -3,
            -16, -25, -22, -9, 4, 15, 21, 18, 10, 2, -4, -7,
        ]);
    }
    for &(k, v) in values {
        p[k] = v;
    }
    p
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Library {
    pub user: Vec<Vec<i32>>,
    pub stars: Vec<usize>,
}
impl Library {
    fn path() -> Option<PathBuf> {
        os_paths::user_file("ML Vocoder presets.json")
    }
    pub fn load() -> Self {
        let mut data: Self = Self::path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        data.user.retain(|p| {
            p.len() == VOCODER.settings.len()
                && p.iter()
                    .zip(VOCODER.settings)
                    .all(|(&x, s)| x >= s.range.0 && x <= s.range.1)
        });
        data
    }
    pub fn store(&self) -> bool {
        let Some(path) = Self::path() else {
            return false;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(path, serde_json::to_vec(self).unwrap()).is_ok()
    }
    pub fn len(&self) -> usize {
        NAMES.len() + self.user.len()
    }
    pub fn label(&self, index: usize) -> String {
        NAMES
            .get(index)
            .map(|name| name.to_string())
            .unwrap_or_else(|| format!("User {:02}", index + 1 - NAMES.len()))
    }
    pub fn patch(&self, index: usize) -> Settings {
        if index < NAMES.len() {
            factory(index)
        } else {
            self.user[index - NAMES.len()]
                .as_slice()
                .try_into()
                .unwrap()
        }
    }
}
