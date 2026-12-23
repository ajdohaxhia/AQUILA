// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Widget looks of the Studio design, after macOS' own controls: soft capsules and rounded rectangles on neutral
//! greys, a hairline of light along the top edge in place of a bevel, one blue for what is on; knobs stay round. Every
//! painter takes the same geometry as its Classic twin in `kit.rs`: the design changes the look, never the layout. The
//! views call the `DAW parts` below directly where they draw their own shapes.
// spec: ui/lemon-design.md

use std::f32::consts::PI;

use os_theme::design::lemon as brand;
use os_theme::{Color, Palette, chrome::Chrome};

use super::{chevron, Dir, KnobLook, State};
use crate::{Canvas, Font, Rect};

/// Whether `t` draws the Lemon shapes.
pub fn on(t: &Palette) -> bool {
    t.style.lemon()
}

/// Corner radius of buttons and boxes.
pub fn r_btn(t: &Palette) -> f32 {
    t.style.radius
}

/// Corner radius of small parts.
pub fn r_small(t: &Palette) -> f32 {
    t.style.radius_small
}

/// Corner radius of panels and windows.
pub fn r_panel(t: &Palette) -> f32 {
    t.style.radius_panel
}

/// The light a raised face catches along its rim.
pub fn rim(face: Color) -> Color {
    face.mix(Color::rgb(0xffffff).with_alpha(face.a), 0.085)
}

/// A raised control: a face inside a hairline of light, without a gradient or an outline of its own.
pub fn raised_face(c: &mut Canvas, r: Rect, radius: f32, face: Color) {
    let px = 1.0 / c.scale.max(1.0);
    c.fill_rect_gradient(r, face.mix(Color::rgb(0xffffff).with_alpha(face.a), 0.15), rim(face).mix(face, 0.75), radius);
    c.fill_rrect(r.inset(px), (radius - px).max(0.0), face);
}

/// Hairline over a surface: a step toward the dark highlight.
pub fn hairline(base: Color) -> Color {
    base.mix(brand::DARK_HIGHLIGHT.with_alpha(base.a), 0.45)
}

/// A neutral face for a pointer state.
pub fn face(base: Color, st: State) -> Color {
    if st.pressed {
        base.shade(-0.06)
    } else if st.hover {
        base.mix(Color::rgb(0xffffff), 0.07)
    } else {
        base
    }
}

/// Text / glyph colour on a lemon face (the plugin editors' brand look).
pub fn ink_on_lemon() -> Color {
    brand::ON_MAIN
}

/// Text / glyph colour on a lit face (`lit_in`) under the applied theme.
pub fn ink_on_lit(t: &Palette) -> Color {
    let face = Chrome::ActiveButton.or(t, t.brand_lit(brand::MAIN));
    let ink = Chrome::ActiveInk.or(t, Chrome::Text.or(t, ink_on(face)));
    super::button_ink_on(face, ink)
}

/// Text colour that reads on `col` (dark on light faces, light on dark ones).
pub fn ink_on(col: Color) -> Color {
    os_theme::design::ink_on(col)
}

/// Lit (lemon) face: a soft top-light gradient from the highlight to the main colour (the plugin editors' brand look).
pub fn lit(c: &mut Canvas, r: Rect, radius: f32, hover: bool) {
<<<<<<< HEAD
    lit_face(c, r, radius, brand::MAIN, hover);
}

/// A lit control's face: its colour, a touch lighter at the top, brighter under the pointer.
fn lit_face(c: &mut Canvas, r: Rect, radius: f32, col: Color, hover: bool) {
    let col = if hover { col.mix(Color::rgb(0xffffff), 0.12) } else { col };
    c.fill_rect_gradient(r, col.mix(Color::rgb(0xffffff), 0.10), col, radius);
||||||| 1e1823b5
    let (top, bottom) = if hover { (brand::HIGHLIGHT, brand::MAIN.mix(brand::HIGHLIGHT, 0.35)) } else { (brand::HIGHLIGHT.mix(brand::MAIN, 0.45), brand::MAIN) };
    c.fill_rect_gradient(r, top, bottom, radius);
=======
    if c.aero_editor() {
        let tint = if hover { c.aero_accent } else { crate::aero::lime(c) };
        return crate::aero::glass(c, r, tint, radius);
    }
    let (top, bottom) = if hover { (brand::HIGHLIGHT, brand::MAIN.mix(brand::HIGHLIGHT, 0.35)) } else { (brand::HIGHLIGHT.mix(brand::MAIN, 0.45), brand::MAIN) };
    c.fill_rect_gradient(r, top, bottom, radius);
>>>>>>> ml-new
}

/// `lit` in the applied theme's highlight (`Palette::brand_lit`).
pub fn lit_in(c: &mut Canvas, t: &Palette, r: Rect, radius: f32, hover: bool) {
    lit_face(c, r, radius, Chrome::ActiveButton.or(t, t.brand_lit(brand::MAIN)), hover);
}

// ---------------------------------------------------------------- surfaces

/// A flat rounded panel.
pub fn panel(c: &mut Canvas, r: Rect, radius: f32, fill: Color) {
    c.fill_rrect(r, radius, fill);
}

/// A rounded panel with a 1 px outline.
pub fn outlined(c: &mut Canvas, r: Rect, radius: f32, line: Color, fill: Color) {
    if c.aero_editor() && fill == plug::PANEL {
        return crate::aero::panel(c, r, crate::aero::ICE, radius);
    }
    c.fill_rrect(r, radius, line);
    c.fill_rrect(r.inset(1.0), (radius - 1.0).max(0.0), fill);
}

/// A display well (hint bar, monitors, time / tempo displays, number fields): darker rounded field.
pub fn well(c: &mut Canvas, t: &Palette, r: Rect, fill: Color) {
    outlined(c, r, r_btn(t).min(r.h / 2.0), fill.mix(Color::rgb(0xffffff), 0.055), fill);
}

/// Raised panel: flat rounded fill.
pub fn raised(c: &mut Canvas, r: Rect, base: Color, radius: f32) {
    c.fill_rrect(r, radius.max(3.0), base);
}

