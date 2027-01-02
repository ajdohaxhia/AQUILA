// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The shared AQ Suite visual foundation: the 44 px Logic-style header, the family palette and materials, the control
//! kit (knobs, pills, badges, tabs), the optional keyboard and the real-signal visualisers.
//!
//! This module is the single implementation of the AQ look. `aquila-fx` (`panel`) and `aquila-synths` re-export it, and
//! the `aq-ui` crate builds [`aq_ui::AqEditor`] on top of it, so every one of the 91 AQ plugins — and any existing
//! `ML` panel that opts in — draws the very same chrome and widgets. Nothing here allocates per frame more than the
//! small vectors needed for hit testing, and nothing here touches the host.

use std::f32::consts::PI;

use os_ui::{Canvas, Color, Font, Rect};

/// Height of the unified header, logical px.
pub const HEADER_H: f32 = 44.0;
/// Outer margin of the body grid, logical px.
pub const MARGIN: f32 = 20.0;
/// Gap between cards, logical px (the spec allows 12–16).
pub const CARD_GAP: f32 = 14.0;
/// First y of the body area (header + breathing room).
pub const CONTENT_TOP: f32 = HEADER_H + 12.0;
/// Alpha share kept by curves, arcs and meters in bypass (35%).
pub const BYPASS_DIM: f32 = 0.35;
/// Alpha share of a control attenuated by an `AqDimRule` (conditional control that is still operable).
pub const CONTROL_DIM: f32 = 0.42;
/// Height of the expanded keyboard strip.
pub const KEYBOARD_H: f32 = 76.0;

// ---------------------------------------------------------------------------------------------------------------
// Palette and materials (compiti/suite-50-plugin-aq.md, "Superfici e materiali")

/// Primary text.
pub const TEXT: Color = Color::rgb(0xeef0f4);
/// Secondary text.
pub const TEXT_SECONDARY: Color = Color::rgb(0xa7acb8);
/// Small axis / tick labels (dB and Hz scales, meter scale): dimmer than secondary labels, but still ≥ 4.5:1 against
/// the glass cards (7.2:1 on `GLASS_TOP`, 7.5:1 on `GLASS_BOTTOM`) so 10 px ticks stay legible.
pub const TEXT_AXIS: Color = Color::rgb(0x9aa1ae);
/// Disabled / hint text.
pub const TEXT_DISABLED: Color = Color::rgb(0x686f7c);
/// Body gradient top (antracite anodizzato).
pub const BODY_TOP: Color = Color::rgb(0x24262c);
/// Body gradient bottom.
pub const BODY_BOTTOM: Color = Color::rgb(0x1b1d22);
/// Deep body top (mastering / metering).
pub const DEEP_TOP: Color = Color::rgb(0x1d2027);
/// Deep body bottom.
pub const DEEP_BOTTOM: Color = Color::rgb(0x111318);
/// Glass card gradient top.
pub const GLASS_TOP: Color = Color::rgb(0x101319);
/// Glass card gradient bottom.
pub const GLASS_BOTTOM: Color = Color::rgb(0x0b0d11);
/// Glass card hairline rim.
pub const GLASS_EDGE: Color = Color::rgb(0x2a2f3b);
/// Knob track / hairline.
pub const KNOB_TRACK: Color = Color::rgb(0x282d39);
/// Generic edge.
pub const EDGE: Color = Color::rgb(0x3a3d46);

/// Amber diagnostics (`Delta`, `Solo`, …).
pub const AMBER: Color = Color::rgb(0xf5b85b);
/// Coral diagnostics (`Listen`, `Mute`, clip, GR).
pub const CORAL: Color = Color::rgb(0xf27d8b);
/// Cream state (drive / saturation).
pub const CREAM: Color = Color::rgb(0xf3d9a4);
/// Acquamarina state (tail / shimmer).
pub const AQUA: Color = Color::rgb(0x64d8cb);
/// Green state (correlation / OK).
pub const GREEN: Color = Color::rgb(0x4ade9a);
/// Red state (clip / danger).
pub const RED: Color = Color::rgb(0xff5a65);
/// Ice white (active keys / envelopes).
pub const ICE: Color = Color::rgb(0xeef0f4);

/// Dark or light ink for text over `face`.
pub fn ink(face: Color) -> Color {
    if 3 * u32::from(face.r) + 6 * u32::from(face.g) + u32::from(face.b) > 1150 { Color::rgb(0x14161a) } else { Color::rgb(0xffffff) }
}

/// `c` at 35% alpha when `bypassed`, else unchanged. Used for every curve, arc, meter and indicator that must dim in
/// bypass while labels stay fully readable.
pub fn dim(c: Color, bypassed: bool) -> Color {
    if bypassed { c.with_alpha((f32::from(c.a) * BYPASS_DIM).round().clamp(0.0, 255.0) as u8) } else { c }
}

/// Linear amplitude to dBFS, with silence at −120 dB.
pub fn dbfs(peak: f32) -> f32 {
    if !peak.is_finite() || peak <= 1e-6 { -120.0 } else { 20.0 * peak.log10() }
}

/// `db` in dBFS as a 0..1 bar height over −60..0 dB.
pub fn level_norm(db: f32) -> f32 { (db.clamp(-60.0, 0.0) + 60.0) / 60.0 }

// ---------------------------------------------------------------------------------------------------------------
// Families and size classes

/// The families of the AQ catalog, each with the accent pair of the design brief.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AqFamily {
    Eq,
    Dynamics,
    Color,
    Space,
    Modulation,
    Stereo,
    Piano,
    Keys,
    Drums,
    Bass,
    Strings,
    Guitar,
    World,
    Vocal,
    Mello,
    Synth,
    Workstation,
}

impl AqFamily {
    /// Every family, in catalog order.
    pub const ALL: [AqFamily; 17] = [
        AqFamily::Eq, AqFamily::Dynamics, AqFamily::Color, AqFamily::Space, AqFamily::Modulation,
        AqFamily::Stereo, AqFamily::Piano, AqFamily::Keys, AqFamily::Drums, AqFamily::Bass,
        AqFamily::Strings, AqFamily::Guitar, AqFamily::World, AqFamily::Vocal, AqFamily::Mello,
        AqFamily::Synth, AqFamily::Workstation,
    ];

    /// Main accent.
    pub const fn accent(self) -> Color {
        match self {
            AqFamily::Eq => Color::rgb(0x4ea8ff),
            AqFamily::Dynamics => Color::rgb(0x3ecf8e),
            AqFamily::Color => Color::rgb(0xf0a35a),
            AqFamily::Space => Color::rgb(0x9d8cff),
            AqFamily::Modulation => Color::rgb(0xee7bc1),
            AqFamily::Stereo => Color::rgb(0x6aa8ff),
            AqFamily::Piano => Color::rgb(0x7fb2f0),
            AqFamily::Keys => Color::rgb(0x8ab6f2),
            AqFamily::Drums => Color::rgb(0xef7d6e),
            AqFamily::Bass => Color::rgb(0x7ed957),
            AqFamily::Strings => Color::rgb(0xdfb973),
            AqFamily::Guitar => Color::rgb(0xe8a56a),
            AqFamily::World => Color::rgb(0x7bbf9c),
            AqFamily::Vocal => Color::rgb(0xe8c484),
            AqFamily::Mello => Color::rgb(0xe8c484),
            AqFamily::Synth => Color::rgb(0x46c8f5),
            AqFamily::Workstation => Color::rgb(0xa78bfa),
        }
    }

    /// Secondary accent / state colour.
    pub const fn secondary(self) -> Color {
        match self {
            AqFamily::Eq => Color::rgb(0x5ad2ff),
            AqFamily::Dynamics => Color::rgb(0xf27d8b),
            AqFamily::Color => Color::rgb(0xf3d9a4),
            AqFamily::Space => Color::rgb(0x64d8cb),
            AqFamily::Modulation => Color::rgb(0x46c8f5),
            AqFamily::Stereo => Color::rgb(0x4ade9a),
            AqFamily::Piano => Color::rgb(0xeef0f4),
            AqFamily::Keys => Color::rgb(0xe8c484),
            AqFamily::Drums => Color::rgb(0xf3d9a4),
            AqFamily::Bass => Color::rgb(0x64d8cb),
            AqFamily::Strings => Color::rgb(0xf3d9a4),
            AqFamily::Guitar => Color::rgb(0xf3d9a4),
            AqFamily::World => Color::rgb(0x64d8cb),
            AqFamily::Vocal => Color::rgb(0x64d8cb),
            AqFamily::Mello => Color::rgb(0x7bbf9c),
            AqFamily::Synth => Color::rgb(0xa78bfa),
            AqFamily::Workstation => Color::rgb(0x46c8f5),
        }
    }

    /// The deeper anodised body used for mastering / metering surfaces.
    pub const fn deep(self) -> bool { matches!(self, AqFamily::Eq | AqFamily::Dynamics | AqFamily::Stereo) }

