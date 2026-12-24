// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::core::{Document, Edge, Macro, Node};
use crate::plugins::{Available, create_nested};

pub(super) struct Patch {
    pub name: &'static str,
    pub effects: &'static [&'static str],
    // Stereo connections as (source, destination, level in dB).
    cables: &'static [(u32, u32, i8)],
    // Each factory macro controls one real, named child parameter.
    controls: &'static [(u32, &'static str, &'static str, f64)],
    pub parallel: bool,
}
pub(super) const PATCHES: &[Patch] = &[
    Patch {
        name: "Velvet Orbit",
        effects: &["ML Chorus", "ML Reverb"],
        parallel: true,
        cables: &[(0, 2, 0), (0, 3, 0), (2, 1, -4), (3, 1, -9)],
        controls: &[
            (2, "Depth", "Movement", 0.48),
            (2, "Stereo", "Spread", 0.66),
            (3, "Room size", "Space", 0.58),
            (3, "Wet level", "Bloom", 0.42),
        ],
    },
    Patch {
        name: "Ember Echo",
        effects: &["ML Fast Distortion", "ML Delay", "ML Reverb"],
        parallel: false,
        cables: &[(0, 2, 0), (2, 3, -2), (3, 4, 0), (4, 1, -1)],
        controls: &[
            (2, "Mix", "Drive blend", 0.22),
            (3, "Feedback level", "Repeats", 0.36),
            (3, "Output wet", "Echo", 0.30),
            (4, "Wet level", "Air", 0.18),
        ],
    },
    Patch {
        name: "Parallel Crush",
        effects: &["ML Fast Distortion", "ML Soft Clipper"],
        parallel: true,
        cables: &[(0, 1, -3), (0, 2, 0), (2, 3, 0), (3, 1, -9)],
        controls: &[
            (2, "Pre amp", "Drive", 0.70),
            (2, "Threshold", "Threshold", 0.35),
            (2, "Mix", "Distortion", 0.88),
        ],
    },
    Patch {
        name: "Glass Corridor",
        effects: &["ML Delay", "ML Chorus"],
        parallel: false,
        cables: &[(0, 2, 0), (2, 3, 0), (3, 1, -2)],
        controls: &[
            (2, "Feedback cutoff", "Tone", 0.58),
            (2, "Feedback level", "Feedback", 0.42),
            (2, "Output wet", "Echo", 0.45),
            (3, "Depth", "Drift", 0.28),
        ],
    },
    Patch {
        name: "Prism Circuit",
        effects: &[
            "ML Tape",
            "ML Chorus",
            "ML Fast Distortion",
            "ML Reverb",
            "ML Delay",
        ],
        parallel: true,
        cables: &[
            (0, 2, 0),
            (2, 3, 0),
            (2, 4, 0),
            (3, 5, 0),
            (4, 6, -3),
            (5, 1, -5),
            (6, 1, -8),
        ],
        controls: &[
            (3, "Depth", "Movement", 0.58),
            (3, "Stereo", "Spread", 0.72),
            (4, "Pre amp", "Drive", 0.62),
            (4, "Mix", "Drive blend", 0.34),
            (5, "Room size", "Space", 0.63),
            (5, "Wet level", "Bloom", 0.38),
            (6, "Feedback level", "Repeats", 0.35),
            (6, "Output wet", "Echo", 0.30),
        ],
    },
];

pub(super) fn document(index: usize, effects: &[Available], rate: u32) -> Result<Document, String> {
    let patch = PATCHES.get(index).ok_or("Unknown factory patch")?;
    let mut doc = Document {
        title: Some(patch.name.into()),
        ..Document::default()
    };
    for (i, &name) in patch.effects.iter().enumerate() {
        let id = i as u32 + 2;
        let effect = effects
            .iter()
            .find(|a| a.desc.name == name && crate::project_plugins::is_builtin(&a.desc))
            .ok_or_else(|| format!("{name} is unavailable"))?;
        let plugin = create_nested(effect)?;
        let mut plugin = plugin
            .lock()
            .map_err(|_| format!("{name} is unavailable"))?;
        if !plugin.activate(rate) {
            return Err(format!("{name} could not start"));
        }
        for (slot, &(_, parameter, label, value)) in
            patch.controls.iter().enumerate().filter(|(_, c)| c.0 == id)
        {
            let param = (0..plugin.param_count())
                .filter_map(|n| plugin.param_info(n))
                .find(|p| p.name.eq_ignore_ascii_case(parameter) && !p.read_only)
                .ok_or_else(|| format!("{name} does not expose {parameter}"))?;
            if !plugin.set_param(param.id, value) {
                return Err(format!("{name} rejected {parameter}"));
            }
            doc.macros[slot] = Macro {
                name: label.into(),
                node: id,
                param: param.id,
                low: 0.,
                high: 1.,
                value: plugin.param_value(param.id).unwrap_or(value),
            };
        }
        // A linked CLAP accepts host parameters into its queue. Flush those
        // changes before capturing state and read back its quantized values.
        plugin.idle();
        for m in doc.macros.iter_mut().filter(|m| m.node == id) {
            m.value = plugin
                .param_value(m.param)
                .ok_or("Factory parameter unavailable")?;
        }
        doc.nodes.push(Node {
            id,
            uid: effect.desc.uid(),
            name: name.into(),
            state: plugin
                .save_state()
                .ok_or_else(|| format!("{name} could not save its settings"))?,
            x: 0.,
            y: 0.,
            gain: 1.,
            bypass: false,
        });
    }
    doc.next_id = 2 + doc.nodes.len() as u32;
    doc.edges = patch
        .cables
        .iter()
        .map(|&(from, to, db)| Edge {
            db,
            ..Edge::new(from, to, false)
        })
        .collect();
    doc.validate()?;
    doc.arrange();
    Ok(doc)
}