// ---------------------------------------------------------------- buttons

/// Toolbar / caption button: rounded square; lemon when on or pressed; only an outline when not available.
pub fn button(c: &mut Canvas, t: &Palette, r: Rect, st: State) {
    if c.fl_aero { return crate::aero::button(c,r,st); }
    let rr = r.inset(1.0);
    let rad = r_btn(t).min(rr.w / 2.0).min(rr.h / 2.0);
    if st.disabled && !(st.on || st.pressed) {
        c.fill_rrect(rr, rad, t.button.mix(t.toolbar, 0.7));
        return;
    }
    if st.on || st.pressed {
        lit_in(c, t, rr, rad, st.hover && st.on);
        return;
    }
    raised_face(c, rr, rad, face(t.button, st));
}

/// Small square push button (scroll arrows, spin buttons).
pub fn flat_button(c: &mut Canvas, t: &Palette, r: Rect, st: State) {
    let base = t.button.mix(t.scrollbar, 0.5);
    c.fill_rrect(r.inset(0.5), r_small(t), face(base, st));
}

pub fn arrow_button(c: &mut Canvas, t: &Palette, r: Rect, dir: Dir, st: State) {
    flat_button(c, t, r, st);
    let col = if st.hover { t.glyph } else { t.glyph.with_alpha(160) };
    chevron(c, r.cx().round(), r.cy().round(), 4.0, dir, col);
}

/// Dropdown combo: rounded dark field, text, a small down chevron.
pub fn combo(c: &mut Canvas, t: &Palette, r: Rect, text: &str, font: Font, st: State) {
    let base = t.sunken;
    raised_face(c, r, r_btn(t).min(r.h / 2.0), face(base.mix(t.button, 0.7), st));
    let lh = c.line_height(font);
    c.text_clip(font, r.x + 8.0, (r.cy() - lh / 2.0).round(), r.w - 22.0, if st.hover { t.tx(0xffffff) } else { t.text }, text);
    chevron(c, r.right() - 10.0, r.cy(), 3.5, Dir::Down, if st.hover { t.brand_lit(brand::MAIN) } else { t.text_dim });
}

/// Number box with a spin mark.
pub fn value_box(c: &mut Canvas, t: &Palette, r: Rect, text: &str, font: Font, st: State) {
    let base = t.sunken;
    outlined(c, r, r_small(t).min(r.h / 2.0), base.mix(Color::rgb(0xffffff), 0.08), face(base, st));
    let lh = c.line_height(font);
    c.text_right(font, r.right() - 9.0, (r.cy() - lh / 2.0).round(), if st.hover { t.glyph } else { t.text }, text);
    super::spin_mark(c, r.right() - 4.5, r.cy(), t.text_dim);
}

/// Segmented choice (PAT / SONG, tabs): a rounded square, lemon when chosen.
pub fn pill(c: &mut Canvas, t: &Palette, r: Rect, label: &str, font: Font, st: State) {
    let rad = r_btn(t).min(r.h / 2.0);
    if st.on {
        lit_in(c, t, r, rad, st.hover);
        c.text_center(font, r, t.pill_text, label);
    } else {
        if st.hover {
            c.fill_rrect(r, rad, t.button_hi);
        }
        c.text_center(font, r, if st.hover { t.glyph } else { t.text_dim }, label);
    }
}

// ---------------------------------------------------------------- toggles

/// Enable switch in place of the round LED (same centre and radius): a round light, filled with the accent when on, a
/// quiet ring when off.
pub fn led(c: &mut Canvas, t: &Palette, cx: f32, cy: f32, radius: f32, st: State) {
    let r = (radius - 0.5).max(1.0);
    if st.on {
        let col = t.brand_led(brand::MAIN);
        c.fill_circle(cx, cy, r, if st.hover { col.mix(Color::rgb(0xffffff), 0.18) } else { col });
    } else {
        c.fill_circle(cx, cy, r, t.sunken_dark);
        c.stroke_circle(cx, cy, r - 0.6, 1.2, t.brand_grey(brand::DARK_HIGHLIGHT).shade(if st.hover { 0.15 } else { 0.0 }));
    }
}

/// A sliding switch: a capsule in the accent with its thumb at the right when on, grey with it at the left when off.
pub fn switch(c: &mut Canvas, t: &Palette, r: Rect, on: bool, hover: bool) {
    let rad = r.h / 2.0;
    let track = if on { t.brand_led(brand::MAIN) } else { t.brand_grey(brand::DARK_HIGHLIGHT).mix(t.toolbar, 0.45) };
    c.fill_rrect(r, rad, if hover { track.mix(Color::rgb(0xffffff), 0.12) } else { track });
    let k = rad - 1.2;
    let x = if on { r.right() - rad } else { r.x + rad };
    c.fill_circle(x, r.cy() + 0.5, k, Color::rgb(0).with_alpha(60));
    c.fill_circle(x, r.cy(), k, Color::rgb(0xffffff));
}

/// Selection frame: a rounded lemon outline.
pub fn focus_frame(c: &mut Canvas, t: &Palette, r: Rect, width: f32) {
    c.stroke_rrect(r, r_small(t), width.min(2.0), t.accent);
}

// ---------------------------------------------------------------- knobs and faders

/// Knobs stay round: a dark disc, a track ring, the value as a lemon arc and a light pointer.
#[allow(clippy::too_many_arguments)]
pub fn knob(c: &mut Canvas, t: &Palette, cx: f32, cy: f32, r: f32, value: f32, bipolar: bool, look: KnobLook, st: State) {
    knob_appearance(c, t, cx, cy, r, value, bipolar, look, st, &t.appearance);
}