    /// The family name used in the canonical AQ catalog (`catalog.json`).
    pub const fn catalog_name(self) -> &'static str {
        match self {
            AqFamily::Eq => "Eq",
            AqFamily::Dynamics => "Dynamics",
            AqFamily::Color => "Color",
            AqFamily::Space => "Space",
            AqFamily::Modulation => "Modulation",
            AqFamily::Stereo => "Stereo",
            AqFamily::Piano => "Piano",
            AqFamily::Keys => "Keys",
            AqFamily::Drums => "Drums",
            AqFamily::Bass => "Bass",
            AqFamily::Strings => "Strings",
            AqFamily::Guitar => "Guitar",
            AqFamily::World => "World",
            AqFamily::Vocal => "Vocal",
            AqFamily::Mello => "Mello",
            AqFamily::Synth => "Synth",
            AqFamily::Workstation => "Workstation",
        }
    }

    /// Parse a catalog family name (`"Eq"`, `"Space"`, …; case-insensitive).
    pub fn from_catalog(name: &str) -> Option<AqFamily> {
        AqFamily::ALL.into_iter().find(|f| f.catalog_name().eq_ignore_ascii_case(name) || f.label().eq_ignore_ascii_case(name))
    }

    /// Human label (uppercase, for captions).
    pub const fn label(self) -> &'static str {
        match self {
            AqFamily::Eq => "EQ",
            AqFamily::Dynamics => "DYNAMICS",
            AqFamily::Color => "COLOR",
            AqFamily::Space => "SPACE",
            AqFamily::Modulation => "MODULATION",
            AqFamily::Stereo => "STEREO / UTILITY",
            AqFamily::Piano => "PIANO",
            AqFamily::Keys => "KEYS",
            AqFamily::Drums => "DRUMS",
            AqFamily::Bass => "BASS",
            AqFamily::Strings => "ORCHESTRAL",
            AqFamily::Guitar => "GUITAR",
            AqFamily::World => "WORLD",
            AqFamily::Vocal => "VOCAL",
            AqFamily::Mello => "MELLO",
            AqFamily::Synth => "SYNTH",
            AqFamily::Workstation => "WORKSTATION",
        }
    }
}

/// The four window formats of the AQ Suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AqSize {
    /// Compact FX / utility: 540 × 360.
    Compact,
    /// Standard FX: 680 × 440.
    Standard,
    /// Flagship EQ / spectral / multiband / metering: 860 × 520.
    Flagship,
    /// Synth / keys / orchestral / workstation: 920 × 580.
    Instrument,
}

impl AqSize {
    /// Logical window size.
    pub const fn dims(self) -> (u32, u32) {
        match self { AqSize::Compact => (540, 360), AqSize::Standard => (680, 440), AqSize::Flagship => (860, 520), AqSize::Instrument => (920, 580) }
    }

    /// Catalog label.
    pub const fn label(self) -> &'static str {
        match self { AqSize::Compact => "compact", AqSize::Standard => "standard", AqSize::Flagship => "flagship", AqSize::Instrument => "instrument" }
    }
}

/// The zoom steps of the chrome scale control (percent).
pub const SCALES: [u8; 3] = [100, 125, 150];

// ---------------------------------------------------------------------------------------------------------------
// Material helpers

/// A recessed obsidian glass card with a crisp hairline rim and soft inner top highlight. Returns the inset content
/// rect (2 px inside the rim).
pub fn draw_glass(c: &mut Canvas, r: Rect) -> Rect {
    c.fill_rect_gradient(r, GLASS_TOP, GLASS_BOTTOM, 12.0);
    c.stroke_rrect(r.inset(0.5), 11.5, 1.0, GLASS_EDGE);
    c.line(r.x + 14.0, r.y + 1.0, r.right() - 14.0, r.y + 1.0, 1.0, Color::rgb(0xffffff).with_alpha(18));
    r.inset(2.0)
}

/// The anodised body and its specular top edge; call once at the start of a frame.
pub fn draw_background(c: &mut Canvas, w: f32, h: f32, deep: bool) {
    c.clear(if deep { DEEP_BOTTOM } else { BODY_BOTTOM });
    c.fill_rect_gradient(
        Rect::new(0.0, 0.0, w, h),
        if deep { DEEP_TOP } else { BODY_TOP },
        if deep { DEEP_BOTTOM } else { BODY_BOTTOM },
        0.0,
    );
    c.line(0.0, 0.5, w, 0.5, 1.0, Color::rgb(0xffffff).with_alpha(20));
}

// ---------------------------------------------------------------------------------------------------------------
// Small glyphs drawn as vectors (no font dependency)

fn chevron(c: &mut Canvas, cx: f32, cy: f32, dir: f32, size: f32, color: Color, width: f32) {
    let pts = [(cx - dir * size * 0.34, cy - size * 0.52), (cx + dir * size * 0.34, cy), (cx - dir * size * 0.34, cy + size * 0.52)];
    c.polyline(&pts, width, color);
}

fn caret_down(c: &mut Canvas, cx: f32, cy: f32, size: f32, color: Color) {
    let pts = [(cx - size * 0.55, cy - size * 0.28), (cx, cy + size * 0.34), (cx + size * 0.55, cy - size * 0.28)];
    c.polyline(&pts, 1.5, color);
}

fn mini_keyboard(c: &mut Canvas, cx: f32, cy: f32, tone: Color, open: bool) {
    let w = 17.0;
    let h = 11.0;
    let r = Rect::new(cx - w * 0.5, cy - h * 0.5, w, h);
    c.stroke_rrect(r.inset(0.5), 2.0, 1.0, tone.with_alpha(if open { 230 } else { 150 }));
    for k in 1..5 {
        let x = r.x + w * k as f32 / 5.0;
        c.line(x, r.y + 1.0, x, r.bottom() - 1.0, 0.8, tone.with_alpha(if open { 170 } else { 100 }));
    }
    for k in [0usize, 1, 3] {
        let x = r.x + w * (k as f32 + 0.72) / 5.0;
        c.fill_rect(Rect::new(x, r.y + 1.0, 2.2, h * 0.52), tone.with_alpha(if open { 235 } else { 150 }));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Header

/// Everything the header shows.
#[derive(Clone, Copy, Debug)]
pub struct AqHeaderSpec<'a> {
    /// Full plugin name, `"AQ …"`.
    pub name: &'a str,
    /// Muted category under the name.
    pub category: &'a str,
    /// Family accent.
    pub accent: Color,
    /// Family secondary / state colour.
    pub secondary: Color,
    /// Deep body (mastering / metering).
    pub deep: bool,
    /// Current preset name (`None`: "Default").
    pub preset: Option<&'a str>,
    /// A parameter changed since the preset was loaded.
    pub dirty: bool,
    /// Bypassed (power ring gray).
    pub bypassed: bool,
    /// Active compare slot: 0 = A, 1 = B.
    pub ab: u8,
    /// Show the HQ / oversampling button.
    pub has_hq: bool,
    /// HQ is on.
    pub hq_on: bool,
    /// Current HQ value text when the oversampling parameter has more than two steps (e.g. `1×`, `2×`, `4×`): the
    /// header then shows `HQ <value>` and widens the button. `None` keeps the compact `HQ` label (two-step or no HQ).
    pub hq_label: Option<&'a str>,
    /// Show the keyboard toggle (instruments).
    pub has_keyboard: bool,
    /// Keyboard is open.
    pub keyboard_open: bool,
    /// Current scale index: 0 = 100%, 1 = 125%, 2 = 150%.
    pub scale: u8,
    /// The `?` beside the name, and whether what it opens is open.
    pub tour: Option<bool>,
}

impl<'a> AqHeaderSpec<'a> {
    /// A minimal header (used by panels that adopt only the chrome).
    pub fn new(name: &'a str, category: &'a str, accent: Color) -> AqHeaderSpec<'a> {
        AqHeaderSpec {
            name, category, accent, secondary: accent, deep: false, preset: None, dirty: false, bypassed: false,
            ab: 0, has_hq: false, hq_on: false, hq_label: None, has_keyboard: false, keyboard_open: false, scale: 0, tour: None,
        }
    }
}

/// Clickable regions of the header, in logical px.
#[derive(Clone, Debug, Default)]
pub struct AqHeaderHits {
    pub power: Rect,
    pub preset_prev: Rect,
    pub preset_next: Rect,
    pub preset_menu: Rect,
    pub ab_a: Rect,
    pub ab_b: Rect,
    pub ab_copy: Rect,
    pub hq: Option<Rect>,
    pub keyboard: Option<Rect>,
    /// Scale buttons: three segmented rects on widths ≥ 620, one cycling pill on compact widths.
    pub scales: Vec<Rect>,
    /// The `?` beside the name.
    pub tour: Option<Rect>,
}

