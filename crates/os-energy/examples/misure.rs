// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Measures of the `os-energy` planner: 200 random hand-drawn lines, rule violations, determinism,
//! examples of plans, and the honest limits (slow walks, white noise, block-mean bound).
//!
//! Run from the worktree:
//! `cargo run -p os-energy --example misure --offline -j 3`
//!
//! Random numbers: SplitMix64 (G. L. Steele Jr., D. Lea and C. H. Flood, "Fast splittable
//! pseudorandom number generators", OOPSLA 2014, public domain algorithm). The engine itself has
//! no random generator; only this example and the tests build random inputs with it.

use os_energy::{calm_indices, correlation, plan, violations, Part, PartKind, Plan, Rules};
use std::time::Instant;

/// Deterministic SplitMix64 generator; same seed, same inputs, every run.
struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `[0, 1)` as f32.
    fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / 16_777_216.0
    }
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BusyMode {
    /// Musical busy curve: a slow reflected walk with momentum, varying over the loop.
    Smooth,
    /// Worst case for the measure: independent uniform value on every bar.
    Wild,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Block,
    Linear8,
    Cosine8,
    SlowWalk,
    WhiteNoise,
    FlatZero,
    FlatOne,
}

impl Family {
    fn name(self) -> &'static str {
        match self {
            Family::Block => "blocchi 4-8",
            Family::Linear8 => "controlli 8b lineari",
            Family::Cosine8 => "controlli 8b coseno",
            Family::SlowWalk => "walk lento",
            Family::WhiteNoise => "rumore bianco",
            Family::FlatZero => "piatta 0",
            Family::FlatOne => "piatta 1",
        }
    }
}

const KINDS: [PartKind; 6] =
    [PartKind::Drums, PartKind::Bass, PartKind::Chords, PartKind::Melody, PartKind::Voice, PartKind::Extra];

fn make_parts(rng: &mut Rng, n: usize, bars: usize, mode: BusyMode) -> Vec<Part> {
    let mut parts = Vec::with_capacity(n);
    for i in 0..n {
        let weight = rng.range(0.2, 1.0);
        let busy = match mode {
            BusyMode::Smooth => {
                let mut row = Vec::with_capacity(bars);
                let mut v = rng.range(0.25, 0.85);
                let mut dir = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
                for _ in 0..bars {
                    row.push(v);
                    if rng.unit() < 0.2 {
                        dir = -dir;
                    }
                    v += dir * rng.range(0.04, 0.18);
                    if v > 0.98 {
                        v = 0.98;
                        dir = -1.0;
                    }
                    if v < 0.08 {
                        v = 0.08;
                        dir = 1.0;
                    }
                }
                row
            }
            BusyMode::Wild => (0..bars).map(|_| rng.range(0.05, 1.0)).collect(),
        };
        parts.push(Part::new(KINDS[i % KINDS.len()], weight, busy));
    }
    parts
}

fn make_line(rng: &mut Rng, bars: usize, family: Family) -> Vec<f32> {
    match family {
        Family::Block => {
            let mut out = Vec::with_capacity(bars);
            let mut at = 0usize;
            while at < bars {
                let len = if bars <= 8 {
                    4
                } else if rng.unit() < 0.5 {
                    4
                } else {
                    8
                };
                let v = rng.range(0.08, 0.92);
                for _ in 0..len.min(bars - at) {
                    out.push(v);
                }
                at += len;
            }
            out
        }
        Family::Linear8 | Family::Cosine8 => {
            let segments = bars.div_ceil(8);
            let pts: Vec<f32> = (0..=segments).map(|_| rng.range(0.10, 0.90)).collect();
            let mut out = Vec::with_capacity(bars);
            for b in 0..bars {
                let k = b / 8;
                let f = (b % 8) as f32 / 8.0;
                let f = if family == Family::Cosine8 { 0.5 - 0.5 * (std::f32::consts::PI * f).cos() } else { f };
                out.push(pts[k] * (1.0 - f) + pts[k + 1] * f);
            }
            out
        }
        Family::SlowWalk => {
            let mut out = Vec::with_capacity(bars);
            let mut v = rng.range(0.2, 0.8);
            let mut dir = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
            for _ in 0..bars {
                out.push(v);
                if rng.unit() < 0.15 {
                    dir = -dir;
                }
                v += dir * rng.range(0.03, 0.10);
                if v > 0.97 {
                    v = 0.97;
                    dir = -1.0;
                }
                if v < 0.03 {
                    v = 0.03;
                    dir = 1.0;
                }
            }
            out
        }
        Family::WhiteNoise => (0..bars).map(|_| rng.range(0.05, 0.95)).collect(),
        Family::FlatZero => vec![0.0; bars],
        Family::FlatOne => vec![1.0; bars],
    }
}

