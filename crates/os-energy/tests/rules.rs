// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Rule proofs: the validator catches deliberately broken plans (so the tests can fail), the
//! lift before a jump removes the drums and honours its documented exceptions, calm parts are
//! defined and respected, sections follow the line, and the 8-bar grid works.

mod common;

use common::{make_parts, BusyMode, Rng};
use os_energy::{calm_indices, plan, violations, Part, PartKind, Plan, Rules, Section, SectionKind};

fn four_parts(bars: usize) -> Vec<Part> {
    vec![
        Part::new(PartKind::Drums, 1.0, vec![0.9; bars]),
        Part::new(PartKind::Bass, 0.8, vec![0.7; bars]),
        Part::new(PartKind::Chords, 0.6, vec![0.55; bars]),
        Part::new(PartKind::Voice, 0.3, vec![0.25; bars]),
    ]
}

fn blocks_line(values: &[f32], block: usize) -> Vec<f32> {
    let mut out = Vec::new();
    for &v in values {
        for _ in 0..block {
            out.push(v);
        }
    }
    out
}

#[test]
fn validator_catches_broken_plans() {
    let rules = Rules::default();
    let parts = four_parts(16);
    let line = blocks_line(&[0.2, 0.5, 0.9, 0.1], 4);
    let good = plan(&parts, 16, &line, &rules);
    assert!(violations(&parts, 16, &line, &rules, &good).is_empty());

    // Off-grid start and end.
    let mut bad = good.clone();
    bad.spans[0] = vec![(1, 8)];
    let v = violations(&parts, 16, &line, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("not on the 4-bar grid")), "{v:?}");

    // Length not a multiple of the grid.
    let mut bad = good.clone();
    bad.spans[0] = vec![(0, 2)];
    let v = violations(&parts, 16, &line, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("positive multiple")), "{v:?}");

    // Adjacent spans (no gap) and reversed span.
    let mut bad = good.clone();
    bad.spans[0] = vec![(0, 8), (8, 16)];
    let v = violations(&parts, 16, &line, &rules, &bad);
    assert!(!v.is_empty(), "{v:?}");
    let mut bad = good.clone();
    bad.spans[0] = vec![(8, 4)];
    let v = violations(&parts, 16, &line, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("empty or reversed")), "{v:?}");

    // Past the loop and wrong number of span lists.
    let mut bad = good.clone();
    bad.spans[0] = vec![(0, 20)];
    let v = violations(&parts, 16, &line, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("past the loop")), "{v:?}");
    let mut bad = good.clone();
    bad.spans.pop();
    let v = violations(&parts, 16, &line, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("span lists for")), "{v:?}");

    // Line at 1 with a missing part.
    let one = vec![1.0f32; 8];
    let mut bad = plan(&parts, 8, &one, &rules);
    bad.spans[1].clear();
    let v = violations(&parts, 8, &one, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("line is 1")), "{v:?}");

    // Line at 0: silent loop, too many parts, non-calm part.
    let zero = vec![0.0f32; 8];
    let mut bad = plan(&parts, 8, &zero, &rules);
    for s in &mut bad.spans {
        s.clear();
    }
    let v = violations(&parts, 8, &zero, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("line is 0")), "{v:?}");
    let mut bad = plan(&parts, 8, &zero, &rules);
    bad.spans[0] = vec![(0, 8)]; // Drums is not calm
    bad.spans[2] = vec![(0, 8)]; // Chords is not calm
    bad.spans[3] = vec![(0, 8)]; // three parts
    let v = violations(&parts, 8, &zero, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("need 1 or 2 calm parts")), "{v:?}");
    assert!(v.iter().any(|m| m.contains("not calm")), "{v:?}");

    // Drums before a jump up: take the no-lift plan and force drums and bass through the
    // block before the jump at bar 8.
    let no_lift = Rules { lift_before_jump: false, ..rules };
    let mut bad = plan(&parts, 16, &line, &no_lift);
    bad.spans[0] = vec![(0, 16)];
    bad.spans[1] = vec![(0, 16)];
    let v = violations(&parts, 16, &line, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("bars 4..8") && m.contains("jump up")), "{v:?}");

    // Broken sections: missing last section, shifted start.
    let mut bad = good.clone();
    bad.sections.pop();
    let v = violations(&parts, 16, &line, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("sections cover")), "{v:?}");
    let mut bad = good.clone();
    bad.sections[0].at = 1;
    let v = violations(&parts, 16, &line, &rules, &bad);
    assert!(v.iter().any(|m| m.contains("expected 0")), "{v:?}");

    // The validator is not vacuous: even the good plan can be broken in one byte of intent.
    assert!(violations(&parts, 16, &line, &rules, &good).is_empty());
}