fn hover(mouse: Option<(f32, f32)>, r: Rect) -> bool { mouse.is_some_and(|(x, y)| r.contains(x, y)) }

fn draw_power_ring(c: &mut Canvas, r: Rect, bypassed: bool, accent: Color, hovered: bool) {
    let (cx, cy, rad) = (r.cx(), r.cy(), 12.0);
    let tone = if bypassed { Color::rgb(0x747b88) } else { accent };
    if !bypassed {
        c.fill_circle(cx, cy, rad + 3.5, accent.with_alpha(if hovered { 42 } else { 24 }));
    }
    c.fill_circle(cx, cy, rad, Color::rgb(0x161920));
    c.fill_circle(cx, cy - 0.6, rad - 2.0, if hovered { Color::rgb(0x242935) } else { Color::rgb(0x1a1e27) });
    c.stroke_circle(cx, cy, rad, 2.2, tone.with_alpha(if bypassed { 210 } else { 255 }));
    // Classic power glyph: an open ring and a vertical stem.
    c.arc(cx, cy, 5.0, -PI / 2.0 + 0.62, 2.0 * PI - 1.24, 1.7, tone);
    c.line(cx, cy - 6.4, cx, cy - 1.2, 1.7, tone);
    if hovered {
        c.stroke_circle(cx, cy, rad + 2.6, 1.0, tone.with_alpha(130));
    }
}

/// Draws the unified 44 px AQ header and returns its hit regions. AqEditor calls this for every plugin; existing
/// panels can call [`crate::panel::Panel::aq_header`] to adopt it opt-in.
pub fn draw_header(c: &mut Canvas, s: &AqHeaderSpec, mouse: Option<(f32, f32)>) -> AqHeaderHits {
    use std::fmt::Write as _;
    let w = c.size().0;
    let compact = w < 620.0;
    // The header uses the same 20 px side margin as the body grid at every size.
    let pad = MARGIN;
    let cy = HEADER_H * 0.5;
    let pill_h = 26.0;
    let mut hits = AqHeaderHits::default();

    // ---------------------------------------------------------------- right-hand controls (from the right edge in)
    let mut x = w - pad;
    // Scale: three segmented pills where there is room, else one cycling pill.
    let scale_font = Font::new(10).bold();
    if compact {
        let r = Rect::new(x - 46.0, cy - pill_h * 0.5, 46.0, pill_h);
        let hov = hover(mouse, r);
        pill_frame(c, r, false, s.accent, hov, false);
        let label = format!("{}%", SCALES[s.scale.min(2) as usize]);
        c.text_center(scale_font, r, if hov { TEXT } else { TEXT_SECONDARY }, &label);
        hits.scales.push(r);
        x = r.x - 7.0;
    } else {
        let seg_w = 31.0;
        let total = seg_w * 3.0 + 4.0;
        let outer = Rect::new(x - total, cy - pill_h * 0.5, total, pill_h);
        pill_frame(c, outer, false, s.accent, false, false);
        for k in 0..3 {
            let r = Rect::new(outer.x + 2.0 + k as f32 * seg_w, outer.y + 2.5, seg_w, pill_h - 5.0);
            let hov = hover(mouse, r);
            let on = s.scale as usize == k;
            if on {
                c.fill_rrect(r.inset(0.5), 10.0, s.accent.with_alpha(58));
                c.stroke_rrect(r.inset(0.5), 10.0, 1.0, s.accent.with_alpha(170));
            }
            let label = format!("{}%", SCALES[k]);
            c.text_center(scale_font, r, if on { TEXT } else if hov { TEXT } else { TEXT_SECONDARY }, &label);
            hits.scales.push(r);
        }
        x = outer.x - 6.0;
    }
    // HQ / oversampling.
    if s.has_hq {
        // Two-state HQ keeps the short `HQ` pill; a three-or-more-state oversampling parameter shows its current
        // value (`HQ 1×`, `HQ 2×`, `HQ 4×`) so every step is visible, not just "on".
        let label = match s.hq_label {
            Some(v) if !v.is_empty() => format!("HQ {v}"),
            _ => "HQ".to_string(),
        };
        let hq_w = if s.hq_label.is_some() { (c.text_width(scale_font, &label) + 18.0).max(32.0) } else { 32.0 };
        let r = Rect::new(x - hq_w, cy - pill_h * 0.5, hq_w, pill_h);
        let hov = hover(mouse, r);
        pill_frame(c, r, s.hq_on, s.accent, hov, false);
        c.text_center(scale_font, r, if s.hq_on { ink(s.accent) } else if hov { TEXT } else { TEXT_SECONDARY }, &label);
        hits.hq = Some(r);
        x = r.x - 6.0;
    }
    // A → B copy.
    {
        let r = Rect::new(x - 36.0, cy - pill_h * 0.5, 36.0, pill_h);
        let hov = hover(mouse, r);
        pill_frame(c, r, false, s.accent, hov, false);
        c.text_center(Font::new(10).bold(), r, if hov { TEXT } else { TEXT_SECONDARY }, "A→B");
        hits.ab_copy = r;
        x = r.x - 4.0;
    }
    // A / B compare segmented.
    {
        let outer = Rect::new(x - 48.0, cy - pill_h * 0.5, 48.0, pill_h);
        pill_frame(c, outer, false, s.accent, false, false);
        for (k, name) in ["A", "B"].into_iter().enumerate() {
            let r = Rect::new(outer.x + 2.0 + k as f32 * 22.0, outer.y + 2.5, 22.0, pill_h - 5.0);
            let on = s.ab == k as u8;
            let hov = hover(mouse, r);
            if on {
                c.fill_rrect(r.inset(0.5), 10.0, s.accent.with_alpha(72));
                c.stroke_rrect(r.inset(0.5), 10.0, 1.0, s.accent.with_alpha(180));
            }
            c.text_center(Font::new(10).bold(), r, if on { TEXT } else if hov { TEXT } else { TEXT_SECONDARY }, name);
            if k == 0 { hits.ab_a = r; } else { hits.ab_b = r; }
        }
        x = outer.x - 6.0;
    }
    // Keyboard toggle (instruments).
    if s.has_keyboard {
        let r = Rect::new(x - 32.0, cy - pill_h * 0.5, 32.0, pill_h);
        let hov = hover(mouse, r);
        pill_frame(c, r, s.keyboard_open, s.accent, hov, false);
        let tone = if s.keyboard_open { s.accent } else if hov { TEXT } else { TEXT_SECONDARY };
        mini_keyboard(c, r.cx(), r.cy(), tone, s.keyboard_open);
        hits.keyboard = Some(r);
        x = r.x - 6.0;
    }
    let right_start = x;

    // ---------------------------------------------------------------- left: power, name, category
    let pr = Rect::new(pad, cy - 15.0, 30.0, 30.0);
    hits.power = pr;
    draw_power_ring(c, pr, s.bypassed, s.accent, hover(mouse, pr));
    let name_x = pr.right() + 9.0;
    let name_font = if compact { Font::new(16).bold() } else { Font::new(18).bold() };
    let cat_font = Font::new(11);
    let name_w = c.text_width(name_font, s.name);
    let cat_w = c.text_width(cat_font, s.category);
    // The `?` stands close to the name, where nothing else has to move for it if the line below is the longer one.
    if let Some(open) = s.tour {
        let r = Rect::new(name_x + name_w + 5.0, 3.0, 22.0, 22.0);
        let hov = hover(mouse, r);
        if open { c.fill_circle(r.cx(), r.cy(), 8.0, s.accent.with_alpha(70)); }
        c.stroke_circle(r.cx(), r.cy(), 7.5, 1.2, if open { s.accent } else if hov { TEXT } else { TEXT_SECONDARY.with_alpha(150) });
        c.text_center(Font::new(10).bold(), r, if open || hov { TEXT } else { TEXT_SECONDARY }, "?");
        hits.tour = Some(r);
    }
    let left_end = name_x + (name_w + if s.tour.is_some() { 27.0 } else { 0.0 }).max(cat_w);

    // ---------------------------------------------------------------- centred preset menu
    let disp = s.preset.unwrap_or("Default");
    let preset_font = Font::new(12).bold();
    let dirty_w = if s.dirty { c.text_width(preset_font, " *") } else { 0.0 };
    let mut name_w2 = c.text_width(preset_font, disp);
    let avail_l = left_end + 12.0;
    let avail_r = right_start - 10.0;
    let avail = (avail_r - avail_l).max(0.0);
    let desired = (name_w2 + dirty_w + 18.0 + 20.0 + 40.0 + 18.0).clamp(140.0, 300.0);
    let total = desired.min(avail.max(100.0));
    // Centre the preset menu on the window whenever it fits between the name and the right-hand controls; otherwise
    // slide it into the free space (keeping clear of both sides).
    let center = (w * 0.5 - total * 0.5).clamp(avail_l, (avail_r - total).max(avail_l));
    let menu = Rect::new(center, cy - pill_h * 0.5, total, pill_h);
    hits.preset_prev = Rect::new(menu.x, menu.y, 22.0, menu.h);
    hits.preset_next = Rect::new(menu.right() - 22.0, menu.y, 22.0, menu.h);
    hits.preset_menu = Rect::new(menu.x + 22.0, menu.y, (total - 44.0).max(1.0), menu.h);
    let hovered_menu = hover(mouse, hits.preset_menu);
    pill_frame(c, menu, false, s.accent, hovered_menu, true);
    let arrow_on = hover(mouse, hits.preset_prev);
    chevron(c, hits.preset_prev.cx(), cy, -1.0, 7.0, if arrow_on { TEXT } else { TEXT_SECONDARY }, 1.6);
    let arrow_on = hover(mouse, hits.preset_next);
    chevron(c, hits.preset_next.cx(), cy, 1.0, 7.0, if arrow_on { TEXT } else { TEXT_SECONDARY }, 1.6);
    // Name, dirty star and caret in the centre zone.
    let zone = Rect::new(hits.preset_menu.x + 6.0, menu.y, (hits.preset_menu.w - 12.0).max(1.0), menu.h);
    let mut font = preset_font;
    let mut shown = disp.to_string();
    if name_w2 + dirty_w + 20.0 > zone.w {
        font = c.fit_font(font, &shown, (zone.w - dirty_w - 20.0).max(12.0));
        if c.text_width(font, &shown) + dirty_w + 20.0 > zone.w {
            shown = c.shorten(font, &shown, (zone.w - dirty_w - 20.0).max(12.0)).into_owned();
        }
        name_w2 = c.text_width(font, &shown);
    }
    let text_w = name_w2 + dirty_w;
    let start_x = zone.cx() - (text_w + 16.0) * 0.5;
    let line_h = c.line_height(font);
    let text_y = menu.cy() - line_h * 0.5;
    c.text(font, start_x, text_y, TEXT, &shown);
    if s.dirty {
        let mut star = String::new();
        let _ = write!(star, " *");
        c.text(font, start_x + name_w2, text_y, s.accent.shade(0.25), &star);
    }
    caret_down(c, start_x + text_w + 8.0, cy, 5.0, if hovered_menu || s.dirty { TEXT } else { TEXT_SECONDARY });

    // ---------------------------------------------------------------- left labels (over the body gradient)
    c.text(name_font, name_x, 3.0, TEXT, s.name);
    c.text(cat_font, name_x, 25.0, TEXT_SECONDARY.with_alpha(205), s.category);

    // ---------------------------------------------------------------- header rule and family accent
    // One continuous, subtle hairline across the content width at the header bottom (accent-tinted over the white
    // specular rule). No partial underline: it must not read as a progress bar.
    c.line(0.0, HEADER_H - 0.5, w, HEADER_H - 0.5, 1.0, Color::rgb(0xffffff).with_alpha(16));
    c.line(MARGIN, HEADER_H - 0.5, w - MARGIN, HEADER_H - 0.5, 1.0, s.accent.with_alpha(64));

    hits
}