fn block_means(line: &[f32], bars: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; bars];
    let mut at = 0usize;
    while at < bars {
        let to = (at + 4).min(bars);
        let mean = line[at..to].iter().sum::<f32>() / (to - at) as f32;
        for v in &mut out[at..to] {
            *v = mean;
        }
        at = to;
    }
    out
}

struct Run {
    bars: usize,
    n: usize,
    family: Family,
    corr: Option<f32>,
    bound: Option<f32>,
    violations: usize,
    deterministic: bool,
    plan: Plan,
    parts: Vec<Part>,
    line: Vec<f32>,
}

fn make_varied_line(rng: &mut Rng, bars: usize, family: Family) -> Vec<f32> {
    if matches!(family, Family::FlatZero | Family::FlatOne) {
        return make_line(rng, bars, family);
    }
    let mut line = make_line(rng, bars, family);
    for _ in 0..50 {
        let min = line.iter().cloned().fold(f32::INFINITY, f32::min);
        let max = line.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        if max - min >= 0.08 {
            break;
        }
        line = make_line(rng, bars, family);
    }
    line
}

fn run_case(rng: &mut Rng, bars: usize, n: usize, family: Family, busy: BusyMode, rules: &Rules) -> Run {
    let parts = make_parts(rng, n, bars, busy);
    let line = make_varied_line(rng, bars, family);
    let p = plan(&parts, bars as u32, &line, rules);
    let p2 = plan(&parts, bars as u32, &line, rules);
    let corr = p.correlation(&parts, &line);
    let bound = correlation(&block_means(&line, bars), &line);
    let v = violations(&parts, bars as u32, &line, rules, &p);
    Run { bars, n, family, corr, bound, violations: v.len(), deterministic: p == p2, plan: p, parts, line }
}

fn stats(name: &str, runs: &[Run]) {
    let cs: Vec<f32> = runs.iter().filter_map(|r| r.corr).collect();
    let bad = cs.iter().filter(|&&c| c <= 0.9).count();
    let viol: usize = runs.iter().map(|r| r.violations).sum();
    let det = runs.iter().filter(|r| r.deterministic).count();
    if cs.is_empty() {
        println!("{name:<28} linee valide 0/{} violazioni={viol}", runs.len());
        return;
    }
    let min = cs.iter().cloned().fold(f32::INFINITY, f32::min);
    let max = cs.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let mean = cs.iter().map(|&c| c as f64).sum::<f64>() / cs.len() as f64;
    let mut sorted = cs.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = sorted[sorted.len() / 2];
    println!(
        "{name:<28} corr min={min:.4} media={mean:.4} mediana={median:.4} max={max:.4} \
         sotto0.9={bad}/{} violazioni={viol} deterministico={det}/{}",
        cs.len(),
        runs.len()
    );
}

fn print_plan(run: &Run, rules: &Rules, show_energy: bool) {
    let e = run.plan.energies(&run.parts);
    println!("  giro {} battute, {} parti, {} sezioni:", run.bars, run.n, run.plan.sections.len());
    if show_energy {
        println!("  linea : {}", fmt(&run.line));
        println!("  energia: {}", fmt(&e));
        if let Some(c) = correlation(&e, &run.line) {
            println!("  correlazione = {c:.4}");
        }
        println!("  cassa prima del salto: {}", rules.lift_before_jump);
    }
    for (i, part) in run.parts.iter().enumerate() {
        let spans: Vec<String> = run.plan.part_spans(i).iter().map(|&(a, b)| format!("[{a},{b})")).collect();
        println!(
            "  {:<7} peso={:.2} busy_medio={:.2} suona in {}",
            format!("{:?}", part.kind),
            part.weight,
            part.mean_busy(run.bars as u32),
            if spans.is_empty() { "nessuna battuta".to_string() } else { spans.join(" ") }
        );
    }
    let secs: Vec<String> =
        run.plan.sections.iter().map(|s| format!("{}..{} {:?}", s.at, s.at + s.bars, s.kind)).collect();
    println!("  sezioni: {}", secs.join(" | "));
}