#[test]
fn lift_removes_drums_in_the_block_before_a_jump() {
    let rules = Rules::default();
    let parts = four_parts(16);
    // Blocks: 0.2, 0.2, 0.9, 0.9. The jump up is from block 1 to block 2, i.e. at bar 8.
    let line = blocks_line(&[0.2, 0.2, 0.9, 0.9], 4);
    let p = plan(&parts, 16, &line, &rules);
    assert!(!p.active_at(0, 7), "drums must be off on the bar right before the jump");
    assert!(!p.active_at(0, 4), "the whole block before the jump is lifted");
    assert!(p.active_at(0, 8), "drums return at the jump");
    assert!(violations(&parts, 16, &line, &rules, &p).is_empty());

    // With the rule turned off the same line is accepted without the lift.
    let no_lift = Rules { lift_before_jump: false, ..rules };
    let p_nl = plan(&parts, 16, &line, &no_lift);
    assert!(violations(&parts, 16, &line, &no_lift, &p_nl).is_empty());

    // A block containing a 1.0 bar is all-on; the lift still clears the block before it.
    let line = blocks_line(&[0.2, 0.2, 1.0, 1.0], 4);
    let p = plan(&parts, 16, &line, &rules);
    assert!(!p.active_at(0, 7));
    for i in 0..parts.len() {
        for b in 8..16 {
            assert!(p.active_at(i as u32, b), "line 1 block must be all-on");
        }
    }
    assert!(violations(&parts, 16, &line, &rules, &p).is_empty());
}

#[test]
fn zero_block_before_a_jump_keeps_the_calm_floor() {
    let rules = Rules::default();
    let line = blocks_line(&[0.9, 0.0, 0.9, 0.9], 4);

    // Only the drums are calm: they stay at zero, so the lift has nothing else to keep.
    // The validator documents this exception (no non-drum part is active in the block).
    let parts = vec![
        Part::new(PartKind::Drums, 0.2, vec![0.2; 16]),
        Part::new(PartKind::Bass, 0.9, vec![0.8; 16]),
        Part::new(PartKind::Chords, 0.8, vec![0.7; 16]),
    ];
    let p = plan(&parts, 16, &line, &rules);
    for b in 4..8 {
        assert!(p.active_at(0, b), "bar {b}: drums are the only calm part");
        assert_eq!(p.active_count(b), 1);
    }
    assert!(violations(&parts, 16, &line, &rules, &p).is_empty());

    // The drums are calm, but so is the bass: the planner keeps the non-drum calm part
    // and takes the drums out before the jump.
    let parts = vec![
        Part::new(PartKind::Drums, 0.2, vec![0.2; 16]),
        Part::new(PartKind::Bass, 0.3, vec![0.3; 16]),
        Part::new(PartKind::Chords, 0.9, vec![0.8; 16]),
    ];
    let calm = calm_indices(&parts, 16, &rules);
    assert_eq!(calm, vec![0, 1], "drums first (quietest), then bass");
    let p = plan(&parts, 16, &line, &rules);
    for b in 4..8 {
        assert!(!p.active_at(0, b), "bar {b}: drums are lifted");
        assert!(p.active_at(1, b), "bar {b}: bass keeps the calm floor");
        assert_eq!(p.active_count(b), 1);
    }
    assert!(violations(&parts, 16, &line, &rules, &p).is_empty());
}

