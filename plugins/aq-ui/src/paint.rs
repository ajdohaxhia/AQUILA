// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The AQ renderer: chrome + body + visualiser + control cards + keyboard + popups, laid out from the `AqSpec` /
//! `AqLayout` template in fixed logical pixels (so it scales to 1×, 1.25×, 1.5× and 2× with zero reflow) and
//! recording every click region for the editor.

use aquila_fx::aq_chrome::{self, AqHeaderSpec, BYPASS_DIM, CARD_GAP, CONTENT_TOP, KEYBOARD_H, MARGIN};
use aquila_fx::control::Scale;
use lemon_small_fx::view::{Hit, Model, Target, ViewState};
use os_ui::{Canvas, Color, Font, Rect};

use crate::editor::{AqEditor, AqHit, AqTarget, FrameInfo, PopupKind, UiState, WidgetInfo};
use crate::spec::{AqLayout, AqSpec, EqBand, EqKind, Readout, Template, Visualizer};
use crate::telemetry::AqTelemetry;

/// Context handed to a custom visualiser hook (`AqLayout::custom`): draw inside `plot` with the shared canvas, the
/// live parameters, the real telemetry and the family accents. All coordinates are logical px; the canvas already
/// carries the DPI / zoom scale.
pub struct AqPaint<'a> {
    pub c: &'a mut Canvas,
    pub model: &'a dyn Model,
    pub telemetry: &'a AqTelemetry,
    pub spec: &'a AqSpec,
    /// Plot area inside the visualiser card (already below the readout / diagnostics bar).
    pub plot: Rect,
    pub accent: Color,
    pub secondary: Color,
    pub bypassed: bool,
    /// For an [`crate::AqTool`]: its bytes in the saved state, the pointer, what it holds while a button is down, and
    /// where the right button opens the menu of a parameter.
    pub tail: &'a [u8],
    pub mouse: Option<(f32, f32)>,
    pub hand: Option<[i32; 4]>,
    pub params: &'a mut Vec<Hit>,
    /// The tab whose controls are shown.
    pub tab: usize,
    /// See [`AqPaint::still`].
    pub(crate) kept: &'a Kept,
}

/// The two still pictures of a window: the background, and what rests on it.
pub(crate) type Kept = std::sync::Mutex<[Option<(u64, os_ui::Layer)>; 2]>;

trait DynKey { fn add(&self, h: &mut std::hash::DefaultHasher); }
impl<T: std::hash::Hash> DynKey for T { fn add(&self, h: &mut std::hash::DefaultHasher) { self.hash(h) } }

impl AqPaint<'_> {
    /// The part of the picture that does not move, painted under everything else: `draw` runs when `key` (or the size
    /// of the window) is not the one it ran for last, and otherwise its pixels are copied back. It has to cover the
    /// whole plot.
    pub fn still(&mut self, key: impl std::hash::Hash, draw: impl FnOnce(&mut Canvas, Rect)) { self.keep(0, &key, draw); }

    /// The same for what lies on it as long as it is at rest. What begins to move is taken away with
    /// [`AqPaint::bare`] and painted where it is now.
    pub fn rest(&mut self, key: impl std::hash::Hash, draw: impl FnOnce(&mut Canvas, Rect)) { self.keep(1, &key, draw); }

    /// Shows in `r` what [`AqPaint::still`] painted there, without what rests on it.
    pub fn bare(&mut self, r: Rect) {
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, picture)) = &kept[0] {
            self.c.push_clip(r);
            self.c.put(picture);
            self.c.pop_clip();
        }
    }

    fn keep(&mut self, slot: usize, key: &dyn DynKey, draw: impl FnOnce(&mut Canvas, Rect)) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        key.add(&mut h);
        (self.plot.x.to_bits(), self.plot.y.to_bits(), self.plot.w.to_bits(), self.plot.h.to_bits()).hash(&mut h);
        (self.c.scale.to_bits(), self.c.pixmap.width(), self.c.pixmap.height(), self.bypassed).hash(&mut h);
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        // What rests lies on one background: with another one it is painted again.
        if slot == 1 { kept[0].as_ref().map(|k| k.0).hash(&mut h); }
        let key = h.finish();
        match &kept[slot] {
            Some((was, picture)) if *was == key => self.c.put(picture),
            _ => {
                self.c.push_clip(self.plot);
                draw(self.c, self.plot);
                self.c.pop_clip();
                kept[slot] = Some((key, self.c.keep(self.plot)));
            }
        }
    }

    pub fn norm(&self, id: &str) -> f32 { self.model.norm(id) }
    /// The stored integer step of a parameter (what `Model::plain` returns).
    pub fn plain(&self, id: &str) -> f32 { self.model.plain(id) }
    /// The physical value of a parameter (Hz, dB, ms, %, …), resolved through its [`crate::Scale`].
    pub fn value(&self, id: &str) -> f32 {
        self.spec.param(id).map_or(0.0, |p| p.value(self.model.plain(id).round() as i32))
    }
    pub fn text(&self, id: &str) -> String { self.model.text(id) }
    /// Whether the control of `id` is conditionally attenuated by an `AqDimRule` for the current parameters.
    pub fn dimmed(&self, id: &str) -> bool { self.spec.is_dimmed(self.model, id) }
    /// `color` dimmed to 35 % when the plugin is bypassed (for curves, arcs, bars); labels must not use this.
    pub fn ink(&self, color: Color) -> Color { aq_chrome::dim(color, self.bypassed) }
    pub fn dim_factor(&self) -> f32 { if self.bypassed { BYPASS_DIM } else { 1.0 } }
}

// ---------------------------------------------------------------------------------------------------------------
// EQ response maths (real RBJ biquad magnitudes from parameter values)

fn param_value(spec: &AqSpec, model: &dyn Model, id: &str) -> Option<f32> {
    let p = spec.param(id)?;
    Some(p.value(model.plain(id).round() as i32))
}

fn band_magnitude_db(spec: &AqSpec, band: &EqBand, model: &dyn Model, hz: f32, rate: f32) -> f32 {
    let f0 = param_value(spec, model, band.freq).unwrap_or(1000.0).clamp(10.0, rate * 0.45) as f64;
    let gain = if band.gain.is_empty() { 0.0 } else { param_value(spec, model, band.gain).unwrap_or(0.0) as f64 };
    let q = if band.q.is_empty() { std::f64::consts::FRAC_1_SQRT_2 } else { (param_value(spec, model, band.q).unwrap_or(0.707) as f64).max(0.05) };
    let a = 10f64.powf(gain / 40.0);
    let w0 = 2.0 * std::f64::consts::PI * f0 / f64::from(rate);
    let (sin0, cos0) = w0.sin_cos();
    let alpha = sin0 / (2.0 * q);
    let sqrt_a = a.sqrt();
    let (b0, b1, b2, a0, a1, a2) = match band.kind {
        EqKind::Peaking => (1.0 + alpha * a, -2.0 * cos0, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos0, 1.0 - alpha / a),
        EqKind::LowShelf => (
            a * ((a + 1.0) - (a - 1.0) * cos0 + 2.0 * sqrt_a * alpha),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos0),
            a * ((a + 1.0) - (a - 1.0) * cos0 - 2.0 * sqrt_a * alpha),
            (a + 1.0) + (a - 1.0) * cos0 + 2.0 * sqrt_a * alpha,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos0),
            (a + 1.0) + (a - 1.0) * cos0 - 2.0 * sqrt_a * alpha,
        ),
        EqKind::HighShelf => (
            a * ((a + 1.0) + (a - 1.0) * cos0 + 2.0 * sqrt_a * alpha),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos0),
            a * ((a + 1.0) + (a - 1.0) * cos0 - 2.0 * sqrt_a * alpha),
            (a + 1.0) - (a - 1.0) * cos0 + 2.0 * sqrt_a * alpha,
            2.0 * ((a - 1.0) - (a + 1.0) * cos0),
            (a + 1.0) - (a - 1.0) * cos0 - 2.0 * sqrt_a * alpha,
        ),
        EqKind::LowPass => ((1.0 - cos0) / 2.0, 1.0 - cos0, (1.0 - cos0) / 2.0, 1.0 + alpha, -2.0 * cos0, 1.0 - alpha),
        EqKind::HighPass => ((1.0 + cos0) / 2.0, -(1.0 + cos0), (1.0 + cos0) / 2.0, 1.0 + alpha, -2.0 * cos0, 1.0 - alpha),
    };
    let w = 2.0 * std::f64::consts::PI * f64::from(hz) / f64::from(rate);
    let (sinw, cosw) = w.sin_cos();
    let cos2 = (2.0 * w).cos();
    let sin2 = (2.0 * w).sin();
    let num_re = (b0 + b1 * cosw + b2 * cos2) / a0;
    let num_im = -(b1 * sinw + b2 * sin2) / a0;
    let den_re = 1.0 + (a1 * cosw + a2 * cos2) / a0;
    let den_im = -(a1 * sinw + a2 * sin2) / a0;
    let den = (den_re * den_re + den_im * den_im).max(1e-18);
    let mag2 = (num_re * num_re + num_im * num_im) / den;
    (10.0 * mag2.max(1e-18).log10()) as f32
}

/// Response in dB of `bands` at `hz` (sum of each band's biquad magnitude), reading physical parameter values
/// (Hz, dB, Q) through `spec`'s parameter scales.
pub fn eq_curve_db(spec: &AqSpec, bands: &[EqBand], model: &dyn Model, hz: f32, rate: f32) -> f32 {
    bands.iter().map(|b| band_magnitude_db(spec, b, model, hz, rate)).sum()
}