pub fn knob_appearance(c: &mut Canvas, t: &Palette, cx: f32, cy: f32, r: f32, value: f32, bipolar: bool, look: KnobLook, st: State, appearance: &os_theme::appearance::Appearance) {
    if c.fl_aero { return crate::aero::dial(c,cx,cy,r,value,st.hover,false); }
    if c.ml_clear {
        return super::clear_control(c, cx, cy, r, value, bipolar, st);
    }
    let v = value.clamp(0.0, 1.0);
    let start = 0.75 * PI;
    let sweep = 1.5 * PI;
    let a = start + sweep * v;
    let (a0, a1) = if bipolar { (start + sweep / 2.0, a) } else { (start, a) };
    let span = (a1 - a0).abs();
    let off = st.disabled;
    let value_col = if off { t.brand_grey(brand::DARK_HIGHLIGHT) } else { t.brand_lit(brand::MAIN) };
    let track = t.toolbar_line.mix(Color::rgb(0xffffff), 0.09);
    // Ring radius, ring width, disc radius.
    let (ring, w, disc) = match look {
        KnobLook::Mixer { halo, .. } => {
            if !appearance.knob_body_only { c.fill_circle(cx, cy, halo, t.mixer_strip_dark); }
            (halo - 2.0, (halo * 0.18).clamp(2.0, 3.0), r)
        }
        KnobLook::Row => (r - 0.8, 1.6, r - 2.6),
        _ => {
            let w = (r * 0.16).clamp(1.6, 2.6);
            (r - w / 2.0, w, r - w - 1.5)
        }
    };
    let show_arc = !matches!(look, KnobLook::Mixer { arc: false, .. });
    if !appearance.knob_body_only { c.arc(cx, cy, ring, start, sweep, w, track); }
    if !appearance.knob_body_only && show_arc && span > 0.01 {
        c.arc(cx, cy, ring, a0.min(a1), span, w, value_col);
    }
    let base = if st.hover && !off { Color::rgb(0x57575b) } else { Color::rgb(0x48484b) };
    if disc > 4.0 { c.fill_circle(cx, cy + 0.8, disc, Color::rgb(0).with_alpha(70)); }
    c.fill_rect_gradient(Rect::new(cx - disc, cy - disc, 2.0 * disc, 2.0 * disc), rim(base).shade(0.04), base.shade(-0.12), disc);
    if disc > 4.0 { c.fill_circle(cx, cy, disc - 0.8, base); }
    let pc = if off { t.text_faint } else if st.hover { Color::rgb(0xffffff) } else { t.glyph };
    let (p0, p1) = (disc * 0.45, (disc - 1.8).max(1.0));
    c.line(cx + p0 * a.cos(), cy + p0 * a.sin(), cx + p1 * a.cos(), cy + p1 * a.sin(), (disc * 0.2).clamp(1.4, 2.0), pc);
}

/// Fader cap centred at (cx, cy) (same 14 x 23 footprint as Classic): rounded, with a centre line that turns
/// lemon when the track is selected.
pub fn fader_handle(c: &mut Canvas, t: &Palette, cx: f32, cy: f32, selected: bool, st: State) {
    let h = Rect::new(cx - 7.0, cy - 11.0, 14.0, 23.0);
    if c.aero_editor() { return crate::aero::fader(c, h, selected || st.hover || st.pressed); }
    c.fill_rrect(Rect::new(h.x - 0.5, h.y + 0.5, h.w + 1.0, h.h + 1.0), 5.0, Color::rgb(0).with_alpha(110));
    let base = if st.hover || st.pressed { Color::rgb(0xe9e9ed) } else { Color::rgb(0xd6d6db) };
    c.fill_rect_gradient(h, Color::rgb(0xffffff).mix(base, 0.35), base.shade(-0.06), 4.5);
    let line = if selected { t.brand_sel(brand::MAIN) } else { Color::rgb(0x6e6e73) };
    c.fill_rrect(Rect::new(h.x + 2.0, cy - 1.0, h.w - 4.0, 2.0), 1.0, line);
}

// ---------------------------------------------------------------- scrolling

pub fn scrollbar(c: &mut Canvas, t: &Palette, track: Rect, vertical: bool, pos: f32, view: f32, total: f32, st: State) {
    c.fill_rect(track, t.scrollbar);
    let len = if vertical { track.h } else { track.w };
    let (off, tl) = super::thumb(len, pos, view, total);
    let r = if vertical { Rect::new(track.x + 2.0, track.y + off + 1.0, track.w - 4.0, tl - 2.0) } else { Rect::new(track.x + off + 1.0, track.y + 2.0, tl - 2.0, track.h - 4.0) };
    c.fill_rrect(r, (r.w.min(r.h) / 2.0).max(0.0), super::scroll_thumb(t, st, super::high_visibility()));
}

/// The scroll bar thumb's own colour (`super::scroll_thumb` without high visibility).
pub fn scroll_thumb(t: &Palette, st: State) -> Color {
    let hi = t.brand_grey(brand::DARK_HIGHLIGHT);
    if st.pressed { hi.shade(0.15) } else if st.hover { hi } else { t.overview }
}

// ---------------------------------------------------------------- windows and popups

/// Outer frame + body of a floating window: rounded, 1 px outline, title-coloured body.
pub fn window(c: &mut Canvas, t: &Palette, r: Rect) {
    outlined(c, r, r_panel(t), rim(t.window_title).shade(0.05), t.window_title);
}

/// The client area well inside a floating window frame (rounded at the bottom like the window).
pub fn client(c: &mut Canvas, t: &Palette, r: Rect) {
    c.fill_rrect(r, (r_panel(t) - 3.0).max(2.0), t.window_border.mix(t.window_title, 0.3));
}

/// Popup / dropdown panel body (no shadow: it would paint outside the popup's damage rect).
pub fn popup(c: &mut Canvas, t: &Palette, r: Rect) {
    outlined(c, r, r_panel(t).min(8.0), t.menu_pop_border, t.menu_pop);
}

/// Hovered row of a list or menu, centered with an even inset.
pub fn row_highlight(c: &mut Canvas, t: &Palette, r: Rect) {
    let band = Rect::new(r.x + 5.0, r.y + 0.5, r.w - 10.0, r.h - 1.0);
    c.fill_rrect(band, 5.0_f32.min(band.h / 2.0), t.menu_pop_hi);
}