fn pill_frame(c: &mut Canvas, r: Rect, on: bool, accent: Color, hovered: bool, glass: bool) {
    let rad = r.h * 0.5;
    let bg = if on { accent.with_alpha(58) } else if hovered { Color::rgb(0x232833) } else { GLASS_TOP };
    let edge = if on { accent.with_alpha(190) } else if hovered { accent.with_alpha(110) } else if glass { GLASS_EDGE } else { GLASS_EDGE };
    c.fill_rrect(r, rad, bg);
    c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, edge);
}

// ---------------------------------------------------------------------------------------------------------------
// Widgets

/// Modern anodised rotary dial: glowing value arc (from `rest`, where the setting does nothing), matte cap, hairline rim, label above
/// and formatted value below. `width` is the width available for the label/value text. `bypassed` dims the active arc
/// to 35% while leaving the labels fully readable. `dimmed` is the conditional-control look: the whole control
/// (label, value, arc, cap, notch) is attenuated to [`CONTROL_DIM`] but stays fully operable.
#[allow(clippy::too_many_arguments)]
pub fn draw_knob(
    c: &mut Canvas,
    cx: f32,
    cy: f32,
    r: f32,
    norm: f32,
    label: &str,
    value: &str,
    rest: f32,
    accent: Color,
    bypassed: bool,
    hovered: bool,
    pressed: bool,
    width: f32,
    dimmed: bool,
) {
    let norm = norm.clamp(0.0, 1.0);
    let arc_r = r + 3.0;
    let start = 0.75 * PI;
    let total = 1.5 * PI;
    let hot = hovered || pressed;
    let fade = if dimmed { if hot { 0.62 } else { CONTROL_DIM } } else { 1.0 };
    let soft = |c: Color| c.with_alpha((f32::from(c.a) * fade).round().clamp(0.0, 255.0) as u8);
    // Recessed outer track.
    c.arc(cx, cy, arc_r, start, total, 3.0, soft(KNOB_TRACK));
    // Active arc.
    let (a0, sweep) = (start + total * rest, (norm - rest) * total);
    if sweep.abs() > 0.01 {
        let glow_alpha = ((if pressed { 75.0 } else { 42.0 }) * if bypassed { BYPASS_DIM } else { 1.0 }) as u8;
        let core = if bypassed {
            dim(if hot { accent.shade(0.12) } else { accent }, true)
        } else if hot {
            accent.shade(0.12)
        } else {
            accent
        };
        c.arc(cx, cy, arc_r, a0, sweep, 6.0, soft(accent.with_alpha(glow_alpha)));
        c.arc(cx, cy, arc_r, a0, sweep, 2.8, soft(core));
    }
    // Matte anodized cap.
    let cap_r = r - 2.0;
    let cap_base = if dimmed { Color::rgb(0x1b1e26).mix(BODY_BOTTOM, 0.35) } else { Color::rgb(0x1b1e26) };
    c.fill_circle(cx, cy + 1.8, cap_r + 0.5, soft(Color::rgb(0x000000).with_alpha(135)));
    c.fill_circle(cx, cy, cap_r, cap_base);
    let face = if pressed {
        Color::rgb(0x282d39)
    } else if hovered {
        Color::rgb(0x343a49)
    } else {
        Color::rgb(0x2b303c)
    };
    let face = if dimmed { face.mix(BODY_BOTTOM, if hot { 0.2 } else { 0.38 }) } else { face };
    c.fill_circle(cx, cy - 0.5, cap_r - 1.5, face);
    c.fill_circle(cx, cy - cap_r * 0.18, cap_r * 0.72, soft(Color::rgb(0xffffff).with_alpha(if hot { 14 } else { 9 })));
    c.arc(cx, cy, cap_r - 1.2, 1.15 * PI, 0.70 * PI, 1.1, soft(Color::rgb(0xffffff).with_alpha(if hot { 65 } else { 36 })));
    c.stroke_circle(cx, cy, cap_r - 0.5, 1.0, soft(Color::rgb(0xffffff).with_alpha(if hot { 55 } else { 22 })));
    // Crisp indicator notch.
    let angle = start + norm * total;
    let (dx, dy) = (angle.cos(), angle.sin());
    let notch = if bypassed {
        dim(accent.shade(0.28), true).mix(TEXT_SECONDARY, 0.2)
    } else if hot {
        Color::rgb(0xffffff)
    } else {
        accent.shade(0.28)
    };
    c.line(cx + dx * cap_r * 0.36, cy + dy * cap_r * 0.36, cx + dx * cap_r * 0.78, cy + dy * cap_r * 0.78, 2.0, soft(notch));
    // Labels (never dimmed in bypass; attenuated by a conditional-control dim rule).
    c.text_center(Font::new(11), Rect::new(cx - width * 0.5, cy - r - 23.0, width, 14.0), soft(if hot { TEXT } else { TEXT_SECONDARY }), label);
    c.text_center(Font::new(12).bold(), Rect::new(cx - width * 0.5, cy + r + 7.0, width, 15.0), soft(TEXT), value);
}

/// Height a knob cell needs for radius `r`: label + dial + value.
pub fn knob_cell_height(r: f32) -> f32 { 2.0 * r + 46.0 }

/// The parts of a pill with one of `names` in each, as wide as its words ask for.
pub fn choice_parts(c: &mut Canvas, r: Rect, names: &[&str]) -> Vec<Rect> {
    let old = c.rescale(1.0);
    let need: Vec<f32> = names.iter().map(|n| (c.text_width(Font::new(11).bold(), n) + 12.0).max(24.0)).collect();
    c.unscale(old);
    let (all, widest) = (need.iter().sum::<f32>(), need.iter().fold(0.0f32, |a, w| a.max(*w)));
    let even = r.w / names.len().max(1) as f32;
    let mut x = r.x;
    need.iter()
        .map(|w| {
            // Alike where the longest word fits in an equal part.
            let w = if widest <= even { even } else { w * r.w / all };
            x += w;
            Rect::new(x - w, r.y, w, r.h)
        })
        .collect()
}