/// The EQ response curve sampled at `count` log-spaced frequencies 20 Hz..20 kHz, as `(hz, dB)` points.
pub fn eq_curve(spec: &AqSpec, bands: &[EqBand], model: &dyn Model, count: usize) -> Vec<(f32, f32)> {
    let count = count.max(2);
    (0..count)
        .map(|i| {
            let t = i as f32 / (count - 1) as f32;
            let hz = 20.0 * (20_000.0f32 / 20.0).powf(t);
            (hz, eq_curve_db(spec, bands, model, hz, 48_000.0))
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Control card planning

#[derive(Clone)]
enum WidgetKind {
    Knob,
    Slider,
    Switch { names: &'static [&'static str] },
    Choice { names: &'static [&'static str] },
    Menu { names: &'static [&'static str] },
}

#[derive(Clone)]
struct WidgetPlan {
    id: &'static str,
    kind: WidgetKind,
    /// Relative to the card's top-left.
    cell: Rect,
    row_h: f32,
    row: usize,
    col: usize,
    span: usize,
}

#[derive(Clone)]
struct CardPlan {
    title: &'static str,
    height: f32,
    widgets: Vec<WidgetPlan>,
}

/// What a control is called in the window. On a tab that shows one of many alike, its number is on the tab: the "Band 3
/// Freq" a host knows is "Freq" there.
fn label_of(spec: &AqSpec, id: &'static str) -> &'static str {
    let Some(name) = spec.param(id).map(|p| p.name) else { return id };
    let of = |t: &crate::spec::AqTab| {
        if !t.params.contains(&id) { return None; }
        // The "Arp Rate" of a host is "Rate" on the tab called Arp.
        if let Some(rest) = name.strip_prefix(t.name).and_then(|r| r.strip_prefix(' ')) { return Some(rest); }
        let (before, after) = name.split_once(&format!(" {} ", t.name))?;
        (!before.contains(' ')).then_some(after)
    };
    spec.tabs.iter().find_map(of).unwrap_or(name)
}

fn kind_of(spec: &AqSpec, id: &'static str) -> WidgetKind {
    let Some(p) = spec.param(id) else { return WidgetKind::Knob };
    match p.scale {
        Scale::Names(names) if names.len() == 2 && names == ["Off", "On"] => WidgetKind::Switch { names },
        Scale::Names(names) if names.len() <= 4 => WidgetKind::Choice { names },
        Scale::Names(names) => WidgetKind::Menu { names },
        _ => WidgetKind::Knob,
    }
}

fn widget_req(c: &mut Canvas, spec: &AqSpec, model: &dyn Model, id: &'static str, kind: &WidgetKind) -> f32 {
    // Measure at a 1× reference so column spans and row packing are identical at every DPI / zoom (glyph hinting can
    // shift a text width by a fraction of a pixel at 1.5× or 2×, which would otherwise move a widget to another row).
    let old = c.rescale(1.0);
    let req = match kind {
        WidgetKind::Knob => {
            let label = label_of(spec, id);
            let value = model.text(id);
            let lw = c.text_width(Font::new(11), label);
            let vw = c.text_width(Font::new(12).bold(), &value);
            lw.max(vw) + 12.0
        }
        WidgetKind::Slider => {
            let label = label_of(spec, id);
            let value = model.text(id);
            c.text_width(Font::new(10), label).max(c.text_width(Font::new(11).bold(), &value) + 24.0)
        }
        WidgetKind::Switch { .. } => {
            let name = label_of(spec, id);
            c.text_width(Font::new(11).bold(), name) + 46.0
        }
        WidgetKind::Choice { names } => {
            // Compact pills: 4 px each side inside a segment plus a small outer margin. Short labels like
            // "Mono / 90° / 180°" or "Free / Tempo" fit one grid column of a compact card. Each segment has a
            // minimum width of 28 px so short numeric labels ("-2", "-1", "0", "+1") are not cramped; a four-way
            // Octave pill then spans two grid columns instead of one 75 px pill with ~19 px segments.
            let mut w = 6.0f32;
            for n in names.iter() { w += (c.text_width(Font::new(11).bold(), *n) + 12.0).max(28.0); }
            w
        }
        WidgetKind::Menu { names } => {
            let mut w = 0.0f32;
            for n in names.iter() { w = w.max(c.text_width(Font::new(11).bold(), *n)); }
            w + 46.0
        }
    };
    c.unscale(old);
    req
}

fn auto_columns(spec: &AqSpec) -> usize {
    match spec.size {
        aq_chrome::AqSize::Compact => 4,
        aq_chrome::AqSize::Standard => 5,
        aq_chrome::AqSize::Flagship => 6,
        aq_chrome::AqSize::Instrument => 5,
    }
}

/// Plans one card of widgets over `area_w`. `r` is the knob radius; `max_h` only feeds issue messages.
fn plan_card(c: &mut Canvas, spec: &AqSpec, model: &dyn Model, title: &'static str, ids: &[&'static str], area_w: f32, r: f32, columns: u8, sliders: bool, issues: &mut Vec<String>) -> CardPlan {
    let pad = 10.0f32;
    let inner_w = (area_w - 2.0 * pad).max(60.0);
    let kinds: Vec<WidgetKind> = ids
        .iter()
        .map(|id| match kind_of(spec, *id) {
            WidgetKind::Knob if sliders => WidgetKind::Slider,
            kind => kind,
        })
        .collect();
    let reqs: Vec<f32> = ids.iter().zip(&kinds).map(|(id, k)| widget_req(c, spec, model, id, k)).collect();
    let explicit = columns > 0 || spec.layout.columns > 0;
    let mut cols = if columns > 0 { columns as usize } else if spec.layout.columns > 0 { spec.layout.columns as usize } else { auto_columns(spec) };
    let max_cols = ((inner_w / 76.0).floor() as usize).clamp(2, 8);
    cols = cols.clamp(2, max_cols);
    let all_knobs = kinds.iter().all(|k| matches!(k, WidgetKind::Knob));
    // A card whose controls all fit in a single row uses exactly as many columns as it has controls, so a short tab
    // (for example Mod/FX with five knobs on a seven-column instrument) renders one full, aligned row.
    if all_knobs && !ids.is_empty() && ids.len() < cols {
        cols = ids.len().max(2).min(max_cols);
    }
    if !explicit && all_knobs && !ids.is_empty() {
        let rows = ids.len().div_ceil(cols);
        cols = ids.len().div_ceil(rows).max(1).min(max_cols);
    }
    // Shrink the column count until every single-cell knob fits its label/value.
    loop {
        let unit = inner_w / cols as f32;
        let widest_knob = (0..ids.len()).filter(|i| matches!(kinds[*i], WidgetKind::Knob)).map(|i| reqs[i]).fold(0.0f32, f32::max);
        if cols <= 2 || unit >= widest_knob + 4.0 { break; }
        cols -= 1;
    }
    let unit = inner_w / cols as f32;
    // Spans: a switch / choice / menu takes as many columns as its text needs.
    let spans: Vec<usize> = kinds
        .iter()
        .zip(&reqs)
        .map(|(k, req)| match k {
            WidgetKind::Knob => 1,
            _ => (((req + 4.0) / unit).ceil() as usize).clamp(1, cols),
        })
        .collect();
    let knob_h = aq_chrome::knob_cell_height(r);
    let widget_h = |k: &WidgetKind| match k {
        WidgetKind::Knob => knob_h,
        WidgetKind::Switch { .. } => 34.0,
        WidgetKind::Choice { .. } | WidgetKind::Menu { .. } | WidgetKind::Slider => 46.0,
    };
    // Greedy row packing.
    struct Place { idx: usize, col: usize, span: usize }
    let mut rows: Vec<Vec<Place>> = Vec::new();
    let mut row: Vec<Place> = Vec::new();
    let mut col = 0usize;
    for i in 0..ids.len() {
        let span = spans[i];
        if col + span > cols && !row.is_empty() {
            rows.push(std::mem::take(&mut row));
            col = 0;
        }
        row.push(Place { idx: i, col, span });
        col += span;
        if col >= cols {
            rows.push(std::mem::take(&mut row));
            col = 0;
        }
    }
    if !row.is_empty() { rows.push(row); }

    let title_h = if title.is_empty() { 0.0 } else { 18.0 };
    let top = if title.is_empty() { 10.0 } else { 8.0 + title_h };
    let row_gap = 6.0f32;
    let mut widgets = Vec::new();
    let mut y = top;
    let mut total_rows_h = 0.0;
    let mut row_heights: Vec<f32> = Vec::new();
    for r_ in &rows {
        let h = r_.iter().map(|p| widget_h(&kinds[p.idx])).fold(0.0f32, f32::max);
        row_heights.push(h);
        total_rows_h += h;
    }
    total_rows_h += row_gap * rows.len().saturating_sub(1) as f32;
    let height = (top + total_rows_h + 10.0).ceil();
    for (ri, r_) in rows.iter().enumerate() {
        let row_h = row_heights[ri];
        // An incomplete row (fewer spans than the card's columns) is centred symmetrically instead of being left
        // aligned with a hole on the right: e.g. a 6-knob row in a 7-column card gets equal space on both sides.
        // Full rows are unchanged (offset 0), so every existing full-row layout keeps its exact pixel positions.
        let used: usize = r_.iter().map(|p| p.span).sum();
        let offset = cols.saturating_sub(used) as f32 * 0.5;
        for p in r_ {
            let id = ids[p.idx];
            let req = reqs[p.idx];
            let x = pad + (p.col as f32 + offset) * unit + 2.0;
            let w = (p.span as f32 * unit - 4.0).max(4.0);
            let cell = Rect::new(x, y, w, row_h);
            if w + 0.5 < req {
                issues.push(format!("`{id}` needs {req:.0}px, cell is {w:.0}px"));
            }
            widgets.push(WidgetPlan { id, kind: kinds[p.idx].clone(), cell, row_h, row: ri, col: p.col, span: p.span });
        }
        y += row_h + row_gap;
    }
    CardPlan { title, height, widgets }
}