/// Window button hover face (minimize / maximize / close).
pub fn window_button_hover(c: &mut Canvas, t: &Palette, b: Rect, close: bool) {
    c.fill_rrect(b, r_btn(t).min(b.h / 2.0), if close { t.record.with_alpha(200) } else { t.button_hi });
}

// ---------------------------------------------------------------- DAW parts

/// Step button of the channel rack. `odd` = odd group of four, `dim` = past the pattern end, `playing` = the
/// step playing now.
#[allow(clippy::too_many_arguments)]
pub fn step(c: &mut Canvas, t: &Palette, r: Rect, on: bool, odd: bool, dim: bool, hover: bool, playing: bool, enabled: Color) {
    let rad = r_small(t);
    let (a, b) = if dim { (t.step_dim_a, t.step_dim_b) } else { (t.step_a, t.step_b) };
    let off = if odd { b } else { a };
<<<<<<< HEAD
    let main = t.brand_sel(brand::MAIN);
    let base = if on && dim { main.mix(off, 0.48) } else if on { main } else { off };
    let base = if hover { base.mix(Color::rgb(0xffffff), 0.12) } else { base };
    let face = r.inset(0.5);
    if on { lit_face(c, face, rad, base, false) } else { raised_face(c, face, rad, base) }
    if playing && face.w > 5.0 && face.h > 6.0 {
        c.fill_rrect(Rect::new(face.x + 3.0, face.bottom() - 4.0, face.w - 6.0, 2.0), 1.0, if on { ink_on(base) } else { main });
||||||| 1e1823b5
    let (main, high) = (t.brand_sel(brand::MAIN), t.brand_sel(brand::HIGHLIGHT));
    c.fill_rrect(r,rad,off.shade(-0.47));
    let mut face=r.inset(0.8);
    if on {face.y+=0.8;face.h=(face.h-0.8).max(0.);}
    let base=if on && dim {main.mix(off,0.48)} else if on {main} else {off};
    let top=if hover {base.mix(high,0.23)} else {base.shade(if on {0.09} else {0.16})};
    c.fill_rect_gradient(face,top,base.shade(if on {-0.08} else {-0.24}),rad);
    if face.w>5. && face.h>6. {
        c.line(face.x+2.,face.y+1.,face.right()-2.,face.y+1.,0.8,top.shade(0.24));
        c.line(face.x+2.,face.bottom()-1.,face.right()-2.,face.bottom()-1.,1.,base.shade(-0.33));
        if playing {c.fill_rrect(Rect::new(face.x+2.,face.bottom()-4.,face.w-4.,2.),1.,t.brand_sel(brand::COLORED_DARK));}
=======
    let high = t.brand_sel(brand::HIGHLIGHT);
    c.fill_rrect(r,rad,off.shade(-0.47));
    let mut face=r.inset(0.8);
    if on {face.y+=0.8;face.h=(face.h-0.8).max(0.);}
    let base=if on && dim {enabled.mix(off,0.48)} else if on {enabled} else {off};
    let top=if hover && !on {base.mix(high,0.23)} else {base.shade(if hover {0.17} else if on {0.09} else {0.16})};
    c.fill_rect_gradient(face,top,base.shade(if on {-0.08} else {-0.24}),rad);
    if face.w>5. && face.h>6. {
        c.line(face.x+2.,face.y+1.,face.right()-2.,face.y+1.,0.8,top.shade(0.24));
        c.line(face.x+2.,face.bottom()-1.,face.right()-2.,face.bottom()-1.,1.,base.shade(-0.33));
        if playing {c.fill_rrect(Rect::new(face.x+2.,face.bottom()-4.,face.w-4.,2.),1.,t.brand_sel(brand::COLORED_DARK));}
>>>>>>> ml-new
    }
}

/// Channel name button (rack): `col` = the channel colour. Returns the label colour.
pub fn name_button(c: &mut Canvas, t: &Palette, r: Rect, col: Option<Color>, focused: bool, hover: bool) -> Color {
    let base = t.name_button;
    let face_c = match col {
        Some(col) => col.mix(base, 0.84),
        None => base,
    };
    let hi = t.brand_grey(brand::DARK_HIGHLIGHT);
    let face_c = if hover { face_c.mix(hi, 0.3) } else { face_c };
    let rad = r_btn(t).min(r.h / 2.0);
    if focused {
        outlined(c, r, rad, t.brand_sel(brand::MAIN), face_c.mix(hi, 0.2));
    } else {
        raised_face(c, r, rad, face_c);
    }
    if let Some(col) = col {
        // A colour tab at the left edge.
        c.fill_rrect(Rect::new(r.x + 4.0, r.y + 5.0, 3.0, r.h - 10.0), 1.5, col.mix(Color::rgb(0xffffff), 0.12));
    }
    // White on the focused face; dark when a light theme makes the face light.
    if focused { os_theme::fl::readable(Color::rgb(0xffffff), face_c, 0.45) } else { t.name_text }
}

/// A small control box (rack mixer-track and loop boxes, pattern length).
pub fn small_box(c: &mut Canvas, t: &Palette, r: Rect, face_c: Color, hover: bool) {
    outlined(c, r, r_small(t).min(r.h / 2.0), rim(face_c), if hover { face_c.mix(t.brand_grey(brand::DARK_HIGHLIGHT), 0.3) } else { face_c });
}

/// A piano-roll / mini-roll note body.
pub fn note(c: &mut Canvas, r: Rect, fill: Color, rim: Color) {
    let rad = 3.0_f32.min(r.w / 2.0).min(r.h / 2.0);
    if r.w < 3.0 || r.h < 3.0 {
        c.fill_rect(r, fill);
        return;
    }
    c.fill_rrect(r, rad, rim);
    c.fill_rrect(r.inset(1.0), (rad - 1.0).max(0.0), fill);
}

/// Track header of the playlist: a rounded tile with an optional colour tab.
pub fn track_header(c: &mut Canvas, t: &Palette, r: Rect, col: Option<Color>, hover: bool) {
    let rad = r_btn(t).min(r.h / 2.0);
    c.fill_rrect(r, rad, if hover { t.track_header.mix(t.brand_grey(brand::DARK_HIGHLIGHT), 0.25) } else { t.track_header });
    if let Some(col) = col {
        c.fill_rrect(Rect::new(r.x + 3.0, r.y + 4.0, 3.0, (r.h - 8.0).max(2.0)), 1.5, col);
    }
}

// ---------------------------------------------------------------- plugin editors

/// Colours of Lemon Studio's own plugin editors in the Lemon design ("Pith": outlined grey panels, dark wells, lemon
/// for what is on). The Lemon palette is fixed, so these are plain colours.
pub mod plug {
    use os_theme::Color;

    /// Editor background.
    pub const BG: Color = Color::rgb(0x232325);
    /// Panels and cards: outline and fill.
    pub const PANEL_LINE: Color = Color::rgb(0x38383b);
    pub const PANEL: Color = Color::rgb(0x2c2c2e);
    /// Display wells (graphs, the waveform, fader slots): outline and fill.
    pub const WELL_LINE: Color = Color::rgb(0x2a2a2d);
    pub const WELL: Color = Color::rgb(0x161617);
    /// Fields (lists, button groups): outline and fill.
    pub const FIELD_LINE: Color = Color::rgb(0x38383b);
    pub const FIELD: Color = Color::rgb(0x1e1e20);
    /// Raised button face and its outline.
    pub const FACE: Color = Color::rgb(0x3f3f43);
    pub const FACE_LINE: Color = Color::rgb(0x4d4d52);
    /// Knob track ring.
    pub const TRACK: Color = Color::rgb(0x161618);
    /// Grid lines in wells, marks and ticks.
    pub const GRID: Color = Color::rgb(0x252528);
    pub const TICK: Color = Color::rgb(0x4c4c50);
    /// Secondary text (captions, glyphs) and disabled text.
    pub const DIM: Color = Color::rgb(0xa1a1a6);
    pub const FAINT: Color = Color::rgb(0x7c7c81);
    /// Captions and glyphs of controls that are greyed out (not available yet).
    pub const OFF: Color = Color::rgb(0x5c5c61);
    /// The large plugin name in wordmarks.
<<<<<<< HEAD
    pub const WORDMARK: Color = Color::rgb(0x75757a);
||||||| 1e1823b5
    pub const WORDMARK: Color = Color::rgb(0x6b6b6b);
=======
    pub const WORDMARK: Color = Color::rgb(0xa6b3be);
>>>>>>> ml-new
    /// Page strip (standalone editors): background and its bottom line.
    pub const STRIP: Color = Color::rgb(0x1e1e20);
    pub const STRIP_LINE: Color = Color::rgb(0x161617);
}

/// Plugin knob: a full track ring, the value as an arc in `arc` over 270° (from the centre when `bipolar`), a dark disc
/// and a light pointer. `r` = outer radius, `w` = ring width. Disabled: no arc, a faint pointer.
#[allow(clippy::too_many_arguments)]
pub fn dial(c: &mut Canvas, cx: f32, cy: f32, r: f32, w: f32, value: f32, bipolar: bool, arc: Color, st: State) {
    if c.fl_aero { return crate::aero::dial(c,cx,cy,r,value,st.hover,false); }
    if c.ml_clear {
        return super::clear_control(c, cx, cy, r, value, bipolar, st);
    }
    let v = value.clamp(0.0, 1.0);
    let (start, sweep) = (0.75 * PI, 1.5 * PI);
    let a = start + sweep * v;
    let arc = if c.smooth_editor() { os_theme::ml_smooth::palette().knob_ring }
        else if c.stock_editor.is_some() { Color::rgb(0x00ffff) } else { arc };
    let w = if c.smooth_editor() { w.min(2.2) } else { w };
    let ring = r - w / 2.0;
    c.arc(cx, cy, ring, start, sweep, w, plug::TRACK);
    if r >= 18.0 && !st.disabled {
        for i in 0..=8 {
            let angle = start + sweep * i as f32 / 8.0;
            let (sin, cos) = angle.sin_cos();
            let inner = r - if i == 4 && bipolar { 2.8 } else { 1.15 };
            c.line(cx + inner * cos, cy + inner * sin, cx + r * cos, cy + r * sin,
                0.8, plug::DIM.with_alpha(112));
        }
    }
    let a0 = if bipolar { start + sweep / 2.0 } else { start };
    if !st.disabled && (a - a0).abs() > 0.01 {
        let col = if st.hover || st.pressed { arc.mix(Color::rgb(0xffffff), 0.2) } else { arc };
        c.arc(cx, cy, ring, a0.min(a), (a - a0).abs(), w, col);
    }
    let disc = r - w - 1.5;
    dial_disc(c, cx, cy, disc, st);
    let pc = if st.disabled { plug::FAINT } else { Color::rgb(0xe6e6e6) };
    let (p0, p1) = (disc * 0.25, (disc - 1.5).max(1.0));
    c.line(cx + p0 * a.cos(), cy + p0 * a.sin(), cx + p1 * a.cos(), cy + p1 * a.sin(), (disc * 0.22).clamp(1.4, 2.2), pc);
}

/// The dark disc of a plugin knob (lighter on hover), with the rim of light of a raised control and a soft shadow.
pub fn dial_disc(c: &mut Canvas, cx: f32, cy: f32, disc: f32, st: State) {
<<<<<<< HEAD
    let base = if (st.hover || st.pressed) && !st.disabled { Color::rgb(0x57575b) } else { Color::rgb(0x48484b) };
    if disc > 4.0 {
        c.fill_circle(cx, cy + 0.8, disc, Color::rgb(0).with_alpha(70));
    }
    c.fill_rect_gradient(Rect::new(cx - disc, cy - disc, 2.0 * disc, 2.0 * disc), rim(base).shade(0.04), base.shade(-0.12), disc);
    if disc > 4.0 {
        c.fill_circle(cx, cy, disc - 0.8, base);
    }
||||||| 1e1823b5
    let (top, bottom) = if (st.hover || st.pressed) && !st.disabled { (0x5c5c5c, 0x404040) } else { (0x525252, 0x383838) };
    c.fill_rect_gradient(Rect::new(cx - disc, cy - disc, 2.0 * disc, 2.0 * disc), Color::rgb(top), Color::rgb(bottom), disc);
=======
    if c.aero_editor() {
        let tint = if st.disabled { Color::rgb(0x7897ad) } else if st.hover { crate::aero::SKY } else { crate::aero::BLUE };
        return crate::aero::orb(c, cx, cy, disc, tint);
    }
    if c.smooth_editor() {
        let hot = (st.hover || st.pressed) && !st.disabled;
        let (top, bottom) = if hot { (0x999ba1, 0x52545a) } else { (0x74767e, 0x45464c) };
        let face = Rect::new(cx - disc, cy - disc, disc * 2.0, disc * 2.0);
        c.fill_rect_gradient(face, Color::rgb(top), Color::rgb(bottom), disc);
        if disc > 2.0 { c.stroke_circle(cx, cy, disc - 0.5, 1.0, Color::rgb(0x28292d)); }
        return;
    }
    let (top, bottom) = if (st.hover || st.pressed) && !st.disabled { (0x697783, 0x333b45) } else { (0x55606a, 0x2a3037) };
    c.fill_rect_gradient(Rect::new(cx - disc, cy - disc, 2.0 * disc, 2.0 * disc), Color::rgb(top), Color::rgb(bottom), disc);
    if disc >= 6.0 {
        c.arc(cx, cy, disc - 0.65, 1.10 * PI, 0.8 * PI, 0.8, Color::rgb(top).shade(0.27));
        c.arc(cx, cy, disc - 0.65, 0.15 * PI, 0.7 * PI, 0.8, Color::rgb(bottom).shade(-0.31));
    }
>>>>>>> ml-new
}

/// Toggle in place of a round radio (same centre): a 12 px checkbox, filled with the accent and ticked when on.
/// Disabled options are an outline, with a dim tick when on (they still toggle).
pub fn toggle(c: &mut Canvas, cx: f32, cy: f32, on: bool, st: State) {
    if c.aero_editor() {
        let tint = if st.disabled { Color::rgb(0x739ab0) } else if on { crate::aero::lime(c) }
            else if st.hover { crate::aero::SKY } else { crate::aero::ICE };
        return crate::aero::orb(c, cx, cy, 6., tint);
    }
    let r = Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0);
    let tick = [(cx - 3.0, cy + 0.2), (cx - 0.9, cy + 2.4), (cx + 3.1, cy - 2.4)];
    if st.disabled {
        c.stroke_rrect(r.inset(0.5), 3.5, 1.0, if st.hover { Color::rgb(0x636366) } else { Color::rgb(0x4c4c50) });
        if on {
            c.polyline(&tick, 1.5, plug::OFF);
        }
        return;
    }
    if on {
        lit(c, r, 3.5, st.hover);
        c.polyline(&tick, 1.6, brand::ON_MAIN);
    } else {
        c.fill_rrect(r, 3.5, if st.hover { Color::rgb(0x7c7c81) } else { Color::rgb(0x5c5c61) });
        c.fill_rrect(r.inset(1.0), 2.5, if st.hover { Color::rgb(0x323235) } else { plug::FIELD });
    }
}

/// Panel or card: outlined, radius 10.
pub fn plug_panel(c: &mut Canvas, r: Rect) {
    if c.fl_aero { return crate::aero::panel(c,r,crate::aero::ICE,8.); }
    if c.ml_clear {
        c.fill_cell(r, Color::rgb(0x0d0e10));
        c.fill_cell(r.inset(1.0 / c.scale), Color::rgb(0x303133));
        return;
    }
    if c.smooth_editor() || c.stock_editor.is_some() {
        // Neutral inputs are converted to the theme once, at presentation.
        c.fill_rrect(r, 5.0, plug::WELL_LINE);
        let panel = if c.smooth_editor() { 0x303030 } else { 0x333333 };
        c.fill_rrect(r.inset(1.0), 4.0, Color::rgb(panel));
        return;
    }
    c.fill_rrect(r, 8.0, plug::PANEL_LINE);
    c.fill_rect_gradient(r.inset(1.0), Color::rgb(0x394049), Color::rgb(0x252b31), 7.0);
    if r.w >= 20.0 && r.h >= 8.0 {
        c.line(r.x + 8.0, r.y + 1.5, r.right() - 8.0, r.y + 1.5, 0.7, Color::rgb(0x505c67));
        c.line(r.x + 8.0, r.bottom() - 1.5, r.right() - 8.0, r.bottom() - 1.5, 0.7, Color::rgb(0x191f24));
    }
}

/// Greys out a panel (`plug_panel`) whose controls do nothing yet: the editor background over it, at the strength of
/// the app's veil over controls that are not available.
pub fn plug_veil(c: &mut Canvas, r: Rect) {
    c.fill_rrect(r, 10.0, plug::BG.with_alpha(155));
}

/// Display well (graphs, waveform), radius `radius`.
pub fn plug_well(c: &mut Canvas, r: Rect, radius: f32) {
    if c.aero_editor() {
        c.fill_rect_gradient(r, Color::rgb(0x80bddd), Color::rgb(0xbde8f9), radius);
        c.stroke_rrect(r.inset(0.5), radius, 1., Color::rgb(0x38759a));
        if r.w > 5. && r.h > 5. {
            c.stroke_rrect(r.inset(1.5), (radius - 1.).max(0.), 1., crate::aero::WHITE.with_alpha(167));
        }
        return;
    }
    if c.ml_clear {
        c.fill_cell(r, Color::rgb(0x0d0e10));
        c.fill_cell(r.inset(1.0 / c.scale), Color::rgb(0x151618));
        return;
    }
    if c.smooth_editor() || c.stock_editor.is_some() {
        outlined(c, r, radius.min(4.0), plug::WELL_LINE, plug::WELL);
        return;
    }
    c.fill_rrect(r, radius, plug::WELL_LINE);
    c.fill_rect_gradient(r.inset(1.0), Color::rgb(0x141b22), Color::rgb(0x202830), (radius - 1.0).max(0.0));
    if r.w > 2.0 * radius + 4.0 && r.h >= 6.0 {
        c.line(r.x + radius + 2.0, r.bottom() - 1.5, r.right() - radius - 2.0,
            r.bottom() - 1.5, 0.7, Color::rgb(0x3e4a54));
    }
}

/// Field (list box, button group): outlined dark rounded box; hover lifts it, pressed darkens it.
pub fn field(c: &mut Canvas, r: Rect, st: State) {
    if c.aero_editor() { return crate::aero::button(c, r, st); }
    let fill = if st.pressed { Color::rgb(0x19191b) } else if st.hover { Color::rgb(0x29292c) } else { plug::FIELD };
    outlined(c, r, 6.0_f32.min(r.h / 2.0), plug::FIELD_LINE, fill);
}

/// Raised button (rounded square, radius `radius`): a grey face, filled with the accent when `st.on`; disabled, only an
/// outline (a dim accent when on, as a disabled `toggle`). Returns the colour for its label or glyph.
pub fn plug_button(c: &mut Canvas, r: Rect, radius: f32, st: State) -> Color {
    if c.fl_aero { crate::aero::button(c,r,st); return os_theme::fl_aero::INK; }
    if c.ml_clear && !st.disabled && !st.on {
        c.fill_cell(r, if st.pressed { Color::rgb(0x303133) } else if st.hover { Color::rgb(0x727274) } else { Color::rgb(0x535456) });
        return Color::rgb(0xfafafa);
    }
    if st.disabled {
        c.stroke_rrect(r.inset(0.5), (radius - 0.5).max(0.0), 1.0, if st.on { brand::MAIN.mix(plug::PANEL, 0.6) } else { plug::FACE });
        return plug::OFF;
    }
    if st.on {
<<<<<<< HEAD
        lit(c, r, radius, st.hover);
        return brand::ON_MAIN;
||||||| 1e1823b5
        c.fill_rrect(r, radius, brand::DEEP);
        lit(c, r.inset(1.0), (radius - 1.0).max(0.0), st.hover);
        return brand::COLORED_DARK;
=======
        if let Some(ink) = stock_selected_face(c, r, radius, brand::MAIN) { return ink; }
        c.fill_rrect(r, radius, brand::DEEP);
        lit(c, r.inset(1.0), (radius - 1.0).max(0.0), st.hover);
        return brand::COLORED_DARK;
>>>>>>> ml-new
    }
<<<<<<< HEAD
    let fill = if st.pressed { Color::rgb(0x343437) } else if st.hover { plug::FACE_LINE } else { plug::FACE };
    raised_face(c, r, radius, fill);
||||||| 1e1823b5
    let fill = if st.pressed { Color::rgb(0x3a3a3a) } else if st.hover { Color::rgb(0x525252) } else { plug::FACE };
    outlined(c, r, radius, plug::FACE_LINE, fill);
=======
    let fill = if st.pressed { Color::rgb(0x3a3a3a) } else if st.hover { Color::rgb(0x525252) } else { plug::FACE };
    c.fill_rrect(r, radius, plug::FACE_LINE);
    let top = if st.pressed {fill} else {fill.mix(Color::rgb(0x8493a6), 0.17)};
    c.fill_rect_gradient(r.inset(1.), top, fill.mix(plug::WELL, 0.22), (radius - 1.).max(0.));
>>>>>>> ml-new
    if st.hover { Color::rgb(0xffffff) } else { brand::TEXT }
}

/// Text drawn letter by letter with `track` px between letters, left edge at `x`, top at `y`; returns its width.
pub fn spaced(c: &mut Canvas, f: Font, x: f32, y: f32, col: Color, s: &str, track: f32) -> f32 {
    let mut cx = x;
    for (i, ch) in s.chars().enumerate() {
        if i > 0 {
            cx += track;
        }
        let mut b = [0; 4];
        let g = ch.encode_utf8(&mut b);
        c.text(f, cx.round(), y, col, g);
        cx += c.text_width(f, g);
    }
    cx - x
}

/// Width of [`spaced`] text.
pub fn spaced_width(c: &mut Canvas, f: Font, s: &str, track: f32) -> f32 {
    let n = s.chars().count();
    s.chars().map(|ch| c.text_width(f, ch.encode_utf8(&mut [0; 4]))).sum::<f32>() + track * n.saturating_sub(1) as f32
}

/// The small lemon drawn next to plugin wordmarks: a tilted oval with a nub at each end, `s` = half its length.
pub fn lemon_mark(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Color) {
    let x = cx - s;
    let y = cy - s;
    let stroke = (s * 0.26).max(1.);
    c.polyline(&[(x,y+2.*s),(x,y),(cx,y+s),(cx+s,y),(cx+s,y+2.*s)], stroke, col);
    c.line(cx-s*0.1,cy+s,cx+s,cy+s,stroke,col);
}

/// A plugin wordmark: the lemon mark and "ML" small in lemon above `name` large and grey, right-aligned at
/// `right` (or left-aligned at `right` when `left`). `top` = top of the small line.
pub fn wordmark(c: &mut Canvas, x: f32, top: f32, left: bool, name: &str, big: Font, small: Font) {
    let (wn, ws) = (spaced_width(c, big, name, 3.0), spaced_width(c, small, "ML", 3.0));
    let lh_s = c.line_height(small);
    let x0 = if left { x } else { x - wn };
    let sx = if left { x0 + 12.0 } else { (x - ws).max(x0 + 12.0) };
    lemon_mark(c, sx - 8.0, top + lh_s / 2.0, 4.5, brand::MAIN);
    spaced(c, small, sx, top, brand::MAIN, "ML", 3.0);
    spaced(c, big, x0, top + lh_s - 2.0, plug::WORDMARK, name, 3.0);
}

/// A text tab of a set (envelope targets), `x` = the text's left edge: the chosen one is a dark rounded pill with its
/// name in `col`.
#[allow(clippy::too_many_arguments)]
pub fn text_tab(c: &mut Canvas, cell: Rect, x: f32, name: &str, font: Font, col: Color, active: bool, st: State) {
    let pill = Rect::new(cell.x, cell.y + 4.0, cell.w, cell.h - 8.0);
    if active {
        outlined(c, pill, 7.0, plug::FIELD_LINE, plug::FIELD);
    } else if st.hover {
        c.fill_rrect(pill, 7.0, Color::rgb(0x333333));
    }
    let ink = if active { col } else if st.hover { brand::TEXT } else { plug::DIM };
    let lh = c.line_height(font);
    c.text(font, x, (cell.cy() - lh / 2.0).round(), ink, name);
}

/// A small button of a set (LFO shapes): the chosen one on a dark rounded square. Returns its glyph colour (`col`
/// when chosen, `plug::OFF` when disabled).
pub fn choice_button(c: &mut Canvas, r: Rect, on: bool, col: Color, st: State) -> Color {
    if c.aero_editor() {
        if on || st.hover || st.pressed { crate::aero::button(c, r, State { on, ..st }); }
        return if st.disabled { Color::rgb(0x4a7490) } else { os_theme::fl_aero::INK };
    }
    if st.disabled {
        if on {
            outlined(c, r, 5.0, plug::FIELD_LINE, plug::FIELD);
        }
        return plug::OFF;
    }
    if on && let Some(ink) = stock_selected_face(c, r, 4.0, col) {
        return ink;
    }
    if on {
        outlined(c, r, 5.0, plug::FIELD_LINE, plug::FIELD);
    } else if st.hover {
        c.fill_rrect(r, 5.0, Color::rgb(0x3d3d3d));
    }
    if on { col } else if st.hover { brand::TEXT } else { plug::DIM }
}

/// Paint a selected stock control in ML Smooth or 3036. The returned ink is for its text or icon.
pub fn stock_selected_face(c: &mut Canvas, r: Rect, radius: f32, accent: Color) -> Option<Color> {
    if c.aero_editor() {
        let tint = crate::aero::lime(c);
        crate::aero::glass(c, r, tint, radius);
        return Some(os_theme::fl_aero::INK);
    }
    if c.ml_clear {
        c.fill_cell(r, os_theme::ml_clear::SWITCH);
        return Some(Color::rgb(0x080808));
    }
    if c.smooth_editor() {
        outlined(c, r, radius.min(4.0), Color::rgb(0x22334b), Color::rgb(0x326bb9));
        return Some(Color::rgb(0xffffff));
    }
    c.stock_editor?;
    outlined(c, r, radius, accent, Color::rgb(0x2b3340));
    Some(Color::rgb(0xf2f2f2))
}

/// The Normal / Advanced tabs used by the stock effects.
pub fn editor_mode_tab(c: &mut Canvas, r: Rect, label: &str, active: bool) {
    let ink = if c.aero_editor() || c.ml_clear || c.smooth_editor() || c.stock_editor.is_some() {
        choice_button(c, r, active, brand::MAIN, State::default())
    } else {
        plug_panel(c, r);
        if active { brand::MAIN } else { plug::DIM }
    };
    c.text_center(Font::new(12).bold(), r, ink, label);
}

/// The page strip of a standalone plugin editor (`r` = the strip row): the chosen page's cell lit lemon. `icon`
/// paints page `i`'s icon centred at (x, y) in the given colour.
#[allow(clippy::too_many_arguments)]
pub fn page_strip(c: &mut Canvas, r: Rect, pages: u8, active: u8, hover: Option<u8>, cell_x: &dyn Fn(u8) -> f32, icon: &mut dyn FnMut(&mut Canvas, u8, f32, f32, Color)) {
    c.fill_rect(r, plug::STRIP);
    c.fill_rect(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), plug::STRIP_LINE);
    for i in 0..pages {
        let x = cell_x(i);
        let cell = Rect::new(x + 4.0, r.y + 5.0, 37.0, r.h - 11.0);
        let on = i == active;
        if c.aero_editor() {
            if on || hover == Some(i) {
                let tint = if on { crate::aero::lime(c) } else { crate::aero::ICE };
                crate::aero::glass(c, cell, tint, 7.);
            }
            icon(c, i, cell.cx(), cell.cy(), os_theme::fl_aero::INK);
            continue;
        }
        if on {
            lit(c, cell, 8.0, false);
        } else if hover == Some(i) {
            c.fill_rrect(cell, 8.0, Color::rgb(0x333333));
        }
        let col = if on { brand::ON_MAIN } else if hover == Some(i) { brand::TEXT } else { plug::DIM };
        icon(c, i, cell.cx(), cell.cy(), col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_theme::Design;

    #[test]
    fn lemon_widgets_paint() {
        let mut c = Canvas::new(220, 140, 1.5).unwrap();
        let t = os_theme::design::palette(Design::Lemon, None);
        assert!(on(&t));
        for st in [State::NORMAL, State::hover(true), State::new(false, true, false), State::new(false, false, true), State::NORMAL.with_disabled(true)] {
            super::super::button(&mut c, &t, Rect::new(2.0, 2.0, 30.0, 33.0), st);
            super::super::led(&mut c, &t, 50.0, 20.0, 6.0, st);
            for look in [KnobLook::Ring, KnobLook::Ball, KnobLook::Row, KnobLook::Mixer { halo: 15.0, arc: true }] {
                super::super::knob(&mut c, &t, 80.0, 30.0, 10.0, 0.3, true, look, st);
            }
            super::super::combo(&mut c, &t, Rect::new(2.0, 60.0, 100.0, 23.0), "All", Font::new(15), st);
            super::super::scrollbar(&mut c, &t, Rect::new(110.0, 2.0, 10.0, 100.0), true, 5.0, 10.0, 40.0, st);
            super::super::fader_handle(&mut c, &t, 150.0, 50.0, st.on, st);
            step(&mut c, &t, Rect::new(160.0, 90.0, 13.0, 19.0), st.on, true, false, st.hover, st.on, t.pill);
            name_button(&mut c, &t, Rect::new(10.0, 100.0, 80.0, 26.0), Some(Color::rgb(0x8040c0)), st.on, st.hover);
        }
        popup(&mut c, &t, Rect::new(120.0, 80.0, 90.0, 50.0));
    }
}