/// Sleek segmented capsule control (`names.len()` segments). `hovered` is the hovered segment index.
#[allow(clippy::too_many_arguments)]
pub fn draw_choice(c: &mut Canvas, r: Rect, names: &[&str], selected: usize, accent: Color, hovered: Option<usize>, _bypassed: bool, dimmed: bool) {
    if names.is_empty() { return; }
    let rad = r.h * 0.5;
    c.fill_rrect(r, rad, if dimmed { Color::rgb(0x0d0f14).mix(GLASS_BOTTOM, 0.4) } else { GLASS_BOTTOM });
    c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, if dimmed { GLASS_EDGE.with_alpha(95) } else { GLASS_EDGE });
    for (k, (name, part)) in names.iter().zip(choice_parts(c, r, names)).enumerate() {
        let active = k == selected;
        if active {
            let pill = part.inset(2.5);
            if dimmed {
                c.fill_rect_gradient(pill, accent.with_alpha(if hovered == Some(k) { 52 } else { 34 }), accent.shade(-0.10).with_alpha(if hovered == Some(k) { 44 } else { 28 }), pill.h * 0.5);
                c.stroke_rrect(pill.inset(0.5), (pill.h * 0.5 - 0.5).max(1.0), 1.0, accent.with_alpha(78));
            } else {
                c.fill_rect_gradient(pill, accent.shade(0.1), accent.shade(-0.08), pill.h * 0.5);
                c.stroke_rrect(pill.inset(0.5), (pill.h * 0.5 - 0.5).max(1.0), 1.0, Color::rgb(0xffffff).with_alpha(55));
            }
        }
        let color = if dimmed {
            if active { accent.with_alpha(if hovered == Some(k) { 190 } else { 150 }) }
            else if hovered == Some(k) { TEXT.with_alpha(165) }
            else { TEXT_SECONDARY.with_alpha(105) }
        } else if active {
            ink(accent)
        } else if hovered == Some(k) {
            TEXT
        } else {
            TEXT_SECONDARY
        };
        c.text_center(if active { Font::new(11).bold() } else { Font::new(11) }, part, color, name);
    }
}

/// Capsule toggle with a glowing status dot when on.
pub fn draw_switch(c: &mut Canvas, r: Rect, on: bool, name: &str, accent: Color, hovered: bool, _bypassed: bool, dimmed: bool) {
    let rad = r.h * 0.5;
    let bg = if on { accent.with_alpha(if dimmed { 26 } else { 48 }) } else if hovered { Color::rgb(0x232833) } else { GLASS_BOTTOM };
    let edge = if on { accent.with_alpha(if dimmed { 85 } else { 190 }) } else if dimmed { GLASS_EDGE.with_alpha(95) } else { GLASS_EDGE };
    c.fill_rrect(r, rad, bg);
    c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, edge);
    let dot_x = r.x + 12.0;
    if on { c.fill_circle(dot_x, r.cy(), 5.5, accent.with_alpha(if dimmed { 22 } else { 65 })); }
    c.fill_circle(dot_x, r.cy(), 3.2, if on { accent.with_alpha(if dimmed { 110 } else { 255 }) } else { TEXT_SECONDARY.with_alpha(if dimmed { 70 } else { 120 }) });
    let ink = if dimmed {
        if on { TEXT.with_alpha(if hovered { 165 } else { 125 }) } else { TEXT_SECONDARY.with_alpha(if hovered { 150 } else { 105 }) }
    } else if on || hovered {
        TEXT
    } else {
        TEXT_SECONDARY
    };
    c.text_center(if on { Font::new(11).bold() } else { Font::new(11) }, Rect::new(r.x + 17.0, r.y, (r.w - 22.0).max(1.0), r.h), ink, name);
}

/// A compact menu button for choices with more than four options: current value + caret.
pub fn draw_menu_button(c: &mut Canvas, r: Rect, value: &str, accent: Color, hovered: bool, dimmed: bool) {
    let rad = r.h * 0.5;
    c.fill_rrect(r, rad, if hovered { Color::rgb(0x232833) } else { GLASS_BOTTOM });
    c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, if dimmed { GLASS_EDGE.with_alpha(95) } else if hovered { accent.with_alpha(140) } else { GLASS_EDGE });
    let ink = if dimmed { TEXT.with_alpha(if hovered { 160 } else { 115 }) } else { TEXT };
    c.text_center(Font::new(11).bold(), Rect::new(r.x + 10.0, r.y, (r.w - 30.0).max(1.0), r.h), ink, value);
    caret_down(c, r.right() - 13.0, r.cy(), 5.0, if dimmed { TEXT_SECONDARY.with_alpha(if hovered { 150 } else { 105 }) } else if hovered { accent } else { TEXT_SECONDARY });
}

/// A number as a low bar: it fills from the left, or from the middle for a number that goes both ways.
#[allow(clippy::too_many_arguments)]
pub fn draw_slider(c: &mut Canvas, r: Rect, norm: f32, bipolar: bool, value: &str, accent: Color, active: bool, bypassed: bool, dimmed: bool) {
    let rad = r.h * 0.5;
    c.fill_rrect(r, rad, if active { Color::rgb(0x232833) } else { GLASS_BOTTOM });
    let x = r.x + r.w * norm.clamp(0.0, 1.0);
    let from = if bipolar { r.cx() } else { r.x };
    let fill = dim(accent, bypassed || dimmed);
    c.push_clip(Rect::new(from.min(x), r.y, (x - from).abs(), r.h));
    c.fill_rrect(r.inset(1.0), rad - 1.0, fill.with_alpha(if active { 105 } else { 78 }));
    c.pop_clip();
    if (x - from).abs() > 0.5 || bipolar {
        // The mark stays above and below the number.
        let x = x.clamp(r.x + rad, r.right() - rad) - 1.0;
        c.fill_rect(Rect::new(x, r.y + 2.0, 2.0, 5.0), fill);
        c.fill_rect(Rect::new(x, r.bottom() - 7.0, 2.0, 5.0), fill);
    }
    c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, if dimmed { GLASS_EDGE.with_alpha(95) } else if active { accent.with_alpha(140) } else { GLASS_EDGE });
    c.text_center(Font::new(11).bold(), r, if dimmed { TEXT.with_alpha(115) } else { TEXT }, value);
}

/// A floating readout pill inside a visualiser card (`GR`, `LUFS`, `TP`, `Hz`, …).
pub fn draw_badge(c: &mut Canvas, r: Rect, label: &str, value: &str, tone: Color) {
    c.fill_rrect(r, r.h * 0.5, Color::rgb(0x151922).with_alpha(235));
    c.stroke_rrect(r.inset(0.5), (r.h * 0.5 - 0.5).max(1.0), 1.0, tone.with_alpha(105));
    let lbl = Font::new(11);
    let val = Font::new(12).bold();
    let lw = if label.is_empty() { 0.0 } else { c.text_width(lbl, label) + 5.0 };
    let vw = c.text_width(val, value);
    let start = r.cx() - (lw + vw) * 0.5;
    if !label.is_empty() {
        c.text_mid(lbl, start, r.cy(), TEXT_SECONDARY.with_alpha(210), label);
    }
    c.text_mid(val, start + lw, r.cy(), tone, value);
}

/// Width of a readout badge for `label` + `value` at the standard fonts.
pub fn badge_width(c: &mut Canvas, label: &str, value: &str) -> f32 {
    let lbl = Font::new(11);
    let val = Font::new(12).bold();
    let lw = if label.is_empty() { 0.0 } else { c.text_width(lbl, label) + 5.0 };
    lw + c.text_width(val, value) + 18.0
}

/// A tab pill (instruments' Edit / Mod / FX and any tabbed FX).
pub fn draw_tab(c: &mut Canvas, r: Rect, label: &str, active: bool, accent: Color, hovered: bool) {
    let rad = r.h * 0.5;
    if active {
        c.fill_rrect(r, rad, accent.with_alpha(46));
        c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, accent.with_alpha(165));
    } else if hovered {
        c.fill_rrect(r, rad, Color::rgb(0x232833));
    }
    let color = if active { TEXT } else if hovered { TEXT } else { TEXT_SECONDARY };
    c.text_center(if active { Font::new(12).bold() } else { Font::new(12) }, r, color, label);
}

