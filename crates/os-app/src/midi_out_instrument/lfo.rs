// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The menu of ML MIDI Out's tempo-synced modulation (`os_session::midi_out_instrument::lfo`).
use crate::{
    app::State,
    params::PCmd,
    playlist::{Cmd, Mark, PItem},
};
pub(crate) use os_session::midi_out_instrument::lfo::VISIBILITY;
use os_session::midi_out_instrument::lfo::{CC, DELAY, DEPTH, ENABLED, LAST_CC, SPEED, Settings, normalized, param_text, steps};

pub(super) fn menu(s: &State, row: usize) -> PItem {
    let value = |index| {
        crate::params::param_value(s, row, index)
            .or_else(|| Settings::default().value(index))
            .unwrap_or_default()
    };
    let item = |index, option| {
        let v = normalized(index, option);
        PItem::new(
            param_text(index, v).unwrap_or_default(),
            Cmd::Param(PCmd::Set(row, index, v)),
        )
        .mark(Mark::Radio((value(index) - v).abs() < 1e-6))
    };
    let sub = |label, index, choices| {
        PItem::sub(
            format!(
                "{label} · {}",
                param_text(index, value(index)).unwrap_or_default()
            ),
            choices,
        )
    };
    let controllers = (0..=LAST_CC)
        .step_by(16)
        .map(|from| {
            let to = (from + 15).min(LAST_CC);
            PItem::sub(
                format!("CC {from}–{to}"),
                (from..=to).map(|cc| item(CC, cc)).collect(),
            )
        })
        .collect();
    let enabled = value(ENABLED) >= 0.5;
    PItem::sub(
        "Tempo-synced LFO",
        vec![
            PItem::new(
                "Enabled",
                Cmd::Param(PCmd::Set(row, ENABLED, if enabled { 0. } else { 1. })),
            )
            .mark(Mark::Check(enabled)),
            sub("Controller", CC, controllers),
            sub(
                "Speed",
                SPEED,
                (0..=steps(SPEED)).map(|k| item(SPEED, k)).collect(),
            ),
            sub(
                "Delay",
                DELAY,
                (0..=steps(DELAY)).map(|k| item(DELAY, k)).collect(),
            ),
            sub(
                "Depth",
                DEPTH,
                (0..=100).step_by(5).map(|k| item(DEPTH, k)).collect(),
            ),
        ],
    )
}