#[test]
fn calm_definition_and_fallback() {
    let rules = Rules::default();
    assert_eq!(rules.calm_weight, 0.4);
    assert_eq!(rules.calm_busy, 0.5);
    assert_eq!(rules.calm_parts, 2);

    let parts = vec![
        Part::new(PartKind::Extra, 0.2, vec![0.2; 8]),  // calm, presence 0.04
        Part::new(PartKind::Voice, 0.3, vec![0.4; 8]),  // calm, presence 0.12
        Part::new(PartKind::Bass, 0.9, vec![0.8; 8]),   // not calm
        Part::new(PartKind::Drums, 0.45, vec![0.2; 8]), // weight too high
        Part::new(PartKind::Melody, 0.2, vec![0.6; 8]), // busy too high
    ];
    assert_eq!(calm_indices(&parts, 8, &rules), vec![0, 1]);
    assert!((parts[0].mean_busy(8) - 0.2).abs() < 1e-6);
    assert!((parts[0].presence(8) - 0.04).abs() < 1e-6);
    assert_eq!(parts[0].mean_busy(0), 0.0);
    assert_eq!(calm_indices(&[], 8, &rules), Vec::<usize>::new());

    let zero = vec![0.0f32; 8];
    let p = plan(&parts, 8, &zero, &rules);
    for b in 0..8 {
        assert_eq!(p.active_count(b), 2);
        assert!(p.active_at(0, b) && p.active_at(1, b));
    }
    assert!(violations(&parts, 8, &zero, &rules, &p).is_empty());

    // Rules::calm_parts = 1 keeps only the quietest calm part.
    let one = Rules { calm_parts: 1, ..rules };
    let p = plan(&parts, 8, &zero, &one);
    for b in 0..8 {
        assert_eq!(p.active_count(b), 1);
        assert!(p.active_at(0, b));
    }
    assert!(violations(&parts, 8, &zero, &one, &p).is_empty());

    // No part is calm: the quietest part is the fallback calm part.
    let heavy = vec![
        Part::new(PartKind::Drums, 0.9, vec![0.8; 8]),
        Part::new(PartKind::Bass, 0.7, vec![0.9; 8]), // presence 0.63, the quietest
        Part::new(PartKind::Chords, 0.95, vec![0.85; 8]),
    ];
    let calm = calm_indices(&heavy, 8, &rules);
    assert_eq!(calm, vec![1]);
    let p = plan(&heavy, 8, &zero, &rules);
    for b in 0..8 {
        assert_eq!(p.active_count(b), 1);
        assert!(p.active_at(1, b));
    }
    assert!(violations(&heavy, 8, &zero, &rules, &p).is_empty());

    // calm_parts outside 1..=2 is clamped.
    let rules_bad = Rules { calm_parts: 0, ..Rules::default() };
    assert_eq!(rules_bad.sanitized().calm_parts, 1);
    let rules_bad = Rules { calm_parts: 9, ..Rules::default() };
    assert_eq!(rules_bad.sanitized().calm_parts, 2);
}

#[test]
fn sections_follow_the_line() {
    let rules = Rules::default();
    let parts = four_parts(32);

    // Four 4-bar blocks: calm, building, peak, falling.
    let line = blocks_line(&[0.1, 0.3, 0.9, 0.3], 4);
    let p = plan(&parts, 16, &line, &rules);
    let kinds: Vec<SectionKind> = p.sections.iter().map(|s| s.kind).collect();
    assert_eq!(kinds, vec![SectionKind::Calm, SectionKind::Build, SectionKind::Peak, SectionKind::Fall]);
    assert_eq!(p.sections.iter().map(|s| s.bars).sum::<u32>(), 16);
    assert!(p.sections.iter().all(|s| s.at % 4 == 0 && s.bars == 4));
    assert!(violations(&parts, 16, &line, &rules, &p).is_empty());

    // Flat 0: calm all the way, split every 8 bars; flat 1: peak all the way.
    let zero = vec![0.0f32; 32];
    let p = plan(&parts, 32, &zero, &rules);
    assert_eq!(p.sections.len(), 4);
    assert!(p.sections.iter().all(|s| s.kind == SectionKind::Calm && s.bars == 8));
    assert_eq!(p.sections.iter().map(|s| s.at).collect::<Vec<_>>(), vec![0, 8, 16, 24]);
    let one = vec![1.0f32; 32];
    let p = plan(&parts, 32, &one, &rules);
    assert!(p.sections.iter().all(|s| s.kind == SectionKind::Peak && s.bars == 8));

    // Flat 0.5: steady, one 8-bar section for an 8-bar loop.
    let p = plan(&parts, 8, &[0.5f32; 8], &rules);
    assert_eq!(p.sections, vec![Section { at: 0, bars: 8, kind: SectionKind::Steady }]);

    // Section length configuration: 4-bar sections on a flat line.
    let r4 = Rules { section_bars: 4, ..rules };
    let p = plan(&parts, 16, &zero, &r4);
    assert_eq!(p.sections.len(), 4);
    assert!(p.sections.iter().all(|s| s.bars == 4 && s.kind == SectionKind::Calm));

    // Loop length not a multiple of the grid: last section may be shorter, coverage exact.
    let line10 = [0.5f32; 10];
    let p = plan(&parts, 10, &line10, &rules);
    assert_eq!(p.bars(), 10);
    assert_eq!(p.sections.iter().map(|s| s.bars).collect::<Vec<_>>(), vec![8, 2]);
    assert!(violations(&parts, 10, &line10, &rules, &p).is_empty());

    // A smooth drawn line: sections stay 4 or 8 bars and cover the loop.
    let mut rng = Rng::new(0x5EC7_10A5);
    let parts8 = make_parts(&mut rng, 8, 32, BusyMode::Smooth);
    let mut line = Vec::new();
    for b in 0..32 {
        let x = b as f32 / 31.0;
        line.push((0.5 - 0.5 * (std::f32::consts::PI * (2.0 * x - 0.5).sin()).cos()).clamp(0.05, 0.95));
    }
    let p = plan(&parts8, 32, &line, &rules);
    assert_eq!(p.bars(), 32);
    assert!(p.sections.iter().all(|s| s.at % 4 == 0 && s.bars % 4 == 0 && (s.bars == 4 || s.bars == 8)));
    assert!(violations(&parts8, 32, &line, &rules, &p).is_empty());
}