/// A diagnostic pill (`Delta`, `Listen`, `Solo`, `Mute`): amber/coral outline when off, filled when on. `detail` is an
/// optional current value for multi-state diagnostics (drawn after the label).
pub fn draw_diagnostic(c: &mut Canvas, r: Rect, label: &str, detail: Option<&str>, on: bool, tone: Color, hovered: bool) {
    let rad = r.h * 0.5;
    if on {
        c.fill_rrect(r, rad, tone.with_alpha(230));
        c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, Color::rgb(0xffffff).with_alpha(60));
    } else {
        c.fill_rrect(r, rad, tone.with_alpha(if hovered { 34 } else { 16 }));
        c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, tone.with_alpha(if hovered { 210 } else { 150 }));
    }
    let fg = if on { ink(tone) } else { tone };
    if on {
        c.fill_circle(r.x + 11.0, r.cy(), 3.0, fg.with_alpha(220));
    }
    let text = match detail {
        Some(d) if !d.is_empty() => format!("{label} · {d}"),
        _ => label.to_string(),
    };
    c.text_center(Font::new(10).bold(), Rect::new(r.x + if on { 16.0 } else { 6.0 }, r.y, (r.w - if on { 22.0 } else { 12.0 }).max(1.0), r.h), fg, &text);
}

// ---------------------------------------------------------------------------------------------------------------
// Keyboard

/// A key's rectangle and whether it is black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AqKeyRect {
    pub note: u8,
    pub r: Rect,
    pub black: bool,
}

/// Whether `note` is a black key.
pub fn is_black(note: u8) -> bool { matches!(note % 12, 1 | 3 | 6 | 8 | 10) }

/// The key rectangles of `range` inside `area`: whites first, then blacks (draw blacks after whites; hit-test blacks
/// first so they win where they overlap).
pub fn key_rects(area: Rect, (lo, hi): (u8, u8)) -> Vec<AqKeyRect> {
    let lo = lo.min(127);
    let hi = hi.min(127);
    let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    let whites: Vec<u8> = (lo..=hi).filter(|n| !is_black(*n)).collect();
    if whites.is_empty() || area.w <= 0.0 || area.h <= 0.0 { return Vec::new(); }
    let each = area.w / whites.len() as f32;
    let mut out = Vec::with_capacity(whites.len() + 16);
    for (i, &note) in whites.iter().enumerate() {
        out.push(AqKeyRect { note, r: Rect::new(area.x + i as f32 * each + 0.8, area.y, (each - 1.6).max(0.5), area.h), black: false });
    }
    let bw = each * 0.58;
    for note in lo..=hi {
        if !is_black(note) { continue; }
        let before = whites.iter().filter(|w| **w < note).count();
        if before == 0 || before >= whites.len() { continue; }
        let boundary = area.x + before as f32 * each;
        out.push(AqKeyRect { note, r: Rect::new(boundary - bw * 0.5, area.y, bw, area.h * 0.62), black: true });
    }
    out
}

/// The note under (`x`, `y`) in a keyboard drawn in `area`, with a velocity from the front of the key.
pub fn key_at(area: Rect, range: (u8, u8), x: f32, y: f32) -> Option<(u8, f32)> {
    if !area.contains(x, y) { return None; }
    let rects = key_rects(area, range);
    let black = rects.iter().rev().find(|k| k.black && k.r.contains(x, y));
    let white = rects.iter().rev().find(|k| !k.black && k.r.contains(x, y));
    let key = black.or(white)?;
    let velocity = (0.35 + 0.65 * ((y - key.r.y) / key.r.h).clamp(0.0, 1.0)).clamp(0.0, 1.0);
    Some((key.note, velocity))
}

/// Draw a minimal keyboard in `area`; `active(note)` returns the play velocity (0..1) of a held note, or `None`.
/// Returns the key rectangles for hit testing (blacks after whites; hit-test in reverse).
pub fn draw_keyboard(
    c: &mut Canvas,
    area: Rect,
    range: (u8, u8),
    accent: Color,
    secondary: Color,
    active: &dyn Fn(u8) -> Option<f32>,
) -> Vec<AqKeyRect> {
    let rects = key_rects(area, range);
    c.fill_rrect(area.outset(3.0), 6.0, Color::rgb(0x0b0d11));
    c.stroke_rrect(area.outset(2.5), 6.0, 1.0, GLASS_EDGE);
    for black in [false, true] {
        for key in rects.iter().filter(|k| k.black == black) {
            let vel = active(key.note);
            if black {
                let base_top = Color::rgb(0x2c303a);
                let base_bottom = Color::rgb(0x15171c);
                c.fill_rrect(Rect::new(key.r.x - 1.0, key.r.y - 1.0, key.r.w + 2.0, key.r.h + 2.0), 3.0, Color::rgb(0x08090c));
                let (top, bottom) = match vel {
                    Some(v) => (accent.mix(ICE, 0.10 + 0.22 * (1.0 - v)), accent.shade(-0.10)),
                    None => (base_top, base_bottom),
                };
                c.fill_rect_gradient(key.r, top, bottom, 3.0);
                c.stroke_rrect(key.r.inset(0.5), 2.5, 0.8, Color::rgb(0xffffff).with_alpha(16));
                if let Some(v) = vel {
                    let vh = 2.0 + 5.0 * v.clamp(0.0, 1.0);
                    c.fill_rrect(Rect::new(key.r.x + 2.0, key.r.bottom() - vh - 1.0, key.r.w - 4.0, vh), 1.5, secondary.with_alpha(230));
                }
            } else {
                let base_top = Color::rgb(0xf0f1f4);
                let base_bottom = Color::rgb(0xdcdfe5);
                let (top, bottom) = match vel {
                    Some(v) => (accent.mix(ICE, 0.20 + 0.35 * (1.0 - v)), accent.mix(ICE, 0.06 * (1.0 - v)).shade(-0.12)),
                    None => (base_top, base_bottom),
                };
                c.fill_rect_gradient(key.r, top, bottom, 3.0);
                c.stroke_rrect(key.r.inset(0.5), 2.5, 0.8, Color::rgb(0x000000).with_alpha(50));
                if let Some(v) = vel {
                    let vh = 3.0 + 7.0 * v.clamp(0.0, 1.0);
                    c.fill_rrect(Rect::new(key.r.x + 2.0, key.r.bottom() - vh - 1.5, key.r.w - 4.0, vh), 2.0, secondary.with_alpha(215));
                }
            }
        }
    }
    rects
}

// ---------------------------------------------------------------------------------------------------------------
// Visualisers — every one draws only what the telemetry (or parameters) says; no idle animation.

/// Stereo output meter with input ghosts, dB scale, clip indication and a reduction bar.
#[allow(clippy::too_many_arguments)]
pub fn draw_meter(c: &mut Canvas, plot: Rect, accent: Color, secondary: Color, bypassed: bool, in_peaks: (f32, f32), out_peaks: (f32, f32), gr_db: f32) {
    if plot.w < 40.0 || plot.h < 30.0 { return; }
    if plot.w >= plot.h * 1.9 {
        draw_meter_wide(c, plot, accent, secondary, bypassed, in_peaks, out_peaks, gr_db);
        return;
    }
    let y_of = |db: f32| plot.y + plot.h * (1.0 - level_norm(db));
    let dimf = if bypassed { BYPASS_DIM } else { 1.0 };
    // Scale and horizontal guides.
    for d in [-48.0f32, -36.0, -24.0, -12.0, -6.0, 0.0] {
        let y = y_of(d).round();
        c.line(plot.x + 32.0, y, plot.right() - 34.0, y, 1.0, Color::rgb(0xffffff).with_alpha(11));
        c.text_right(Font::new(10), plot.x + 28.0, y - 6.0, TEXT_AXIS, &format!("{d:.0}"));
    }
    let bar_w = 26.0;
    let gap = 12.0;
    let total = bar_w * 2.0 + gap + 18.0;
    let x0 = plot.cx() - total * 0.5 + 18.0;
    let top = plot.y + 8.0;
    let bottom = plot.bottom() - 8.0;
    let chan = |x: f32, peak: f32, ghost: f32, tone: Color, label: &str, c: &mut Canvas| {
        // Input ghost (thin bar on the left of the main bar).
        let gr = Rect::new(x - 8.0, top, 4.0, bottom - top);
        c.fill_rrect(gr, 2.0, Color::rgb(0x12151c));
        let gh = level_norm(dbfs(ghost)) * (gr.h - 2.0);
        if gh > 0.5 {
            c.fill_rrect(Rect::new(gr.x, gr.bottom() - gh, gr.w, gh), 2.0, tone.with_alpha((110.0 * dimf) as u8));
        }
        // Output bar.
        let r = Rect::new(x, top, bar_w, bottom - top);
        c.fill_rrect(r, 5.0, Color::rgb(0x141821));
        c.stroke_rrect(r.inset(0.5), 4.5, 1.0, GLASS_EDGE.with_alpha(170));
        let db = dbfs(peak);
        let fill_h = level_norm(db) * (r.h - 4.0);
        if fill_h > 0.8 {
            let clipping = peak >= 0.999;
            let tone = if clipping { CORAL } else { tone };
            let seg = Rect::new(r.x + 2.0, r.bottom() - 2.0 - fill_h, r.w - 4.0, fill_h);
            c.fill_rect_gradient(seg, tone.shade(0.22).with_alpha((255.0 * dimf) as u8), tone.with_alpha((235.0 * dimf) as u8), 3.0);
            c.fill_rect(Rect::new(seg.x, seg.y, seg.w, 2.0), ICE.with_alpha((205.0 * dimf) as u8));
        }
        c.text_center(Font::new(10).bold(), Rect::new(x - 8.0, r.bottom() + 4.0, bar_w + 16.0, 13.0), TEXT_SECONDARY, label);
    };
    chan(x0, out_peaks.0, in_peaks.0, accent, "L", c);
    chan(x0 + bar_w + gap, out_peaks.1, in_peaks.1, secondary, "R", c);
    // Gain reduction bar at the right.
    let gr_x = x0 + 2.0 * bar_w + gap + 22.0;
    let gr = Rect::new(gr_x, top, 8.0, bottom - top);
    c.fill_rrect(gr, 4.0, Color::rgb(0x141821));
    c.stroke_rrect(gr.inset(0.5), 3.5, 1.0, GLASS_EDGE.with_alpha(170));
    let amount = (gr_db.clamp(0.0, 24.0) / 24.0) * (gr.h - 4.0);
    if amount > 0.8 {
        c.fill_rect_gradient(Rect::new(gr.x + 2.0, gr.y + 2.0, gr.w - 4.0, amount), CORAL.with_alpha((255.0 * dimf) as u8), CORAL.shade(-0.15).with_alpha((220.0 * dimf) as u8), 2.0);
    }
    c.text_center(Font::new(10).bold(), Rect::new(gr_x - 10.0, gr.bottom() + 4.0, 28.0, 13.0), TEXT_SECONDARY, "GR");
}