/// One row of controls over `width`, each as wide as it needs and with the same air around it; the knobs are all alike.
fn plan_row(c: &mut Canvas, spec: &AqSpec, model: &dyn Model, ids: &[&'static str], width: f32, r: f32, issues: &mut Vec<String>) -> CardPlan {
    let kinds: Vec<WidgetKind> = ids.iter().map(|id| kind_of(spec, *id)).collect();
    let mut reqs: Vec<f32> = ids.iter().zip(&kinds).map(|(id, k)| widget_req(c, spec, model, id, k)).collect();
    let knob = |k: &WidgetKind| matches!(k, WidgetKind::Knob);
    let widest = reqs.iter().zip(&kinds).filter(|(_, k)| knob(k)).map(|(w, _)| *w).fold(2.0 * r + 14.0, f32::max);
    let alike: Vec<f32> = reqs.iter().zip(&kinds).map(|(w, k)| if knob(k) { widest } else { *w }).collect();
    if alike.iter().sum::<f32>() <= width { reqs = alike; }
    let need: f32 = reqs.iter().sum();
    if need > width + 0.5 { issues.push(format!("a row of {} controls needs {need:.0}px of {width:.0}px", ids.len())); }
    let air = ((width - need) / ids.len().max(1) as f32).max(0.0);
    let (row_h, mut x) = (aq_chrome::knob_cell_height(r), 0.0);
    let widgets = (0..ids.len())
        .map(|i| {
            let w = reqs[i] + air;
            // A pill keeps to what it says; a knob's place is the whole cell, to be hit easily.
            let wide = if knob(&kinds[i]) { w } else { (reqs[i] + 0.25 * air).min(w - 4.0) };
            let cell = Rect::new(x + 0.5 * (w - wide), 0.0, wide, row_h);
            x += w;
            WidgetPlan { id: ids[i], kind: kinds[i].clone(), cell, row_h, row: 0, col: i, span: 1 }
        })
        .collect();
    CardPlan { title: "", height: row_h, widgets }
}

/// Distributes `extra` vertical px over the cards so they fill the available height (Split and Instrument bodies):
/// single-row cards centre their row; multi-row cards spread their rows and add a little top/bottom padding.
fn stretch_cards(plans: &mut [CardPlan], extra: f32) {
    if plans.is_empty() || extra <= 0.5 { return; }
    let each = extra / plans.len() as f32;
    for plan in plans.iter_mut() {
        let mut ys: Vec<f32> = plan.widgets.iter().map(|w| w.cell.y).collect();
        ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        ys.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        let rows = ys.len().max(1);
        if rows <= 1 {
            let dy = each * 0.5;
            for w in &mut plan.widgets { w.cell.y += dy; }
        } else {
            let pad = each * 0.18;
            let gap_extra = (each - 2.0 * pad) / (rows - 1) as f32;
            for w in &mut plan.widgets {
                let row = ys.iter().position(|y| (*y - w.cell.y).abs() < 0.5).unwrap_or(0);
                w.cell.y += pad + row as f32 * gap_extra;
            }
        }
        plan.height += each;
    }
}

/// Plans the control cards for `ids` inside `area_w`; returns the plans and their total height.
fn plan_cards(c: &mut Canvas, spec: &AqSpec, model: &dyn Model, ids: &[&'static str], area_w: f32, r: f32, issues: &mut Vec<String>) -> (Vec<CardPlan>, f32) {
    let mut groups: Vec<(&'static str, Vec<&'static str>, u8, bool)> = Vec::new();
    let visible: std::collections::BTreeSet<&'static str> = ids.iter().copied().collect();
    if spec.layout.cards.is_empty() {
        if !ids.is_empty() { groups.push(("", ids.to_vec(), 0, false)); }
    } else {
        let mut assigned: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
        for card in spec.layout.cards {
            let list: Vec<&'static str> = card.params.iter().copied().filter(|id| visible.contains(id)).collect();
            for id in &list { assigned.insert(*id); }
            if !list.is_empty() { groups.push((card.title, list, card.columns, card.sliders)); }
        }
        let rest: Vec<&'static str> = ids.iter().copied().filter(|id| !assigned.contains(id)).collect();
        if !rest.is_empty() { groups.push(("", rest, 0, false)); }
    }
    let mut plans = Vec::new();
    let mut total = 0.0f32;
    for (title, list, columns, sliders) in groups {
        let plan = plan_card(c, spec, model, title, &list, area_w, r, columns, sliders, issues);
        total += plan.height + CARD_GAP;
        plans.push(plan);
    }
    if !plans.is_empty() { total -= CARD_GAP; }
    (plans, total)
}

// ---------------------------------------------------------------------------------------------------------------
// Small drawing helpers

fn hover(mouse: Option<(f32, f32)>, r: Rect) -> bool { mouse.is_some_and(|(x, y)| r.contains(x, y)) }

fn diag_detail(spec: &AqSpec, model: &dyn Model, id: &'static str) -> Option<String> {
    let p = spec.param(id)?;
    match p.scale {
        Scale::Names(names) if names.len() > 2 => {
            let lo = spec.setting_index(id).map_or(0, |k| spec.def.settings[k].range.0);
            let step = (model.plain(id).round() as i32 - lo).clamp(0, names.len() as i32 - 1) as usize;
            Some(names[step].to_string())
        }
        _ => None,
    }
}

fn diag_label(spec: &AqSpec, model: &dyn Model, id: &'static str) -> String {
    let name = label_of(spec, id).to_string();
    match diag_detail(spec, model, id) {
        Some(d) => format!("{name} · {d}"),
        None => name,
    }
}

fn readout_items(spec: &AqSpec, model: &dyn Model, telemetry: &AqTelemetry, readouts: &[Readout]) -> Vec<(String, String, Color)> {
    let accent = spec.family.accent();
    let secondary = spec.family.secondary();
    let mut out = Vec::new();
    for r in readouts {
        match r {
            Readout::Nothing => {}
            Readout::Gr => {
                let gr = telemetry.reduction_db();
                out.push(("GR".into(), format!("{gr:.1} dB"), aq_chrome::CORAL));
            }
            Readout::OutLevel => {
                let (l, r) = telemetry.output_peaks();
                let db = aq_chrome::dbfs(l.max(r));
                let txt = if db <= -119.5 { "-inf".to_string() } else { format!("{db:.1} dB") };
                out.push(("OUT".into(), txt, accent));
            }
            Readout::InLevel => {
                let (l, r) = telemetry.input_peaks();
                let db = aq_chrome::dbfs(l.max(r));
                let txt = if db <= -119.5 { "-inf".to_string() } else { format!("{db:.1} dB") };
                out.push(("IN".into(), txt, aq_chrome::TEXT_SECONDARY));
            }
            Readout::Lufs => {
                if let Some(v) = telemetry.lufs() { out.push(("LUFS".into(), format!("{v:.1}"), accent)); }
            }
            Readout::TruePeak => {
                if let Some(v) = telemetry.true_peak_db() {
                    let tone = if v > -0.1 { aq_chrome::CORAL } else { secondary };
                    out.push(("TP".into(), format!("{v:.1} dB"), tone));
                }
            }
            Readout::Correlation => {
                let c = telemetry.correlation();
                let tone = if c < 0.0 { aq_chrome::CORAL } else if c > 0.2 { aq_chrome::GREEN } else { aq_chrome::AMBER };
                out.push(("CORR".into(), format!("{c:+.2}"), tone));
            }
            Readout::Param(id) => {
                if let Some(p) = spec.param(id) { out.push((p.name.to_string(), model.text(id), accent)); }
            }
        }
    }
    out
}

fn vis_title(v: Visualizer) -> &'static str {
    match v {
        Visualizer::None => "",
        Visualizer::Meter => "OUTPUT",
        Visualizer::Trace => "LEVEL / GAIN REDUCTION",
        Visualizer::Scope => "WAVEFORM",
        Visualizer::Spectrum => "SPECTRUM",
        Visualizer::EqCurve => "RESPONSE",
    }
}

/// Diagnostics on the left and readouts on the right of a top bar `bar` inside `inner`; returns the x where
/// diagnostics ended and the x where readouts start (for the overlap check).
#[allow(clippy::too_many_arguments)]
fn draw_top_bar(
    c: &mut Canvas,
    inner: Rect,
    bar_y: f32,
    spec: &AqSpec,
    model: &dyn Model,
    telemetry: &AqTelemetry,
    ui: &UiState,
    accent: Color,
    mouse: Option<(f32, f32)>,
    diag: &[&'static str],
    readouts: &[Readout],
    title: Option<&'static str>,
    hits: &mut Vec<AqHit>,
    param_hits: &mut Vec<Hit>,
    issues: &mut Vec<String>,
) {
    let pill_h = 22.0;
    let mut x = inner.x + 8.0;
    // Diagnostics first.
    for id in diag {
        let label = diag_label(spec, model, id);
        let tw = c.text_width(Font::new(10).bold(), &label);
        let w = tw + 28.0;
        let r = Rect::new(x, bar_y, w, pill_h);
        let lo = spec.setting_index(id).map_or(0, |k| spec.def.settings[k].range.0);
        let on = model.plain(id).round() as i32 > lo;
        let tone = if *id == "mute" || *id == "listen" { aq_chrome::CORAL } else { aq_chrome::AMBER };
        let hov = hover(mouse, r);
        aq_chrome::draw_diagnostic(c, r, spec.param(id).map_or(*id, |p| p.name), diag_detail(spec, model, id).as_deref(), on, tone, hov);
        hits.push(AqHit { r, target: AqTarget::Diagnostic((*id).to_string()) });
        // Diagnostics are real parameters too: expose a Target so right click opens the generic parameter menu.
        param_hits.push(Hit { r, t: Target::Choice((*id).to_string(), model.plain(id).round() as i32) });
        let _ = ui;
        x += w + 6.0;
    }
    let diag_end = x;
    // Readouts from the right.
    let items = readout_items(spec, model, telemetry, readouts);
    let mut widths = Vec::with_capacity(items.len());
    for (label, value, _) in &items { widths.push(aq_chrome::badge_width(c, label, value)); }
    let total: f32 = widths.iter().sum::<f32>() + 6.0 * items.len().saturating_sub(1) as f32;
    let mut rx = inner.right() - 8.0 - total;
    let readout_start = rx;
    let item_y = bar_y;
    for ((label, value, tone), w) in items.iter().zip(widths) {
        let r = Rect::new(rx, item_y, w, pill_h);
        aq_chrome::draw_badge(c, r, label, value, *tone);
        rx += w + 6.0;
    }
    // Title on the left when diagnostics do not already fill it.
    if let Some(t) = title {
        let tw = c.text_width(Font::new(11).bold(), t) + 40.0;
        if diag.is_empty() && inner.x + 8.0 + tw <= readout_start.max(inner.right() - 8.0) {
            c.fill_rrect(Rect::new(inner.x + 10.0, bar_y + 6.0, 3.0, 10.0), 1.5, accent.with_alpha(200));
            c.text(Font::new(11).bold(), inner.x + 19.0, bar_y + 3.5, aq_chrome::TEXT_SECONDARY.with_alpha(200), t);
        }
    }
    if !diag.is_empty() && !items.is_empty() && diag_end + 6.0 > readout_start {
        issues.push(format!("top bar too crowded: diagnostics end at {diag_end:.0}, readouts start at {readout_start:.0}"));
    }
    let _ = accent;
}

/// Draws a visualiser card and returns its plot rect.
#[allow(clippy::too_many_arguments)]
fn draw_visualizer(
    c: &mut Canvas,
    rect: Rect,
    spec: &AqSpec,
    model: &dyn Model,
    telemetry: &AqTelemetry,
    ui: &UiState,
    accent: Color,
    secondary: Color,
    mouse: Option<(f32, f32)>,
    bypassed: bool,
    diag: &[&'static str],
    readouts: &[Readout],
    tail: &[u8],
    kept: &Kept,
    hits: &mut Vec<AqHit>,
    param_hits: &mut Vec<Hit>,
    issues: &mut Vec<String>,
) -> Rect {
    let inner = aq_chrome::draw_glass(c, rect);
    let bar_y = inner.y + 6.0;
    // `Visualizer::None` resolves to the family fallback: an empty visualiser card is never drawn.
    let kind = spec.effective_visualizer();
    let title = if spec.layout.title.is_empty() { vis_title(kind) } else { spec.layout.title };
    draw_top_bar(c, inner, bar_y, spec, model, telemetry, ui, accent, mouse, diag, readouts, Some(title), hits, param_hits, issues);
    let plot = Rect::new(inner.x + 10.0, inner.y + 36.0, (inner.w - 20.0).max(8.0), (inner.h - 44.0).max(8.0));
    // Bypass dims the visualiser's curves, arcs, bars and trace, labels stay readable (drawn by the visualisers).
    if let Some(custom) = spec.layout.custom {
        let (mouse, hand) = ui.hold.as_ref().map_or((mouse, None), |h| (Some(h.at), Some(h.hand)));
        let mut q = AqPaint { c, model, telemetry, spec, plot, accent, secondary, bypassed, tail, mouse, hand, params: param_hits, tab: ui.tab, kept };
        // The picture keeps to its card: nothing else is painted again with it.
        q.c.push_clip(rect);
        custom(&mut q);
        c.pop_clip();
        return plot;
    }
    match kind {
        Visualizer::None => {}
        Visualizer::Meter => {
            aq_chrome::draw_meter(c, plot, accent, secondary, bypassed, telemetry.input_peaks(), telemetry.output_peaks(), telemetry.reduction_db());
        }
        Visualizer::Trace => {
            let threshold = ["threshold", "thresh"].iter().find_map(|id| spec.param(id).map(|_| model.plain(id)));
            aq_chrome::draw_trace(c, plot, accent, secondary, bypassed, &telemetry.trace(), threshold);
        }
        Visualizer::Scope => {
            aq_chrome::draw_scope(c, plot, accent, secondary, bypassed, &telemetry.scope());
        }
        Visualizer::Spectrum => {
            aq_chrome::draw_spectrum(c, plot, accent, secondary, bypassed, &telemetry.spectrum());
        }
        Visualizer::EqCurve => {
            let curve = if spec.layout.eq_bands.is_empty() { Vec::new() } else { eq_curve(spec, spec.layout.eq_bands, model, 96) };
            let spectrum = telemetry.spectrum();
            let live = if spectrum.iter().any(|v| *v > 0.001) { Some(spectrum.as_slice()) } else { None };
            aq_chrome::draw_eq_curve(c, plot, accent, secondary, bypassed, &curve, live);
        }
    }
    plot
}

/// A slim monitor bar card (diagnostics and/or readouts) used when there is no visualiser.
#[allow(clippy::too_many_arguments)]
fn draw_monitor_bar(
    c: &mut Canvas,
    rect: Rect,
    spec: &AqSpec,
    model: &dyn Model,
    telemetry: &AqTelemetry,
    ui: &UiState,
    accent: Color,
    mouse: Option<(f32, f32)>,
    diag: &[&'static str],
    readouts: &[Readout],
    hits: &mut Vec<AqHit>,
    param_hits: &mut Vec<Hit>,
    issues: &mut Vec<String>,
) {
    let inner = aq_chrome::draw_glass(c, rect);
    draw_top_bar(c, inner, rect.y + 11.0, spec, model, telemetry, ui, accent, mouse, diag, readouts, None, hits, param_hits, issues);
}

#[allow(clippy::too_many_arguments)]
fn draw_cards(
    c: &mut Canvas,
    plans: &[CardPlan],
    x: f32,
    y0: f32,
    width: f32,
    spec: &AqSpec,
    model: &dyn Model,
    ui: &UiState,
    mouse: Option<(f32, f32)>,
    accent: Color,
    bypassed: bool,
    hits: &mut Vec<AqHit>,
    param_hits: &mut Vec<Hit>,
    cards_out: &mut Vec<Rect>,
    widgets_out: &mut Vec<WidgetInfo>,
) {
    let mut y = y0;
    for (card_index, plan) in plans.iter().enumerate() {
        let rect = Rect::new(x, y, width, plan.height);
        cards_out.push(rect);
        aq_chrome::draw_glass(c, rect);
        if !plan.title.is_empty() {
            c.fill_rrect(Rect::new(rect.x + 10.0, rect.y + 10.0, 3.0, 10.0), 1.5, accent.with_alpha(190));
            let title = plan.title.to_uppercase();
            c.text(Font::new(11).bold(), rect.x + 18.0, rect.y + 7.0, aq_chrome::TEXT_SECONDARY.with_alpha(200), &title);
        }
        draw_widgets(c, rect, card_index, &plan.widgets, spec, model, ui, mouse, accent, bypassed, hits, param_hits, widgets_out);
        y += plan.height + CARD_GAP;
    }
}

/// The controls of one card, or of one row of a desk, from its top left on.
#[allow(clippy::too_many_arguments)]
fn draw_widgets(
    c: &mut Canvas,
    rect: Rect,
    card_index: usize,
    widgets: &[WidgetPlan],
    spec: &AqSpec,
    model: &dyn Model,
    ui: &UiState,
    mouse: Option<(f32, f32)>,
    accent: Color,
    bypassed: bool,
    hits: &mut Vec<AqHit>,
    param_hits: &mut Vec<Hit>,
    widgets_out: &mut Vec<WidgetInfo>,
) {
    for w in widgets {
        let cell = Rect::new(rect.x + w.cell.x, rect.y + w.cell.y, w.cell.w, w.cell.h);
        let hov = hover(mouse, cell);
        let dragging = ui.drag.as_ref().is_some_and(|d| d.id == w.id) || ui.pressed == Some(AqTarget::Param(w.id.to_string()));
        let k = spec.setting_index(w.id);
        let (lo, hi) = k.map_or((0, 1), |k| spec.def.settings[k].range);
        let plain = model.plain(w.id);
        let norm = if hi > lo { ((plain - lo as f32) / (hi - lo) as f32).clamp(0.0, 1.0) } else { 0.0 };
        // Conditional controls: attenuated look, same hit region and parameter writes (still operable).
        let dimmed = spec.is_dimmed(model, w.id);
        widgets_out.push(WidgetInfo { id: w.id, card: card_index, row: w.row, col: w.col, span: w.span, rect: cell });
        match &w.kind {
            WidgetKind::Knob => {
                let cx = cell.x + cell.w * 0.5;
                // r is encoded in row_h = 2r + 46.
                let r = ((w.row_h - 46.0) * 0.5).max(8.0);
                let cy = cell.y + r + 24.0;
                let label = label_of(spec, w.id);
                let value = model.text(w.id);
                let rest = spec.param(w.id).map_or(0.0, |p| p.rest());
                aq_chrome::draw_knob(c, cx, cy, r, norm, label, &value, rest, accent, bypassed, hov, dragging, cell.w, dimmed);
                hits.push(AqHit { r: cell, target: AqTarget::Param(w.id.to_string()) });
                param_hits.push(Hit { r: cell, t: Target::Knob(w.id.to_string()) });
            }
            WidgetKind::Slider => {
                let top = cell.y + (w.row_h - 44.0).max(0.0) * 0.5;
                let p = spec.param(w.id);
                c.text_center(Font::new(10), Rect::new(cell.x, top, cell.w, 13.0), aq_chrome::TEXT_SECONDARY.with_alpha(if dimmed { 95 } else { 200 }), label_of(spec, w.id));
                let bar = Rect::new(cell.x, top + 16.0, cell.w, 26.0);
                aq_chrome::draw_slider(c, bar, norm, p.is_some_and(|p| p.halfway()), &model.text(w.id), accent, hov || dragging, bypassed, dimmed);
                hits.push(AqHit { r: bar, target: AqTarget::Param(w.id.to_string()) });
                param_hits.push(Hit { r: bar, t: Target::Knob(w.id.to_string()) });
            }
            WidgetKind::Switch { names } => {
                // Beside others that carry a name over them it stands where their buttons stand.
                let beside = widgets.iter().any(|o| o.row == w.row && matches!(o.kind, WidgetKind::Choice { .. } | WidgetKind::Menu { .. }));
                let (top, high) = if beside { ((w.row_h - 44.0).max(0.0) * 0.5 + 16.0, 26.0) } else { ((w.row_h - 28.0) * 0.5, 28.0) };
                let pill = Rect::new(cell.x + 2.0, cell.y + top, (cell.w - 4.0).max(4.0), high);
                let on = plain.round() as i32 > lo;
                let next = if on { lo } else { (lo + 1).min(hi) };
                let name = label_of(spec, w.id);
                let _ = names;
                aq_chrome::draw_switch(c, pill, on, name, accent, hov, bypassed, dimmed);
                hits.push(AqHit { r: pill, target: AqTarget::ParamStep(w.id.to_string(), next) });
                param_hits.push(Hit { r: pill, t: Target::Choice(w.id.to_string(), next) });
            }
            WidgetKind::Choice { names } => {
                let top = cell.y + (w.row_h - 44.0).max(0.0) * 0.5;
                let label = label_of(spec, w.id);
                c.text_center(Font::new(10), Rect::new(cell.x, top, cell.w, 13.0), aq_chrome::TEXT_SECONDARY.with_alpha(if dimmed { 95 } else { 200 }), label);
                let pill = Rect::new(cell.x, top + 16.0, cell.w, 26.0);
                let sel = (plain.round() as i32 - lo).clamp(0, names.len().saturating_sub(1) as i32) as usize;
                let mut hovered = None;
                let parts = aq_chrome::choice_parts(c, pill, names);
                if let Some((mx, my)) = mouse { hovered = parts.iter().position(|r| r.contains(mx, my)); }
                aq_chrome::draw_choice(c, pill, names, sel, accent, hovered, bypassed, dimmed);
                for (i, seg) in parts.into_iter().enumerate() {
                    hits.push(AqHit { r: seg, target: AqTarget::ParamStep(w.id.to_string(), lo + i as i32) });
                    param_hits.push(Hit { r: seg, t: Target::Choice(w.id.to_string(), lo + i as i32) });
                }
            }
            WidgetKind::Menu { names } => {
                let top = cell.y + (w.row_h - 44.0).max(0.0) * 0.5;
                let label = label_of(spec, w.id);
                c.text_center(Font::new(10), Rect::new(cell.x, top, cell.w, 13.0), aq_chrome::TEXT_SECONDARY.with_alpha(if dimmed { 95 } else { 200 }), label);
                let pill = Rect::new(cell.x, top + 16.0, cell.w, 26.0);
                let _ = names;
                let shown = model.text(w.id);
                aq_chrome::draw_menu_button(c, pill, &shown, accent, hov, dimmed);
                hits.push(AqHit { r: pill, target: AqTarget::ChoiceOpen(w.id.to_string()) });
                param_hits.push(Hit { r: pill, t: Target::Choice(w.id.to_string(), plain.round() as i32) });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_macro_row(
    c: &mut Canvas,
    rect: Rect,
    spec: &AqSpec,
    model: &dyn Model,
    ui: &UiState,
    mouse: Option<(f32, f32)>,
    accent: Color,
    bypassed: bool,
    hits: &mut Vec<AqHit>,
    param_hits: &mut Vec<Hit>,
) {
    aq_chrome::draw_glass(c, rect);
    c.fill_rrect(Rect::new(rect.x + 10.0, rect.y + 10.0, 3.0, 10.0), 1.5, accent.with_alpha(190));
    c.text(Font::new(11).bold(), rect.x + 18.0, rect.y + 7.0, aq_chrome::TEXT_SECONDARY.with_alpha(200), "EASY VIEW");
    let n = spec.macros.len();
    if n == 0 { return; }
    let inner_x = rect.x + 10.0;
    let inner_w = rect.w - 20.0;
    let cell_w = inner_w / n as f32;
    let r = 17.0f32;
    let row_h = aq_chrome::knob_cell_height(r);
    let cy = rect.y + 26.0 + 2.0 + 23.0 + r;
    let _ = row_h;
    for (i, id) in spec.macros.iter().enumerate() {
        let cell = Rect::new(inner_x + i as f32 * cell_w, rect.y + 24.0, cell_w, rect.h - 28.0);
        let cx = cell.cx();
        let hov = hover(mouse, cell);
        let dragging = ui.drag.as_ref().is_some_and(|d| d.id == *id) || ui.pressed == Some(AqTarget::Param((*id).to_string()));
        let norm = model.norm(id);
        let label = spec.param(id).map_or(*id, |p| p.name);
        let value = model.text(id);
        let rest = spec.param(id).map_or(0.0, |p| p.rest());
        let dimmed = spec.is_dimmed(model, id);
        aq_chrome::draw_knob(c, cx, cy, r, norm, label, &value, rest, accent, bypassed, hov, dragging, cell.w, dimmed);
        hits.push(AqHit { r: cell, target: AqTarget::Param((*id).to_string()) });
        param_hits.push(Hit { r: cell, t: Target::Knob((*id).to_string()) });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_keyboard_strip(c: &mut Canvas, rect: Rect, spec: &AqSpec, model: &dyn Model, ui: &UiState, telemetry: &AqTelemetry, accent: Color, secondary: Color, hits: &mut Vec<AqHit>) -> Rect {
    let _ = model;
    aq_chrome::draw_glass(c, rect);
    let area = Rect::new(rect.x + 8.0, rect.y + 8.0, rect.w - 16.0, rect.h - 16.0);
    let held_local = ui.key_down;
    let rects = aq_chrome::draw_keyboard(c, area, spec.layout.key_range, accent, secondary, &|note| {
        let lit = telemetry.note_active(note);
        let local = held_local.map(|(k, _)| k) == Some(note);
        if lit {
            let v = telemetry.velocity(note);
            Some(if v > 0.01 { v } else { 0.75 })
        } else if local {
            Some(held_local.map_or(0.6, |(_, v)| v))
        } else {
            None
        }
    });
    for k in &rects { hits.push(AqHit { r: k.r, target: AqTarget::Key(k.note) }); }
    let _ = ui;
    area
}

struct PopupRow {
    label: String,
    target: AqTarget,
    selected: bool,
}

#[allow(clippy::too_many_arguments)]
fn draw_popup(
    c: &mut Canvas,
    w: f32,
    h: f32,
    spec: &AqSpec,
    model: &dyn Model,
    ed: &AqEditor,
    ui: &mut UiState,
    mouse: Option<(f32, f32)>,
    accent: Color,
    hits: &mut Vec<AqHit>,
) -> (Option<Rect>, usize, usize) {
    let kind = ui.popup.kind.clone();
    let (title, rows): (String, Vec<PopupRow>) = match &kind {
        PopupKind::Presets => {
            let sel = ui.preset;
            let rows = ed
                .presets()
                .iter()
                .enumerate()
                .map(|(i, p)| PopupRow { label: p.name.clone(), target: AqTarget::PresetRow(i), selected: i == sel })
                .collect();
            (format!("Presets · {}", spec.short), rows)
        }
        PopupKind::Choice(id) => {
            let (title, rows) = match spec.param(id) {
                Some(p) => {
                    let names: &[&str] = match p.scale { Scale::Names(n) => n, _ => &[] };
                    let lo = spec.setting_index(id).map_or(0, |k| spec.def.settings[k].range.0);
                    let cur = model.plain(id).round() as i32;
                    let rows = names
                        .iter()
                        .enumerate()
                        .map(|(i, n)| PopupRow { label: (*n).to_string(), target: AqTarget::ChoiceRow { param: id.clone(), value: lo + i as i32 }, selected: lo + i as i32 == cur })
                        .collect();
                    (p.name.to_string(), rows)
                }
                None => ("Options".to_string(), Vec::new()),
            };
            (title, rows)
        }
        PopupKind::None => return (None, 0, 0),
    };
    // Backdrop (hit-testing ignores it when the click lands inside the card).
    hits.push(AqHit { r: Rect::new(0.0, 0.0, w, h), target: AqTarget::PopupDismiss });
    c.fill_rect(Rect::new(0.0, 0.0, w, h), Color::rgb(0x05070a).with_alpha(118));
    let width = (w - 48.0).clamp(240.0, 380.0);
    let x = ((w - width) * 0.5).round();
    let top = aq_chrome::HEADER_H + 8.0;
    let max_h = (h - top - 14.0).max(120.0);
    let header_h = 34.0;
    let row_h = 28.0;
    let pad = 8.0;
    let max_rows = (((max_h - header_h - 2.0 * pad) / row_h).floor() as usize).max(1);
    let rows_len = rows.len();
    let visible = rows_len.min(max_rows);
    // Keep the selected row in view when the popup opens, and clamp the scroll.
    let max_scroll = rows_len.saturating_sub(visible);
    ui.popup.scroll = ui.popup.scroll.min(max_scroll);
    if ui.popup.ensure {
        for (i, r) in rows.iter().enumerate() {
            if r.selected {
                if i < ui.popup.scroll { ui.popup.scroll = i; }
                if i >= ui.popup.scroll + visible { ui.popup.scroll = i + 1 - visible; }
            }
        }
        ui.popup.ensure = false;
    }
    let scroll = ui.popup.scroll.min(max_scroll);
    let card_h = (header_h + 2.0 * pad + visible as f32 * row_h + if rows_len == 0 { 28.0 } else { 0.0 }).min(max_h).ceil();
    let card = Rect::new(x, top, width, card_h);
    // Shadow + glass card.
    c.fill_rrect(Rect::new(card.x + 2.0, card.y + 5.0, card.w, card.h), 14.0, Color::rgb(0x000000).with_alpha(110));
    let inner = aq_chrome::draw_glass(c, card);
    // Header.
    c.text_mid(Font::new(11).bold(), inner.x + 12.0, inner.y + 17.0, aq_chrome::TEXT_SECONDARY, &title);
    let close = Rect::new(inner.right() - 30.0, inner.y + 5.0, 24.0, 24.0);
    let close_hov = hover(mouse, close);
    if close_hov { c.fill_circle(close.cx(), close.cy(), 11.0, Color::rgb(0xffffff).with_alpha(18)); }
    let cross_tone = if close_hov { aq_chrome::TEXT } else { aq_chrome::TEXT_SECONDARY };
    c.line(close.cx() - 4.5, close.cy() - 4.5, close.cx() + 4.5, close.cy() + 4.5, 1.6, cross_tone);
    c.line(close.cx() - 4.5, close.cy() + 4.5, close.cx() + 4.5, close.cy() - 4.5, 1.6, cross_tone);
    c.line(inner.x + 10.0, inner.y + header_h - 1.0, inner.right() - 10.0, inner.y + header_h - 1.0, 1.0, Color::rgb(0xffffff).with_alpha(16));
    let list_x = inner.x + 6.0;
    let list_w = inner.w - 12.0 - if rows_len > visible { 8.0 } else { 0.0 };
    if rows_len == 0 {
        c.text_center(Font::new(11), Rect::new(list_x, inner.y + header_h + 8.0, list_w, 28.0), aq_chrome::TEXT_SECONDARY, "No presets loaded");
    }
    for (vis_i, row) in rows.iter().enumerate().skip(scroll).take(visible) {
        let y = inner.y + header_h + pad * 0.5 + (vis_i - scroll) as f32 * row_h;
        let r = Rect::new(list_x, y, list_w, row_h - 2.0);
        let hov = hover(mouse, r);
        if row.selected {
            c.fill_rrect(r, 7.0, accent.with_alpha(42));
            c.stroke_rrect(r.inset(0.5), 6.5, 1.0, accent.with_alpha(120));
        } else if hov {
            c.fill_rrect(r, 7.0, Color::rgb(0xffffff).with_alpha(12));
        }
        let f = if row.selected { Font::new(12).bold() } else { Font::new(12) };
        let color = if row.selected { aq_chrome::TEXT } else if hov { aq_chrome::TEXT } else { aq_chrome::TEXT_SECONDARY };
        c.text_center(f, Rect::new(r.x + 8.0, r.y, r.w - 16.0, r.h), color, &row.label);
        hits.push(AqHit { r, target: row.target.clone() });
    }
    // Scrollbar.
    if rows_len > visible {
        let track = Rect::new(inner.right() - 8.0, inner.y + header_h + 4.0, 3.0, visible as f32 * row_h - 6.0);
        c.fill_rrect(track, 1.5, Color::rgb(0xffffff).with_alpha(16));
        let thumb_h = (track.h * visible as f32 / rows_len as f32).max(16.0);
        let t = if max_scroll == 0 { 0.0 } else { scroll as f32 / max_scroll as f32 };
        let thumb = Rect::new(track.x, track.y + (track.h - thumb_h) * t, track.w, thumb_h);
        c.fill_rrect(thumb, 1.5, accent.with_alpha(170));
    }
    hits.push(AqHit { r: close, target: AqTarget::PopupClose });
    (Some(card), visible, rows_len)
}

// ---------------------------------------------------------------------------------------------------------------
// Main renderer

static STAMPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// What moves or recolours the whole window. None while a list lies over it: then everything is painted.
fn whole(ed: &AqEditor, c: &Canvas, model: &dyn Model) -> Option<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let ui = ed.ui.lock().unwrap_or_else(|e| e.into_inner());
    if ui.popup.kind != PopupKind::None || c.glowing_text() { return None; }
    let mut h = DefaultHasher::new();
    (c.scale.to_bits(), c.pixmap.width(), c.pixmap.height(), ui.preset, ui.dirty, ui.bypass_ui, ui.ab_slot, ui.zoom, ui.tab, ui.keyboard_open).hash(&mut h);
    (ui.tour, crate::tour::language()).hash(&mut h);
    for id in [ed.spec.power_param, ed.spec.hq_param].into_iter().flatten() { (model.plain(id).round() as i32).hash(&mut h); }
    Some(h.finish())
}

/// Where the mouse is for what lies under the card of the tour: nowhere, while it is on the card.
fn felt(mouse: Option<(f32, f32)>, card: Option<Rect>) -> Option<(f32, f32)> { mouse.filter(|(x, y)| !card.is_some_and(|r| r.contains(*x, *y))) }

/// How each control of the last frame looks now: its value, whether the mouse is on it, whether it is held.
fn parts(ed: &AqEditor, model: &dyn Model, pointer: Option<(f32, f32)>, frame: &FrameInfo) -> Vec<u64> {
    let mouse = felt(pointer, frame.tour.map(|t| t.0));
    use std::hash::{DefaultHasher, Hash, Hasher};
    let spec = ed.spec;
    let ui = ed.ui.lock().unwrap_or_else(|e| e.into_inner());
    let telemetry = ed.telemetry();
    let setting = |h: &mut DefaultHasher, id: &str| {
        (model.plain(id).round() as i32, spec.is_dimmed(model, id)).hash(h);
        (ui.drag.as_ref().is_some_and(|d| d.id == id), matches!(&ui.pressed, Some(AqTarget::Param(p)) if p == id)).hash(h);
    };
    let mut out = Vec::with_capacity(frame.widgets.len() + frame.hits.len());
    for w in &frame.widgets {
        let mut h = DefaultHasher::new();
        setting(&mut h, w.id);
        hover(mouse, w.rect).hash(&mut h);
        out.push(h.finish());
    }
    for hit in &frame.hits {
        let mut h = DefaultHasher::new();
        match &hit.target {
            AqTarget::Param(id) | AqTarget::ParamStep(id, _) | AqTarget::Diagnostic(id) | AqTarget::ChoiceOpen(id) => setting(&mut h, id),
            AqTarget::Key(note) => {
                let lit = telemetry.note_active(*note).then(|| telemetry.velocity(*note).to_bits());
                (lit, ui.key_down.filter(|(k, _)| k == note).map(|(_, v)| v.to_bits())).hash(&mut h);
                out.push(h.finish());
                continue;
            }
            _ => {}
        }
        hover(if matches!(hit.target, AqTarget::Tour(_)) { pointer } else { mouse }, hit.r).hash(&mut h);
        out.push(h.finish());
    }
    out
}

/// Paints the window. When the canvas still holds the last picture of the same window, only what is different is
/// painted: what moves with the sound, and the controls whose value, colour or hover changed.
pub(crate) fn render(ed: &AqEditor, c: &mut Canvas, model: &dyn Model, vstate: &ViewState) -> Vec<Hit> {
    let mouse = ed.ui.lock().unwrap_or_else(|e| e.into_inner()).mouse.or(vstate.mouse);
    let mut shown = ed.shown.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(now) = whole(ed, c, model)
        && c.stamp != 0 && c.stamp == shown.stamp && now == shown.whole
    {
        let last = ed.frame();
        let parts_now = parts(ed, model, mouse, &last);
        let mut damage = last.live.clone();
        let places = last.widgets.iter().map(|w| w.rect).chain(last.hits.iter().map(|h| h.r));
        let header = Rect::new(0.0, 0.0, ed.spec.size.dims().0 as f32, aq_chrome::HEADER_H);
        damage.extend(places.zip(parts_now.iter().zip(&shown.parts)).filter(|(_, (a, b))| a != b)
            // The buttons of the header light up more than themselves.
            .map(|(r, _)| if r.y < aq_chrome::HEADER_H { header } else { r.outset(8.0) }));
        c.begin_region(&damage);
        let hits = paint(ed, c, model, vstate);
        let next = ed.frame();
        let moved = next.widgets != last.widgets || next.live != last.live || next.hits.len() != last.hits.len()
            || whole(ed, c, model) != Some(shown.whole);
        let stamp = c.stamp;
        c.begin_frame(None);
        if !moved {
            c.stamp = stamp;
            shown.parts = parts_now;
            return hits;
        }
    }
    c.begin_frame(None);
    let card = |ed: &AqEditor| ed.frame.lock().ok().and_then(|f| f.tour).map(|t| t.0);
    let was = card(ed);
    let mut hits = paint(ed, c, model, vstate);
    // The card of another step lies somewhere else: what is under it now must not look as if the mouse were on it.
    let is = card(ed);
    if is != was && felt(mouse, was) != felt(mouse, is) {
        c.begin_frame(None);
        hits = paint(ed, c, model, vstate);
    }
    c.stamp = STAMPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    *shown = crate::editor::Shown { stamp: c.stamp, whole: whole(ed, c, model).unwrap_or(0), parts: parts(ed, model, mouse, &ed.frame()) };
    hits
}

fn paint(ed: &AqEditor, c: &mut Canvas, model: &dyn Model, vstate: &ViewState) -> Vec<Hit> {
    let spec = ed.spec;
    let layout: &'static AqLayout = &spec.layout;
    let family = spec.family;
    let accent = family.accent();
    let secondary = family.secondary();
    let (w, h) = (spec.size.dims().0 as f32, spec.size.dims().1 as f32);
    let mut ui = ed.ui.lock().unwrap_or_else(|e| e.into_inner());
    let preset_count = ed.presets().len();
    if preset_count > 0 { ui.preset = ui.preset.min(preset_count - 1); }
    let tab_count = spec.tabs.len().max(1);
    ui.tab = ui.tab.min(tab_count - 1);
    let most = spec.layout.numbered.map_or(i32::MAX, |(id, least)| model.plain(id).round() as i32 + least);
    let there = |k: usize| spec.tabs.get(k).and_then(|t| t.name.parse::<i32>().ok()).is_none_or(|n| n <= most);
    while !there(ui.tab) && ui.tab > 0 { ui.tab -= 1; }
    let cur: Vec<i32> = spec.params.iter().map(|p| model.plain(p.id).round() as i32).collect();
    if spec.steps_differ(&cur, &ui.baseline) { ui.dirty = true; }
    let bypassed = match spec.power_param.and_then(|id| spec.setting_index(id)) {
        Some(k) => {
            let s = &spec.def.settings[k];
            model.plain(s.id) > s.range.0 as f32 + 0.5
        }
        None => ui.bypass_ui,
    };
    let hq_on = spec.hq_on(&|id| model.plain(id));
    // Show the current oversampling value in the header when there is more than one active step (1×/2×/4×);
    // a two-state Off/On HQ keeps the compact "HQ" label.
    let hq_label: Option<String> = spec.hq_param.and_then(|id| {
        let k = spec.setting_index(id)?;
        let (lo, hi) = spec.def.settings[k].range;
        (hi - lo + 1 > 2).then(|| model.text(id))
    });
    let pointer = ui.mouse.or(vstate.mouse);
    let mouse = felt(pointer, ui.tour.and(ed.frame.lock().ok().and_then(|f| f.tour)).map(|t| t.0));
    let preset_name: Option<String> = ed.presets().get(ui.preset).map(|p| p.name.clone());
    let telemetry = ed.telemetry();
    let tail = if layout.tool.is_some() { ed.tail() } else { Vec::new() };

    let tour = crate::tour::of(spec.name);
    aq_chrome::draw_background(c, w, h, family.deep());
    let header = aq_chrome::draw_header(
        c,
        &AqHeaderSpec {
            name: spec.name,
            category: spec.category,
            accent,
            secondary,
            deep: family.deep(),
            preset: preset_name.as_deref(),
            dirty: ui.dirty,
            bypassed,
            ab: ui.ab_slot,
            has_hq: spec.hq_param.is_some(),
            hq_on,
            hq_label: hq_label.as_deref(),
            has_keyboard: spec.keyboard,
            keyboard_open: ui.keyboard_open,
            scale: ui.zoom,
            tour: (!tour.is_empty()).then_some(ui.tour.is_some()),
        },
        mouse,
    );

    let mut hits: Vec<AqHit> = Vec::new();
    let mut issues: Vec<String> = Vec::new();
    let mut param_hits: Vec<Hit> = Vec::new();
    let mut card_rects: Vec<Rect> = Vec::new();
    let mut widgets_out: Vec<WidgetInfo> = Vec::new();
    let mut visualizer_rect: Option<Rect> = None;
    hits.push(AqHit { r: header.power, target: AqTarget::Power });
    hits.push(AqHit { r: header.preset_prev, target: AqTarget::PresetPrev });
    hits.push(AqHit { r: header.preset_next, target: AqTarget::PresetNext });
    hits.push(AqHit { r: header.preset_menu, target: AqTarget::PresetOpen });
    hits.push(AqHit { r: header.ab_a, target: AqTarget::AbA });
    hits.push(AqHit { r: header.ab_b, target: AqTarget::AbB });
    hits.push(AqHit { r: header.ab_copy, target: AqTarget::AbCopy });
    if let Some(r) = header.hq {
        hits.push(AqHit { r, target: AqTarget::Hq });
        // The HQ button edits a real parameter: give it a Target so right click opens the generic parameter menu.
        if let Some(id) = spec.hq_param {
            let step = spec.setting_index(id).map_or(0, |_| model.plain(id).round() as i32);
            param_hits.push(Hit { r, t: Target::Choice(id.to_string(), step) });
        }
    }
    if let Some(r) = header.keyboard { hits.push(AqHit { r, target: AqTarget::KeyboardToggle }); }
    if let Some(r) = header.tour { hits.push(AqHit { r, target: AqTarget::Tour(crate::tour::Button::Begin) }); }
    if header.scales.len() == 1 {
        hits.push(AqHit { r: header.scales[0], target: AqTarget::ScaleCycle });
    } else {
        for (i, r) in header.scales.iter().enumerate() { hits.push(AqHit { r: *r, target: AqTarget::Scale(i) }); }
    }

    // ---------------------------------------------------------------- body regions
    let mut content = Rect::new(MARGIN, CONTENT_TOP, w - 2.0 * MARGIN, h - CONTENT_TOP - MARGIN);
    let mut kb_rect: Option<Rect> = None;
    if spec.keyboard && ui.keyboard_open {
        let kb = Rect::new(content.x, content.bottom() - KEYBOARD_H, content.w, KEYBOARD_H);
        content.h -= KEYBOARD_H + 12.0;
        kb_rect = Some(kb);
    }
    let diag: Vec<&'static str> = spec.params.iter().filter(|p| spec.is_diagnostic(p.id)).map(|p| p.id).collect();
    let readouts: &'static [Readout] = layout.default_readouts(family);
    // `Visualizer::None` resolves to the family fallback, so a visualiser card is always drawn.
    let show_vis = spec.effective_visualizer() != Visualizer::None;
    let show_bar = !diag.is_empty() || !readouts.is_empty();
    let mut live: Vec<Rect> = Vec::new();
    let mut plot_rect: Option<Rect> = None;
    let mut keys_area: Option<Rect> = None;
    let r0 = match spec.size {
        aq_chrome::AqSize::Compact => 15.0,
        aq_chrome::AqSize::Standard => 16.0,
        aq_chrome::AqSize::Flagship => 16.0,
        aq_chrome::AqSize::Instrument => 15.0,
    };

    // Tabs (shared by every template).
    let stage = layout.template == Template::Stage;
    let tabs: Vec<(Rect, usize)> = if spec.tabs.len() >= 2 && !stage {
        let bar = Rect::new(content.x, content.y, content.w, 28.0);
        let mut x = bar.x;
        let mut list = Vec::new();
        for (i, t) in spec.tabs.iter().enumerate().filter(|(k, _)| there(*k)) {
            let tw = c.text_width(Font::new(12).bold(), t.name) + 26.0;
            let r = Rect::new(x, bar.y, tw, 28.0);
            let active = i == ui.tab;
            let hov = hover(mouse, r);
            aq_chrome::draw_tab(c, r, t.name, active, accent, hov);
            hits.push(AqHit { r, target: AqTarget::Tab(i) });
            list.push((r, i));
            x += tw + 6.0;
        }
        if x > bar.right() + 0.5 { issues.push(format!("tabs overflow: {:.0}px past the right margin", x - bar.right())); }
        content.y += 28.0 + 10.0;
        content.h -= 38.0;
        list
    } else {
        Vec::new()
    };
    let _ = tabs;

    // Easy View macro row.
    if !spec.macros.is_empty() && !stage {
        let h_macro = 112.0f32;
        let rect = Rect::new(content.x, content.y, content.w, h_macro);
        draw_macro_row(c, rect, spec, model, &ui, mouse, accent, bypassed, &mut hits, &mut param_hits);
        content.y += h_macro + CARD_GAP;
        content.h -= h_macro + CARD_GAP;
        if content.h < 40.0 {
            issues.push("macro row leaves no room for controls".into());
            content.h = 40.0;
        }
    }

    let visible_ids: Vec<&'static str> = spec.tab_params(ui.tab);
    let template = if spec.keyboard && layout.template == Template::Stacked { Template::Instrument } else { layout.template };

    match template {
        Template::Stage => {
            // The desk: the macros, and under them the row of a tab.
            const DESK_H: f32 = 196.0;
            let desk = Rect::new(content.x, content.bottom() - DESK_H, content.w, DESK_H);
            let scene = Rect::new(0.0, aq_chrome::HEADER_H, w, desk.y - 12.0 - aq_chrome::HEADER_H);
            if let Some(draw) = layout.custom {
                c.push_clip(scene);
                let (mouse, hand) = ui.hold.as_ref().map_or((mouse, None), |h| (Some(h.at), Some(h.hand)));
                draw(&mut AqPaint { c, model, telemetry, spec, plot: scene, accent, secondary, bypassed, tail: &tail, mouse, hand, params: &mut param_hits, tab: ui.tab, kept: &ed.still });
                c.pop_clip();
            }
            c.line(0.0, scene.bottom() + 0.5, w, scene.bottom() + 0.5, 1.0, Color::rgb(0x000000).with_alpha(120));
            (plot_rect, visualizer_rect) = (Some(scene), Some(scene));
            aq_chrome::draw_glass(c, desk);
            card_rects.push(desk);
            let mut iss = Vec::new();
            let row = plan_row(c, spec, model, spec.macros, desk.w - 24.0, 19.0, &mut iss);
            draw_widgets(c, Rect::new(desk.x + 12.0, desk.y + 10.0, desk.w - 24.0, row.height), 0, &row.widgets, spec, model, &ui, mouse, accent, bypassed, &mut hits, &mut param_hits, &mut widgets_out);
            let split = desk.y + 10.0 + row.height + 6.0;
            c.line(desk.x + 14.0, split, desk.right() - 14.0, split, 1.0, Color::rgb(0xffffff).with_alpha(14));
            let rail = if spec.tabs.len() >= 2 { 78.0 } else { 0.0 };
            let low = desk.bottom() - split;
            // Names of one or two letters stand three in a row, the others have a row each.
            let mut rows: Vec<Vec<usize>> = Vec::new();
            for (i, t) in spec.tabs.iter().enumerate().filter(|(k, _)| rail > 0.0 && there(*k)) {
                let short = t.name.len() <= 2;
                match rows.last_mut().filter(|r| short && r.len() < 3 && spec.tabs[r[0]].name.len() <= 2) { Some(row) => row.push(i), None => rows.push(vec![i]) }
            }
            let n = rows.len() as f32;
            let (high, gap) = if n > 3.0 { (((low - 10.0) / n - 1.5).min(24.0), 1.5) } else { (24.0, 4.0) };
            for (row, of) in rows.iter().enumerate() {
                let y = split + (low - (n * high + (n - 1.0) * gap)) * 0.5 + row as f32 * (high + gap);
                let w = if of.len() > 1 { (rail - 12.0) / 3.0 } else { rail - 16.0 };
                for (k, i) in of.iter().enumerate() {
                    let r = Rect::new(desk.x + 12.0 + k as f32 * w, y, if of.len() > 1 { w - 2.0 } else { w }, high);
                    aq_chrome::draw_tab(c, r, spec.tabs[*i].name, *i == ui.tab, accent, hover(mouse, r));
                    hits.push(AqHit { r, target: AqTarget::Tab(*i) });
                }
            }
            let wide = desk.w - 24.0 - rail;
            let row = plan_row(c, spec, model, &visible_ids, wide, 14.0, &mut iss);
            draw_widgets(c, Rect::new(desk.x + 12.0 + rail, split + (low - row.height) * 0.5, wide, row.height), 1, &row.widgets, spec, model, &ui, mouse, accent, bypassed, &mut hits, &mut param_hits, &mut widgets_out);
            issues.extend(iss);
        }
        Template::Instrument => {
            let main = content;
            let mut controls = main;
            let mut vis_rect: Option<Rect> = None;
            if show_vis {
                let vis_w = if main.w >= 760.0 { 292.0 } else if main.w >= 640.0 { 250.0 } else { 220.0 };
                vis_rect = Some(Rect::new(main.right() - vis_w, main.y, vis_w, main.h));
                controls.w = (main.w - vis_w - CARD_GAP).max(120.0);
            } else if show_bar {
                let bar = Rect::new(main.x, main.y, main.w, 44.0);
                live.push(bar);
                draw_monitor_bar(c, bar, spec, model, telemetry, &ui, accent, mouse, &diag, readouts, &mut hits, &mut param_hits, &mut issues);
                controls.y += 44.0 + 12.0;
                controls.h -= 56.0;
            }
            // Fit controls: try smaller knobs until the cards fit the available height.
            let mut chosen_r = r0;
            let mut plans = Vec::new();
            let mut total = 0.0f32;
            let mut best_issues = Vec::new();
            for step in 0..5 {
                let r = r0 - step as f32;
                if r < 11.0 { break; }
                let mut iss = Vec::new();
                let (p, t) = plan_cards(c, spec, model, &visible_ids, controls.w, r, &mut iss);
                chosen_r = r;
                plans = p;
                total = t;
                best_issues = iss;
                if total <= controls.h { break; }
            }
            if total > controls.h + 0.5 {
                best_issues.push(format!("controls need {total:.0}px but only {:.0}px are available; split them across tabs", controls.h));
            }
            issues.extend(best_issues);
            let _ = chosen_r;
            if vis_rect.is_some() || show_bar {
                if controls.h > total + 0.5 {
                    stretch_cards(&mut plans, controls.h - total);
                    total = controls.h;
                }
            }
            if let Some(v) = vis_rect {
                plot_rect = Some(draw_visualizer(c, v, spec, model, telemetry, &ui, accent, secondary, mouse, bypassed, &diag, readouts, &tail, &ed.still, &mut hits, &mut param_hits, &mut issues));
                visualizer_rect = Some(v);
            }
            let y0 = if vis_rect.is_some() || show_bar {
                controls.y
            } else {
                controls.y + ((controls.h - total) * 0.5).max(0.0)
            };
            draw_cards(c, &plans, controls.x, y0, controls.w, spec, model, &ui, mouse, accent, bypassed, &mut hits, &mut param_hits, &mut card_rects, &mut widgets_out);
        }
        Template::Stacked => {
            let area = content;
            let mut plans = Vec::new();
            let mut total = 0.0f32;
            let mut best_issues = Vec::new();
            let min_top = if show_vis { 96.0 } else if show_bar { 44.0 } else { 0.0 };
            for step in 0..6 {
                let r = r0 - step as f32;
                if r < 11.0 { break; }
                let mut iss = Vec::new();
                let (p, t) = plan_cards(c, spec, model, &visible_ids, area.w, r, &mut iss);
                plans = p;
                total = t;
                best_issues = iss;
                if total + min_top + if min_top > 0.0 { CARD_GAP } else { 0.0 } <= area.h + 0.5 { break; }
            }
            let need = total + if show_vis || show_bar { CARD_GAP + min_top } else { 0.0 };
            if need > area.h + 0.5 {
                best_issues.push(format!("body needs {need:.0}px but only {:.0}px are available; reduce parameters or use tabs", area.h));
            }
            issues.extend(best_issues);
            if show_vis {
                let vis_h = (area.h - total - CARD_GAP).max(96.0);
                let vis = Rect::new(area.x, area.y, area.w, vis_h);
                visualizer_rect = Some(vis);
                plot_rect = Some(draw_visualizer(c, vis, spec, model, telemetry, &ui, accent, secondary, mouse, bypassed, &diag, readouts, &tail, &ed.still, &mut hits, &mut param_hits, &mut issues));
                let cy = vis.bottom() + CARD_GAP;
                draw_cards(c, &plans, area.x, cy, area.w, spec, model, &ui, mouse, accent, bypassed, &mut hits, &mut param_hits, &mut card_rects, &mut widgets_out);
            } else if show_bar {
                let bar = Rect::new(area.x, area.y, area.w, 44.0);
                live.push(bar);
                draw_monitor_bar(c, bar, spec, model, telemetry, &ui, accent, mouse, &diag, readouts, &mut hits, &mut param_hits, &mut issues);
                let cy = bar.bottom() + CARD_GAP;
                draw_cards(c, &plans, area.x, cy, area.w, spec, model, &ui, mouse, accent, bypassed, &mut hits, &mut param_hits, &mut card_rects, &mut widgets_out);
            } else {
                let y0 = area.y + ((area.h - total) * 0.5).max(0.0);
                draw_cards(c, &plans, area.x, y0, area.w, spec, model, &ui, mouse, accent, bypassed, &mut hits, &mut param_hits, &mut card_rects, &mut widgets_out);
            }
        }
        Template::Split => {
            let mut area = content;
            if show_bar && !show_vis {
                let bar = Rect::new(area.x, area.y, area.w, 44.0);
                live.push(bar);
                draw_monitor_bar(c, bar, spec, model, telemetry, &ui, accent, mouse, &diag, readouts, &mut hits, &mut param_hits, &mut issues);
                area.y += 44.0 + 12.0;
                area.h -= 56.0;
            }
            let mut controls = area;
            let mut vis_rect: Option<Rect> = None;
            if show_vis {
                let split = layout.split.clamp(0.30, 0.62);
                let vis_w = ((area.w - CARD_GAP) * split).round();
                vis_rect = Some(Rect::new(area.x, area.y, vis_w, area.h));
                controls.x = area.x + vis_w + CARD_GAP;
                controls.w = (area.w - vis_w - CARD_GAP).max(120.0);
            }
            let mut plans = Vec::new();
            let mut total = 0.0f32;
            let mut best_issues = Vec::new();
            for step in 0..6 {
                let r = r0 - step as f32;
                if r < 11.0 { break; }
                let mut iss = Vec::new();
                let (p, t) = plan_cards(c, spec, model, &visible_ids, controls.w, r, &mut iss);
                plans = p;
                total = t;
                best_issues = iss;
                if total <= controls.h { break; }
            }
            if total > controls.h + 0.5 {
                best_issues.push(format!("controls need {total:.0}px but only {:.0}px are available; reduce parameters or use tabs", controls.h));
            }
            issues.extend(best_issues);
            if controls.h > total + 0.5 {
                stretch_cards(&mut plans, controls.h - total);
                total = controls.h;
            }
            if let Some(v) = vis_rect {
                plot_rect = Some(draw_visualizer(c, v, spec, model, telemetry, &ui, accent, secondary, mouse, bypassed, &diag, readouts, &tail, &ed.still, &mut hits, &mut param_hits, &mut issues));
                visualizer_rect = Some(v);
            }
            let y0 = controls.y + ((controls.h - total) * 0.5).max(0.0);
            draw_cards(c, &plans, controls.x, y0, controls.w, spec, model, &ui, mouse, accent, bypassed, &mut hits, &mut param_hits, &mut card_rects, &mut widgets_out);
        }
    }

    // Keyboard strip (drawn before the popup overlay).
    if let Some(kb) = kb_rect {
        let area = draw_keyboard_strip(c, kb, spec, model, &ui, telemetry, accent, secondary, &mut hits);
        keys_area = Some(area);
    }

    // The tour lies over the window, and a list over the tour.
    let shown = ui.tour.filter(|_| !tour.is_empty()).map(|at| {
        let win = crate::tour::Window { size: (w, h), header: &header, plot: plot_rect, keys: kb_rect, accent, mouse: pointer, preset: preset_name.as_deref().filter(|_| !ui.dirty) };
        crate::tour::draw(c, tour, at, &win, &mut hits)
    });

    // Popup overlay.
    let mut popup_card = None;
    let mut popup_visible = 0;
    let mut popup_rows = 0;
    if ui.popup.kind != PopupKind::None {
        let (card, visible, rows) = draw_popup(c, w, h, spec, model, ed, &mut ui, mouse, accent, &mut hits);
        popup_card = card;
        popup_visible = visible;
        popup_rows = rows;
    }

    live.extend(visualizer_rect);
    if let Ok(mut f) = ed.frame.lock() {
        *f = FrameInfo {
            hits: hits.clone(), issues, popup_card, popup_visible, popup_rows, keys_area, plot: plot_rect,
            cards: card_rects, visualizer: visualizer_rect, keyboard: kb_rect, widgets: widgets_out, live, tour: shown,
        };
    }
    param_hits
}