#[test]
fn grid_eight_allows_only_eight_bar_changes() {
    let rules = Rules { grid: 8, ..Rules::default() };
    let parts = four_parts(16);
    let line = blocks_line(&[0.2, 0.9], 8);
    let p = plan(&parts, 16, &line, &rules);
    for i in 0..parts.len() {
        for &(a, b) in p.part_spans(i) {
            assert!(a % 8 == 0 && b % 8 == 0, "part {i} span ({a}, {b}) not on the 8-bar grid");
        }
    }
    // Jump at bar 8: the whole first block loses the drums.
    assert!(!p.active_at(0, 0));
    assert!(!p.active_at(0, 7));
    assert!(violations(&parts, 16, &line, &rules, &p).is_empty());
    assert_eq!(p, plan(&parts, 16, &line, &rules));

    // The 8-bar grid on a 4-bar loop has one partial final block; the checker allows it.
    let line4 = [0.5f32; 4];
    let p = plan(&parts, 4, &line4, &rules);
    assert!(violations(&parts, 4, &line4, &rules, &p).is_empty());
    for i in 0..parts.len() {
        assert!(p.part_spans(i).is_empty() || p.part_spans(i) == [(0, 4)]);
    }

    // Grid values other than 8 are treated as 4, as documented.
    let r7 = Rules { grid: 7, ..Rules::default() };
    assert_eq!(r7.grid_bars(), 4);
    assert_eq!(r7.sanitized().grid, 4);
}

#[test]
fn rules_sanitize_bad_thresholds() {
    let bad = Rules {
        grid: 3,
        calm_parts: 0,
        calm_weight: f32::NAN,
        calm_busy: 5.0,
        jump_up: -1.0,
        section_bars: 0,
        calm_level: f32::INFINITY,
        peak_level: -5.0,
        section_change: f32::NAN,
        lift_before_jump: false,
    };
    let r = bad.sanitized();
    assert_eq!(r.grid, 4);
    assert_eq!(r.calm_parts, 1);
    assert_eq!(r.calm_weight, 0.4);
    assert_eq!(r.calm_busy, 1.0);
    assert_eq!(r.jump_up, 0.0);
    assert_eq!(r.section_bars, 8);
    assert!(r.calm_level <= r.peak_level);
    assert_eq!(r.section_change, 0.15);

    // A plan made with the sanitized rules passes the validator with the unsanitized ones.
    let mut rng = Rng::new(0x5A11_7E57);
    let parts = make_parts(&mut rng, 5, 16, BusyMode::Smooth);
    let line = blocks_line(&[0.2, 0.7, 0.4, 0.9], 4);
    let p = plan(&parts, 16, &line, &bad);
    assert!(violations(&parts, 16, &line, &bad, &p).is_empty());
}

#[test]
fn lift_before_jump_is_configured() {
    // With lift_before_jump = false, a jump does not force drums out, and the rule checker
    // accepts the resulting plan.
    let rules = Rules { lift_before_jump: false, ..Rules::default() };
    let parts = four_parts(16);
    let line = blocks_line(&[0.2, 0.2, 0.9, 0.9], 4);
    let p = plan(&parts, 16, &line, &rules);
    assert!(violations(&parts, 16, &line, &rules, &p).is_empty());
    // With the rule active the same input must pass the active rule too.
    let active = Rules::default();
    let p2 = plan(&parts, 16, &line, &active);
    assert!(!p2.active_at(0, 7));
    assert!(violations(&parts, 16, &line, &active, &p2).is_empty());
    // A changed Plan is a different value (determinism does not mean memoization).
    let _: &Plan = &p;
}