/// Wide, short meter cards (compact / standard FX): two horizontal bars with a dB scale, input markers and a GR bar.
#[allow(clippy::too_many_arguments)]
fn draw_meter_wide(c: &mut Canvas, plot: Rect, accent: Color, secondary: Color, bypassed: bool, in_peaks: (f32, f32), out_peaks: (f32, f32), gr_db: f32) {
    let dimf = if bypassed { BYPASS_DIM } else { 1.0 };
    let label_w = 18.0;
    let gr_w = 58.0;
    let x0 = plot.x + label_w;
    let x1 = (plot.right() - gr_w - 6.0).max(x0 + 30.0);
    let bottom = 12.0;
    let rows_h = (plot.h - bottom - 4.0).max(12.0);
    let gap = 5.0;
    let row_h = ((rows_h - gap) * 0.5).max(6.0);
    let y_l = plot.y + 2.0;
    let y_r = y_l + row_h + gap;
    // dB grid lines across both rows.
    let marks: &[f32] = if x1 - x0 > 380.0 { &[-48.0, -36.0, -24.0, -12.0, -6.0, 0.0] } else { &[-48.0, -24.0, -12.0, 0.0] };
    for d in marks {
        let x = (x0 + level_norm(*d) * (x1 - x0)).round();
        c.line(x, y_l - 1.0, x, y_r + row_h + 1.0, 1.0, Color::rgb(0xffffff).with_alpha(if *d == 0.0 { 28 } else { 10 }));
    }
    for (peak, ghost, tone, label, y) in [(out_peaks.0, in_peaks.0, accent, "L", y_l), (out_peaks.1, in_peaks.1, secondary, "R", y_r)] {
        let track = Rect::new(x0, y, x1 - x0, row_h);
        let rad = (row_h * 0.5).min(7.0);
        c.fill_rrect(track, rad, Color::rgb(0x141821));
        c.stroke_rrect(track.inset(0.5), (rad - 0.5).max(1.0), 1.0, GLASS_EDGE.with_alpha(160));
        let clip = peak >= 0.999;
        let tone = if clip { CORAL } else { tone };
        let fill_w = level_norm(dbfs(peak)) * (track.w - 3.0);
        if fill_w > 1.0 {
            let seg = Rect::new(track.x + 1.5, track.y + 1.5, fill_w, (track.h - 3.0).max(2.0));
            c.fill_rrect(seg, (seg.h * 0.5).max(1.0), tone.with_alpha((215.0 * dimf) as u8));
            c.fill_rrect(Rect::new(seg.right() - 2.6, seg.y, 2.6, seg.h), 1.0, ICE.with_alpha((225.0 * dimf) as u8));
        }
        let gx = (track.x + 1.5 + level_norm(dbfs(ghost)) * (track.w - 3.0)).round();
        c.line(gx, track.y - 1.0, gx, track.bottom() + 1.0, 1.4, ICE.with_alpha((130.0 * dimf) as u8));
        let lh = c.line_height(Font::new(10).bold());
        c.text_right(Font::new(10).bold(), plot.x + label_w - 6.0, (y + (row_h - lh) * 0.5).round(), TEXT_SECONDARY, label);
    }
    // Scale labels along the bottom.
    for d in marks {
        let x = x0 + level_norm(*d) * (x1 - x0);
        c.text_center(Font::new(10), Rect::new(x - 16.0, plot.bottom() - 13.0, 32.0, 13.0), TEXT_AXIS, &format!("{d:.0}"));
    }
    // Gain reduction at the right.
    let gx0 = x1 + 10.0;
    let gr_track = Rect::new(gx0, y_l + (rows_h - 6.0) * 0.5, (plot.right() - 6.0 - gx0).max(10.0), 6.0);
    c.fill_rrect(gr_track, 3.0, Color::rgb(0x141821));
    let gr_fill = (gr_db.clamp(0.0, 24.0) / 24.0) * (gr_track.w - 2.0);
    if gr_fill > 0.6 {
        c.fill_rrect(Rect::new(gr_track.x + 1.0, gr_track.y + 1.0, gr_fill, gr_track.h - 2.0), 2.0, CORAL.with_alpha((235.0 * dimf) as u8));
    }
    c.text_center(Font::new(10).bold(), Rect::new(gr_track.x, gr_track.bottom() + 4.0, gr_track.w, 13.0), TEXT_SECONDARY, "GR");
}

/// Oscilloscope from the telemetry's ring of real samples (L accent, R secondary).
pub fn draw_scope(c: &mut Canvas, plot: Rect, accent: Color, secondary: Color, bypassed: bool, samples: &[(f32, f32)]) {
    if plot.w < 20.0 || plot.h < 16.0 { return; }
    let dimf = if bypassed { BYPASS_DIM } else { 1.0 };
    let mid = plot.cy();
    let amp = plot.h * 0.42;
    for (frac, alpha) in [(0.0f32, 26u8), (-0.5, 11), (0.5, 11), (-1.0, 8), (1.0, 8)] {
        let y = (mid - frac * amp).round();
        c.line(plot.x + 2.0, y, plot.right() - 2.0, y, 1.0, Color::rgb(0xffffff).with_alpha(alpha));
    }
    let n = samples.len();
    if n < 2 {
        c.line(plot.x + 2.0, mid, plot.right() - 2.0, mid, 1.4, dim(accent, bypassed));
        return;
    }
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    for (i, (l, r)) in samples.iter().enumerate() {
        let x = plot.x + plot.w * i as f32 / (n - 1) as f32;
        let l = if l.is_finite() { l.clamp(-1.2, 1.2) } else { 0.0 };
        let r = if r.is_finite() { r.clamp(-1.2, 1.2) } else { 0.0 };
        left.push((x, mid - l * amp));
        right.push((x, mid - r * amp));
    }
    c.polyline(&right, 1.4, secondary.with_alpha((200.0 * dimf) as u8));
    c.polyline(&left, 1.8, accent.with_alpha((238.0 * dimf) as u8));
    // Channel legend (labels never dimmed). 10 px bold on whole logical pixels keeps the L/R strokes solid enough to
    // stay clearly above the contrast floor; colour still identifies the channel.
    let legend_x = (plot.right() - 6.0).round();
    let legend_y = (plot.y + 2.0).round();
    c.text_right(Font::new(10).bold(), legend_x, legend_y, accent, "L");
    c.text_right(Font::new(10).bold(), legend_x, legend_y + 13.0, secondary, "R");
}

