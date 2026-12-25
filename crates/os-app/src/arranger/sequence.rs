// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use serde_json::Value;
pub struct Source {
    pub id: u16,
    pub name: String,
    pub accents: Vec<(usize, f64)>,
}
impl Source {
    pub fn pattern(&self, ppq: u16) -> Pattern {
        Pattern {
            length: Some(u32::from(ppq.max(1)) * 4),
            controls: vec![os_model::ControlPoint::new(
                0,
                self.id,
                os_model::ControlPoint::SEQUENCE_GATE,
                1,
            )],
            ..Default::default()
        }
    }
}
pub fn available(app: &App) -> Vec<Source> {
    app.state
        .project
        .channels
        .iter()
        .enumerate()
        .filter_map(|(row, ch)| {
            let wrapped = crate::project_plugins::wrapped_channel(ch);
            if !app
                .plugins
                .descriptor(row)
                .is_some_and(|d| d.id == ml_drums::ID)
                && !wrapped.as_ref().is_some_and(|v| v.name == ml_drums::NAME)
            {
                return None;
            }
            let blob = app
                .plugins
                .state(row)
                .or_else(|| wrapped.map(|p| p.state))?;
            let body = if blob.starts_with(b"{") {
                blob.as_slice()
            } else {
                blob.get(8..)?
            };
            let state: Value = serde_json::from_slice(body).ok()?;
            let kit: Value =
                serde_json::from_str(state["fields"]["plugin-state"].as_str()?).ok()?;
            let bank = &kit["kit"]["patterns"];
            let active = bank["active"].as_u64()? as usize;
            let pattern = bank["patterns"].get(active)?;
            let lanes = pattern["lanes"].as_array()?;
            let swing = pattern["swing"].as_f64().unwrap_or(0.);
            let solo = lanes.iter().any(|l| l["solo"] == true);
            let mut accents = vec![];
            for lane in lanes
                .iter()
                .filter(|l| l["muted"] != true && (!solo || l["solo"] == true))
            {
                for (i, step) in lane["steps"].as_array()?.iter().enumerate() {
                    if step["enabled"] == true {
                        accents.push((i, if i % 2 == 1 { swing * 0.5 } else { 0. }));
                    }
                }
            }
            if accents.is_empty() {
                return None;
            }
            Some(Source {
                id: ch.index,
                name: format!(
                    "{} · sequence {}",
                    ch.name.as_deref().unwrap_or(ml_drums::NAME),
                    active + 1
                ),
                accents,
            })
        })
        .collect()
}
