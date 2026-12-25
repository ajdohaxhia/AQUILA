// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;

/// Keep well-staged material in its current range. Leave very quiet material
/// alone, where a silent or intentionally distant recording may dominate.
fn trim(level: &Level) -> f64 {
    let peak = level.true_peak;
    if peak > -4. {
        (-8. - peak).max(-8.)
    } else if peak < -24. && level.rms(0.75) > -42. {
        (-20. - peak).min(4.)
    } else {
        0.
    }
}

pub(super) fn prepare(app: &mut App) {
    let source = app.mix_assistant.source.as_ref().unwrap();
    let project = source.render.clone();
    let rate = source.rate;
    let form = form(app).unwrap();
    let levels = form.staging_levels.as_ref().unwrap();
    let analysis = form.analysis.as_ref().unwrap();
    let mut skipped = Vec::new();
    let plans: Vec<_> = analysis
        .tracks
        .iter()
        .filter(|t| staging_eligible(t, form))
        .filter_map(|track| {
            let level = levels.get(&track.id)?;
            let gain = trim(level);
            if gain == 0. {
                return None;
            }
            if !processing::can_append(&project, track.id) {
                skipped.push(track.name.clone());
                return None;
            }
            Some((
                track.id,
                vec![processing::gain_recipe(
                    gain,
                    format!(
                        "Gain staging: {gain:+.1} dB at {:.1} dBTP before the fader",
                        level.true_peak
                    ),
                )],
            ))
        })
        .collect();
    if !skipped.is_empty() {
        form.analysis.as_mut().unwrap().notes.push(format!(
            "Gain staging skipped on {}. Enable insert effects or free a trailing slot.",
            skipped.join(", ")
        ));
    }
    let additions = match processing::prepare(app, plans, &project, rate) {
        Ok(a) => a,
        Err(e) => return static_balance(app, &e),
    };
    if additions.is_empty() {
        return process_choices(app, additions);
    }
    let form = super::form(app).unwrap();
    if form.level_pass == LevelPass::Stage && !form.has_effects() {
        return start_buses(app, Vec::new(), additions);
    }
    queue_check(
        app,
        &project,
        rate,
        &[],
        &additions,
        Stage::Staged(additions.clone()),
        None,
    );
}

fn staging_eligible(track: &Track, form: &Form) -> bool {
    included(track, &form.selected, form.selection_only)
        && !track.role.is_bus()
        && track.role != Role::Return
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_staging_is_bounded_and_leaves_existing_headroom() {
        let level = |true_peak| Level {
            true_peak,
            ..Level::default()
        };
        assert_eq!(trim(&level(-9.)), 0.);
        assert_eq!(trim(&level(-1.)), -7.);
        assert_eq!(trim(&level(14.)), -8.);
        assert_eq!(trim(&level(-60.)), 0.);
    }
}