/// Log-spaced spectrum bars from the telemetry's normalised bins.
pub fn draw_spectrum(c: &mut Canvas, plot: Rect, accent: Color, secondary: Color, bypassed: bool, bins: &[f32]) {
    if plot.w < 30.0 || plot.h < 20.0 || bins.is_empty() { return; }
    let dimf = if bypassed { BYPASS_DIM } else { 1.0 };
    let base = plot.bottom() - 14.0;
    let top = plot.y + 6.0;
    let usable = (base - top).max(4.0);
    for (d, alpha) in [(0.25f32, 9u8), (0.5, 9), (0.75, 9)] {
        let y = (base - d * usable).round();
        c.line(plot.x + 2.0, y, plot.right() - 2.0, y, 1.0, Color::rgb(0xffffff).with_alpha(alpha));
    }
    let bars = ((plot.w / 9.0) as usize).clamp(12, 56);
    let bw = plot.w / bars as f32;
    for i in 0..bars {
        // Log-ish grouping: low bars get single bins, high bars average a run of bins.
        let t0 = (i as f32 / bars as f32).powf(1.6);
        let t1 = ((i + 1) as f32 / bars as f32).powf(1.6);
        let b0 = ((t0 * bins.len() as f32).floor() as usize).min(bins.len() - 1);
        let b1 = ((t1 * bins.len() as f32).ceil() as usize).clamp(b0 + 1, bins.len());
        let mut v = 0.0f32;
        for b in &bins[b0..b1] { if b.is_finite() { v = v.max(*b); } }
        let v = (v.clamp(0.0, 1.0)).powf(0.62) * usable;
        if v > 0.6 {
            let x = plot.x + i as f32 * bw + bw * 0.18;
            let w = (bw * 0.64).max(1.5);
            let tone = if i as f32 / bars as f32 > 0.72 { secondary } else { accent };
            c.fill_rect_gradient(Rect::new(x, base - v, w, v), tone.shade(0.28).with_alpha((235.0 * dimf) as u8), tone.with_alpha((120.0 * dimf) as u8), 1.5);
        }
    }
    c.line(plot.x + 2.0, base.round(), plot.right() - 2.0, base.round(), 1.0, Color::rgb(0xffffff).with_alpha(26));
    // Frequency landmarks (labels readable in bypass).
    let f = Font::new(10);
    for (t, label) in [(0.0f32, "20"), (0.30, "100"), (0.60, "1k"), (0.82, "10k")] {
        let x = plot.x + 4.0 + t * (plot.w - 34.0);
        c.text(f, x, base + 3.0, TEXT_AXIS, label);
    }
}

/// Scrolling dynamics trace: input level (dBFS) as a secondary area and gain reduction (0–24 dB) as an accent line.
#[allow(clippy::too_many_arguments)]
pub fn draw_trace(c: &mut Canvas, plot: Rect, accent: Color, secondary: Color, bypassed: bool, trace: &[(f32, f32)], threshold_db: Option<f32>) {
    if plot.w < 20.0 || plot.h < 20.0 || trace.is_empty() { return; }
    let dimf = if bypassed { BYPASS_DIM } else { 1.0 };
    let y_of = |db: f32| plot.y + plot.h * (1.0 - level_norm(db));
    for d in [-48.0f32, -36.0, -24.0, -12.0, 0.0] {
        let y = y_of(d).round();
        c.line(plot.x + 30.0, y, plot.right() - 2.0, y, 1.0, Color::rgb(0xffffff).with_alpha(10));
        c.text_right(Font::new(10), plot.x + 27.0, y - 6.0, TEXT_AXIS, &format!("{d:.0}"));
    }
    if let Some(th) = threshold_db {
        let y = y_of(th).round();
        c.line(plot.x + 30.0, y, plot.right() - 2.0, y, 1.0, Color::rgb(0xffffff).with_alpha(90));
        c.text_right(Font::new(10).bold(), plot.right() - 4.0, y - 12.0, TEXT_SECONDARY, "THRESHOLD");
    }
    let x0 = plot.x + 32.0;
    let w = (plot.w - 36.0).max(4.0);
    let n = trace.len();
    let mut lvl: Vec<(f32, f32)> = Vec::with_capacity(n + 2);
    let mut red: Vec<(f32, f32)> = Vec::with_capacity(n + 2);
    lvl.push((x0, plot.bottom()));
    for (i, (level, reduction)) in trace.iter().enumerate() {
        let x = x0 + w * i as f32 / (n - 1).max(1) as f32;
        let level = if level.is_finite() { level.clamp(-60.0, 0.0) } else { -120.0 };
        let reduction = if reduction.is_finite() { reduction.clamp(0.0, 24.0) } else { 0.0 };
        lvl.push((x, y_of(level)));
        red.push((x, plot.y + (reduction / 24.0) * (plot.h * 0.72)));
    }
    lvl.push((x0 + w, plot.bottom()));
    if lvl.len() > 3 {
        c.fill_polygon(&lvl, secondary.with_alpha((44.0 * dimf) as u8));
        let line = &lvl[1..lvl.len() - 1];
        c.polyline(line, 1.1, secondary.with_alpha((165.0 * dimf) as u8));
    }
    if red.len() >= 2 {
        c.polyline(&red, 2.0, dim(accent, bypassed));
    }
    let _ = dimf;
}

/// EQ response curve (frequency in Hz, dB) with an optional live spectrum behind it. `curve` is sampled at log-spaced
/// frequencies 20 Hz..20 kHz; the plot covers ±18 dB.
#[allow(clippy::too_many_arguments)]
pub fn draw_eq_curve(c: &mut Canvas, plot: Rect, accent: Color, secondary: Color, bypassed: bool, curve: &[(f32, f32)], spectrum: Option<&[f32]>) {
    if plot.w < 40.0 || plot.h < 30.0 { return; }
    let dimf = if bypassed { BYPASS_DIM } else { 1.0 };
    let f_min = 20.0f32;
    let f_max = 20_000.0f32;
    let x_of = |hz: f32| plot.x + 30.0 + ((hz.max(f_min).ln() - f_min.ln()) / (f_max.ln() - f_min.ln())) * (plot.w - 36.0);
    let y_of = |db: f32| plot.cy() - (db.clamp(-18.0, 18.0) / 18.0) * (plot.h * 0.44);
    // Grid: dB lines and frequency landmarks.
    for db in [-12.0f32, -6.0, 0.0, 6.0, 12.0] {
        let y = y_of(db).round();
        c.line(plot.x + 30.0, y, plot.right() - 2.0, y, 1.0, if db == 0.0 { Color::rgb(0xffffff).with_alpha(38) } else { Color::rgb(0xffffff).with_alpha(10) });
        c.text_right(Font::new(10), plot.x + 27.0, y - 6.0, TEXT_AXIS, &format!("{db:+.0}"));
    }
    for hz in [50.0f32, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0] {
        let x = x_of(hz).round();
        c.line(x, plot.y + 4.0, x, plot.bottom() - 14.0, 1.0, Color::rgb(0xffffff).with_alpha(9));
        let label = if hz >= 1000.0 { format!("{:.0}k", hz / 1000.0) } else { format!("{hz:.0}") };
        c.text_center(Font::new(10), Rect::new(x - 16.0, plot.bottom() - 13.0, 32.0, 13.0), TEXT_AXIS, &label);
    }
    let base_y = plot.bottom() - 14.0;
    // Live spectrum behind the curve (real signal only).
    if let Some(bins) = spectrum.filter(|b| !b.is_empty()) {
        let bars = ((plot.w / 8.0) as usize).clamp(16, 64);
        let bw = (plot.w - 38.0) / bars as f32;
        for i in 0..bars {
            let t0 = (i as f32 / bars as f32).powf(1.6);
            let t1 = ((i + 1) as f32 / bars as f32).powf(1.6);
            let b0 = ((t0 * bins.len() as f32).floor() as usize).min(bins.len() - 1);
            let b1 = ((t1 * bins.len() as f32).ceil() as usize).clamp(b0 + 1, bins.len());
            let mut v = 0.0f32;
            for b in &bins[b0..b1] { if b.is_finite() { v = v.max(*b); } }
            let h = v.clamp(0.0, 1.0).powf(0.65) * (base_y - plot.y - 4.0);
            if h > 0.6 {
                let x = plot.x + 32.0 + i as f32 * bw;
                c.fill_rect_gradient(Rect::new(x, base_y - h, (bw * 0.7).max(1.5), h), secondary.with_alpha((70.0 * dimf) as u8), secondary.with_alpha((18.0 * dimf) as u8), 1.0);
            }
        }
    }
    if curve.len() < 2 { return; }
    let pts: Vec<(f32, f32)> = curve.iter().map(|(hz, db)| (x_of(*hz), y_of(*db))).collect();
    // Subtle fill between the curve and the 0 dB line.
    let zero = y_of(0.0);
    let mut area: Vec<(f32, f32)> = Vec::with_capacity(pts.len() + 2);
    area.push((pts[0].0, zero));
    area.extend_from_slice(&pts);
    area.push((pts[pts.len() - 1].0, zero));
    c.fill_polygon(&area, accent.with_alpha((42.0 * dimf) as u8));
    c.polyline(&pts, 2.2, dim(accent, bypassed));
    c.push_clip(Rect::new(plot.x + 28.0, plot.y, plot.w - 28.0, plot.h - 12.0));
    c.pop_clip();
}