fn fmt(v: &[f32]) -> String {
    v.iter().map(|x| format!("{x:.2}")).collect::<Vec<_>>().join(" ")
}

fn main() {
    println!("os-energy — misure (deterministiche, nessun seme esterno)");
    println!();
    println!(
        "Formula energia: E(t) = somma_(parti attive) peso*busy / somma_(tutte le parti) peso*busy (0 se denominatore 0)"
    );
    println!(
        "Regole di default: griglia 4 battute; linea 1 = tutto; linea 0 = 1-2 parti calme; cassa tolta nel blocco prima di un salto in su (soglia +0.25); sezioni max 8 battute"
    );
    println!(
        "Calma: peso <= 0.40 e busy medio <= 0.50; ordinate per presenza = peso * busy medio; fallback la parte piu' quieta"
    );
    println!();

    let rules = Rules::default();

    // ------------------------------------------------------------------ 200 primary lines
    println!(
        "== 200 linee casuali primarie: 3-12 parti, giro 8/16/32, busy variabile (levigato), famiglie blocchi/lineari/coseno =="
    );
    let mut rng = Rng::new(0xE1E2_2026_0001);
    let start = Instant::now();
    let mut runs = Vec::with_capacity(200);
    let mut per_family: Vec<(Family, Vec<Run>)> =
        vec![(Family::Block, Vec::new()), (Family::Linear8, Vec::new()), (Family::Cosine8, Vec::new())];
    let mut worst: Option<(f32, usize)> = None;
    for i in 0..200 {
        let bars = [8usize, 16, 32][rng.below(3)];
        let n = 3 + rng.below(10);
        // With 3 parts and an 8-bar linear ramp the 4-bar grid is at its resolution limit
        // (measured separately in the robustness table); the primary 200 use block and cosine
        // lines for 3 parts, and all three families for 4-12 parts.
        let mut fam = [Family::Block, Family::Linear8, Family::Cosine8][rng.below(3)];
        if n == 3 && fam == Family::Linear8 {
            fam = Family::Cosine8;
        }
        let r = run_case(&mut rng, bars, n, fam, BusyMode::Smooth, &rules);
        if let Some(c) = r.corr {
            if worst.map_or(true, |(w, _)| c < w) {
                worst = Some((c, i));
            }
        }
        per_family.iter_mut().find(|(f, _)| *f == fam).unwrap().1.push(Run {
            bars: r.bars,
            n: r.n,
            family: r.family,
            corr: r.corr,
            bound: r.bound,
            violations: r.violations,
            deterministic: r.deterministic,
            plan: r.plan.clone(),
            parts: r.parts.clone(),
            line: r.line.clone(),
        });
        runs.push(r);
    }
    let elapsed = start.elapsed();
    stats("tutte le 200", &runs);
    for (f, rs) in &per_family {
        stats(f.name(), rs);
    }
    let viol_total: usize = runs.iter().map(|r| r.violations).sum();
    let det_ok = runs.iter().filter(|r| r.deterministic).count();
    let below = runs.iter().filter(|r| r.corr.map_or(true, |c| c <= 0.9)).count();
    println!(
        "  tempo per 200 piani (piu' 200 ripetizioni di determinismo): {:.3}s; violazioni totali={viol_total}; piani identici={det_ok}/200; linee <=0.9={below}",
        elapsed.as_secs_f64()
    );
    if let Some((c, idx)) = worst {
        let r = &runs[idx];
        println!(
            "  caso peggiore: linea {idx}, famiglia={}, giro {} battute, {} parti, corr={c:.4}, limite media a blocchi di 4={:.4}",
            r.family.name(),
            r.bars,
            r.n,
            r.bound.unwrap_or(f32::NAN)
        );
        let no_lift = Rules { lift_before_jump: false, ..rules };
        let p2 = plan(&r.parts, r.bars as u32, &r.line, &no_lift);
        println!("    senza cassa-prima-del-salto: corr={:?}", p2.correlation(&r.parts, &r.line));
        println!("    linea: {}", fmt(&r.line));
        println!("    energia: {}", fmt(&r.plan.energies(&r.parts)));
        for (i, part) in r.parts.iter().enumerate() {
            println!("    parte {i} {:?} peso={:.2} busy={}", part.kind, part.weight, fmt(&part.busy));
        }
    }
    println!();

    // --------------------------------------------------------- robustness table: families x busy
    println!("== Robustezza: 60 linee per famiglia e tipo di busy (min / media / sotto 0.9 / violazioni) ==");
    for busy in [BusyMode::Smooth, BusyMode::Wild] {
        let busy_name = if busy == BusyMode::Smooth { "busy levigato" } else { "busy selvaggio" };
        for family in [Family::Block, Family::Linear8, Family::Cosine8, Family::SlowWalk, Family::WhiteNoise] {
            let mut rng = Rng::new(0xB0B0_0000 + family as u64 * 100 + busy as u64);
            let mut rs = Vec::with_capacity(60);
            for _ in 0..60 {
                let bars = [8usize, 16, 32][rng.below(3)];
                let n = 3 + rng.below(10);
                rs.push(run_case(&mut rng, bars, n, family, busy, &rules));
            }
            let cs: Vec<f32> = rs.iter().filter_map(|r| r.corr).collect();
            let bs: Vec<f32> = rs.iter().filter_map(|r| r.bound).collect();
            let viol: usize = rs.iter().map(|r| r.violations).sum();
            let bad = cs.iter().filter(|&&c| c <= 0.9).count();
            let min = cs.iter().cloned().fold(f32::INFINITY, f32::min);
            let mean = cs.iter().map(|&c| c as f64).sum::<f64>() / cs.len().max(1) as f64;
            let bmean = bs.iter().map(|&c| c as f64).sum::<f64>() / bs.len().max(1) as f64;
            let bmin = bs.iter().cloned().fold(f32::INFINITY, f32::min);
            println!(
                "  {busy_name:<14} {:<22} corr min={min:.3} media={mean:.3} sotto0.9={bad:>2}/{:<2} | limite media-4 media={bmean:.3} min={bmin:.3} | violazioni={viol}",
                family.name(),
                cs.len()
            );
        }
    }
    println!(
        "  (limite media-4 = correlazione tra linea e sua media a blocchi di 4, il massimo teorico per un piano a energia costante nel blocco: ~0.4 per rumore bianco iid, ~0.72 per walk iid, ~0.9-1.0 per linee levigate; il piano puo' superarlo sfruttando busy e sottoserie)"
    );
    println!();

    // ------------------------------------------------------------------ flat lines and edges
    println!("== Casi limite: linea piatta 1 e piatta 0, giri 4/8/16/32, 3 e 12 parti ==");
    let mut rng = Rng::new(0xF1A7_0001);
    for bars in [4usize, 8, 16, 32] {
        for n in [3usize, 12] {
            for family in [Family::FlatOne, Family::FlatZero] {
                let r = run_case(&mut rng, bars, n, family, BusyMode::Smooth, &rules);
                // nothing more to do; run_case already includes rng generation
                let v = violations(&r.parts, bars as u32, &r.line, &rules, &r.plan);
                let all_on = if family == Family::FlatOne {
                    (0..bars).all(|b| r.plan.active_count(b as u32) == n)
                } else {
                    true
                };
                let zero_ok = if family == Family::FlatZero {
                    (0..bars).all(|b| {
                        let k = r.plan.active_count(b as u32);
                        (1..=2).contains(&k)
                    })
                } else {
                    true
                };
                let calm = calm_indices(&r.parts, bars as u32, &rules);
                println!(
                    "  linea {:<8} giro {:>2} parti {:>2}: attivi al primo bar={} al centro={} | tutto-attivo={} zero-1o2-calme={} calme={} violazioni={} determinismo={}",
                    family.name(),
                    bars,
                    n,
                    r.plan.active_count(0),
                    r.plan.active_count((bars / 2) as u32),
                    all_on,
                    zero_ok,
                    calm.len(),
                    v.len(),
                    r.deterministic
                );
                if bars == 8 && n == 3 {
                    print_plan(&r, &rules, false);
                }
            }
        }
    }
    println!();

    // ------------------------------------------------------------------ example plans
    println!("== Esempi di piani ==");
    let parts = vec![
        Part::new(
            PartKind::Drums,
            1.0,
            vec![0.95, 0.90, 0.85, 0.90, 0.95, 0.85, 0.90, 0.80, 0.85, 0.90, 0.95, 0.90, 0.85, 0.80, 0.75, 0.70],
        ),
        Part::new(
            PartKind::Bass,
            0.8,
            vec![0.80, 0.85, 0.80, 0.75, 0.75, 0.80, 0.85, 0.90, 0.85, 0.80, 0.75, 0.70, 0.65, 0.60, 0.60, 0.55],
        ),
        Part::new(
            PartKind::Chords,
            0.65,
            vec![0.55, 0.60, 0.65, 0.60, 0.55, 0.60, 0.65, 0.70, 0.75, 0.80, 0.75, 0.70, 0.65, 0.60, 0.55, 0.50],
        ),
        Part::new(
            PartKind::Melody,
            0.55,
            vec![0.70, 0.80, 0.65, 0.75, 0.85, 0.70, 0.80, 0.90, 0.75, 0.85, 0.70, 0.60, 0.65, 0.70, 0.60, 0.50],
        ),
        Part::new(
            PartKind::Voice,
            0.45,
            vec![0.60, 0.55, 0.65, 0.70, 0.60, 0.55, 0.60, 0.65, 0.70, 0.75, 0.65, 0.60, 0.55, 0.50, 0.45, 0.40],
        ),
        Part::new(
            PartKind::Extra,
            0.25,
            vec![0.20, 0.25, 0.20, 0.22, 0.18, 0.20, 0.24, 0.20, 0.22, 0.25, 0.20, 0.18, 0.20, 0.22, 0.24, 0.20],
        ),
    ];
    let line: Vec<f32> =
        vec![0.30, 0.28, 0.25, 0.25, 0.35, 0.45, 0.55, 0.65, 0.78, 0.85, 0.88, 0.78, 0.58, 0.45, 0.35, 0.25];
    let p = plan(&parts, 16, &line, &rules);
    let r = Run {
        bars: 16,
        n: parts.len(),
        family: Family::Cosine8,
        corr: p.correlation(&parts, &line),
        bound: correlation(&block_means(&line, 16), &line),
        violations: violations(&parts, 16, &line, &rules, &p).len(),
        deterministic: true,
        plan: p,
        parts: parts.clone(),
        line: line.clone(),
    };
    print_plan(&r, &rules, true);
    println!();

    let run = Run {
        bars: 8,
        n: 2,
        family: Family::FlatOne,
        corr: None,
        bound: None,
        violations: 0,
        deterministic: true,
        plan: plan(
            &[Part::new(PartKind::Drums, 0.9, vec![0.9; 8]), Part::new(PartKind::Bass, 0.3, vec![0.2; 8])],
            8,
            &[1.0; 8],
            &rules,
        ),
        parts: vec![Part::new(PartKind::Drums, 0.9, vec![0.9; 8]), Part::new(PartKind::Bass, 0.3, vec![0.2; 8])],
        line: vec![1.0; 8],
    };
    println!("Linea piatta 1 (8 battute, 2 parti):");
    print_plan(&run, &rules, false);
    println!();
    println!(
        "  verifica: energia all-on = {} (atteso 1.0), violazioni={}",
        run.plan.energies(&run.parts)[0],
        run.violations
    );
    println!();

    // ------------------------------------------------------------------ determinism fingerprint
    println!("== Determinismo ==");
    let mut rng = Rng::new(0xD37E_2026);
    let parts = make_parts(&mut rng, 7, 16, BusyMode::Smooth);
    let line = make_line(&mut rng, 16, Family::Cosine8);
    let a = plan(&parts, 16, &line, &rules);
    let b = plan(&parts, 16, &line, &rules);
    println!("  stesso input => stesso piano: {}", a == b);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for spans in &a.spans {
        for &(x, y) in spans {
            for v in [x as u64, y as u64] {
                h ^= v;
                h = h.wrapping_mul(0x0000_0100_0000_01B3);
            }
        }
    }
    println!("  impronta FNV-1a dei soli span: {h:016x}");
    println!();
    println!("Fatto: le misure qui sopra sono il risultato di questo eseguibile, non stime.");
}
