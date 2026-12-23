// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Playlist window: compact controls, track headers, ruler, markers, clips, overlays and popup menus.
// spec: ui/main-window.md §5–6; ui/playlist.md

mod aero;

use os_model::{AutoMode, Clip, ClipSource, TimeMarker};
use os_ui::kit::lemon as lk;
use os_theme::waves::Waves;
use os_ui::{Color, Font, Rect};

use super::track::{self, Picture};
use super::{resize_zones, rgb, window_body, FrameInfo};
use crate::app::{Action, State, Ui, Win};
use crate::icons::{self, Icon};
use crate::playlist_tracks::Level;
use crate::playlist::{self as pl, Mark, Overlay, PGeom, PickKind, MARKER_H, TITLE_H, TRACKS};
use crate::playlist_grid::{Fine, Line};

/// Default pixels per bar (the zoom is `State::playlist_bar_w`).
pub const BAR_W: f32 = 60.0;

// Clip colours (spec: ui/playlist.md §2).
use os_theme::chrome::Chrome;

const CLIP_BORDER: u32 = 0x353c41;
const TITLE_TOP: u32 = 0x50595e;
/// How much of an automation clip's body covers what lies under it (`clip_paint`).
const AUTO_ALPHA: u8 = 130;
const TITLE_BOTTOM: u32 = 0x3f494d;
const TITLE_TEXT: u32 = 0xd6dfe4;
const SEL_TITLE: u32 = 0x75201f;
const SEL_TEXT: u32 = 0xc29d8f;
const SEL_BODY: u32 = 0x111517;
const MUTED_TITLE: u32 = 0x1e2326;
const MUTED_TEXT: u32 = 0x686e71;
const DEFAULT_BODY: u32 = 0x0d1214;
const NOTE: u32 = 0xa5aeb3;
const WAVE: u32 = 0xb1c7bd;
const CURVE: u32 = 0xd8e0b0;

/// A clip colour in the palette's design: Classic draws the measured value, Lemon its own neutral clip shades with
/// the lemon selection (spec: ui/lemon-design.md §7).
fn cc(t: &os_theme::Palette, v: u32) -> Color {
    if t.style.vintage_2005 {
        return if matches!(v, TITLE_TEXT | MUTED_TEXT | SEL_TEXT) { t.tx(v) } else { t.s(v) };
    }
    if !lk::on(t) {
        return Color::rgb(v);
    }
    use os_theme::design::lemon as brand;
    match v {
        CLIP_BORDER => Color::rgb(0x161617),
        TITLE_TOP | TITLE_BOTTOM => Color::rgb(0x5c5c5c),
        TITLE_TEXT => Color::rgb(0xf2f2f2),
        SEL_TITLE => t.brand_sel(brand::MAIN),
        SEL_TEXT => os_theme::design::ink_on(t.brand_sel(brand::MAIN)),
        SEL_BODY => t.brand_sel(brand::COLORED_DARK),
        MUTED_TITLE => Color::rgb(0x2b2b2b),
        MUTED_TEXT => Color::rgb(0x767676),
        DEFAULT_BODY => Color::rgb(0x1c1c1c),
        NOTE => Color::rgb(0xd6d6d6),
        WAVE => Color::rgb(0xe6e6e6),
        CURVE => t.brand_lit(brand::HIGHLIGHT),
        _ => t.s(v),
    }
}
fn clip_controls(ui: &mut Ui, s: &State, strip: Rect, flush: bool) {
    use crate::playlist_controls::Control as C;
    let attached = crate::attached_mixer::active(s);
    let add = crate::workspace_visibility::shown("visible_playlist-add-instrument");
    let clean = crate::clean_preview::design(s).is_some();
    let y = if s.playlist.controls.shown.is_some() { strip.y + 1. } else { strip.cy() - 9. };
    let add_button = Rect::new(strip.right() - 25., y, 19., 18.);
    let inspector = if clean {
        Rect { x: add_button.x - if add { 22. } else { 0. }, ..add_button }
    } else {
        Rect::new(strip.right() - 49., strip.y + 2., 19., 17.)
    };
    if attached {
        let b = inspector;
        let on=crate::attached_mixer::width(s)>0.;
        let hot=ui.hit(b,Action::Mix(crate::mixer::MHit::AttachedInspector),if on{"Hide inspector; right-click for inspector layout"}else{"Show inspector; right-click for inspector layout"});
        let ink=tool_face(ui,b,on,hot);ui.c.stroke_rrect(b.inset(3.),1.,1.,ink);ui.c.line(b.x+7.,b.y+3.,b.x+7.,b.bottom()-3.,1.,ink);
    }
<<<<<<< HEAD
    let add = crate::workspace_visibility::shown("visible_playlist-add-instrument");
    let menu = crate::workspace_visibility::shown(crate::scoring::TRACKS_MENU) && crate::scoring::tracks_menu_available();
    if s.studio && !attached && s.playlist.controls.shown.is_none() {
        // Two keys at the left edge, over the pictures they add to and hide.
        let mut x = strip.x + 9.;
        for (shown, action, hint) in [
            (add, Action::PlAddInstrument, "Add instrument to the Channel Rack"),
            (menu, Action::PlTimelineTracks, "Show or hide timeline tracks"),
        ] {
            if !shown { continue; }
            let key = Rect::new(x, (strip.cy() - 10.).round(), 28., 20.);
            let plus = action == Action::PlAddInstrument;
            let hot = ui.hit(key, action, hint);
            lk::raised_face(ui.c, key, 5., if hot { ui.t.button_hi } else { ui.t.button });
            let ink = if hot { ui.t.glyph } else { ui.t.text };
            let (cx, cy) = (key.cx(), key.cy());
            if plus {
                ui.c.line(cx - 5., cy, cx + 5., cy, 1.6, ink);
                ui.c.line(cx, cy - 5., cx, cy + 5., 1.6, ink);
            } else {
                for (k, w) in [(-4., 12.), (0., 12.), (4., 7.)] {
                    ui.c.line(cx - 6., cy + k, cx - 6. + w, cy + k, 1.4, ink);
                }
            }
            x = key.right() + 5.;
        }
        return;
    }
||||||| 1e1823b5
    let add = crate::workspace_visibility::shown("visible_playlist-add-instrument");
=======
>>>>>>> ml-new
    if add {
        let button = add_button;
        let hot = ui.hit(button, Action::PlAddInstrument, if crate::attached_mixer::active(s){"Insert instrument and create a routed mixer track"}else{"Add instrument to the Channel Rack"});
        let ink = tool_face(ui, button, false, hot);
        if flush {
            let (x, y) = (button.cx(), button.cy());
            ui.c.line(x - 3.5, y, x + 3.5, y, 1.0, ink);
            ui.c.line(x, y - 3.5, x, y + 3.5, 1.0, ink);
        } else {
            ui.c.text_center(Font::new(14), button, ink, "+");
        }
    }
    let Some(kind) = s.playlist.controls.shown else {
        let right = if attached { inspector.x - 1. } else if add { add_button.x } else { strip.right() };
        let label = Rect::new(strip.x, strip.y, (right - strip.x).max(0.), strip.h);
        let name = if attached { "MIXER TRACKS" } else { "TRACKS" };
        let draw_label = |ui: &mut Ui, bounds: Rect, ink| {
            if clean && attached {
                let left = bounds.x + 6.;
                if let Some((font, height)) = [11, 10, 8].into_iter().map(Font::new).find_map(|font| {
                    let height = ui.c.line_height(font);
                    (ui.c.text_width(font, name) <= bounds.right() - left && height <= bounds.h)
                        .then_some((font, height))
                }) {
                    ui.c.text(font, left, (bounds.cy() - height / 2.).round(), ink, name);
                }
            } else if flush {
                let left = bounds.x + 6.0;
                let text = Rect::new(left, bounds.y, (bounds.right() - left).max(0.0), bounds.h);
                header_name(ui.c, text, None, &[11, 10, 9], false, true, ink, name);
            } else {
                ui.c.text_center(Font::new(11), bounds, ink, name);
            }
        };
        if menu {
            let hot = ui.hit(label, Action::PlTimelineTracks, "Show or hide timeline tracks");
            let ink = if hot { ui.t.text } else { ui.t.text_dim };
            let text = Rect::new(label.x, label.y, (label.w - 15.0).max(0.0), label.h);
            draw_label(ui, text, ink);
            let x = label.right() - 9.0;
            let y = label.cy();
            ui.c.line(x - 3.0, y - 1.5, x, y + 1.5, 1.0, ink);
            ui.c.line(x, y + 1.5, x + 3.0, y - 1.5, 1.0, ink);
        } else {
            draw_label(ui, label, ui.t.text_faint);
        }
        return;
    };
    for (i, (k, hint)) in [(PickKind::Audio, "Audio clip controls"), (PickKind::Automation, "Automation editing controls"), (PickKind::Pattern, "Pattern note colors")].into_iter().enumerate() {
        let b = if add { Rect::new(strip.x + 4. + i as f32 * 26., strip.y + 1., 23., 18.) }
            else { Rect::new(strip.x + 8. + i as f32 * 32., strip.y + 1., 26., 18.) };
        let hov = ui.hit(b, Action::PlControl(C::Select(k)), hint);
        let ink = tool_face(ui, b, kind == k, hov);
        clip_kind_icon(ui, k, b.inset(3.0), ink);
    }
    let c = &s.playlist.controls;
    let buttons = match kind {
        PickKind::Pattern => vec![("NOTE", C::NoteColor(0), c.note_color==0, "Color notes by note group"), ("CHAN", C::NoteColor(1), c.note_color==1, "Color notes by parent channel"), ("PAT", C::NoteColor(2), c.note_color==2, "Color notes by parent pattern")],
        PickKind::Automation => vec![("STEP", C::Step, c.step, "Step editing: new points make held steps"), ("SLIDE", C::Slide, c.slide, "Slide editing: moving a point also moves later points")],
        PickKind::Audio => vec![("FADE", C::Fades, c.fades, "Show fade editing controls"), ("ZERO", C::ZeroCrossing, c.zero_crossing, "Check for zero crossing when trimming")],
    };
    for (i, (label, cmd, on, hint)) in buttons.into_iter().enumerate() {
        let b = Rect::new(strip.x + 3.0 + i as f32 * 34.0, strip.y + 21.0, 33.0, 16.0);
        let hov = ui.hit(b, Action::PlControl(cmd), hint);
        let ink = tool_face(ui, b, on, hov);
        ui.c.text_center(Font::condensed(9,4), b, ink, label);
    }
    if kind == PickKind::Audio {
        let b = Rect::new(strip.x+71.0,strip.y+21.0,33.0,16.0);
        let hov=ui.hit(b,Action::PlStretch,"Stretch audio when resizing");
        let ink=tool_face(ui,b,s.playlist.stretch,hov);
        ui.c.text_center(Font::condensed(9,4),b,ink,"STR");
    }
}

fn toolbar(ui: &mut Ui, s: &State, r: Rect) {
    use crate::editor_toolbar::{self as toolbar, Kind, Module};
    use crate::workspace_visibility::shown;
    use pl::PlTool;

    let t = ui.t;
    let kind = Kind::Playlist;
    let language = crate::prefs::language::Language::current();
    let lead=if s.ml_smooth && r.w>490. {70.}else{0.};
    if lead>0. {
        icons::draw(ui.c,Icon::Playlist,Rect::new(r.x+7.,r.y+5.,13.,13.),t.text_dim);
        let label = language.text("Tracks");
        let font = ui.c.fit_font(Font::new(12).bold(), label, lead - 29.0);
        ui.c.text_clip(font, r.x + 25.0, r.y + 3.0, lead - 29.0, t.text, label);
        ui.c.fill_cell(Rect::new(r.x+lead-2.,r.y+4.,1.,15.),t.window_border);
    }
    let wide = aero::expanded(s, r);
    let bounds = if wide {
        aero::bar(ui, r)
    } else {
        let reserve = if s.fl_aero { 72. + super::WINDOW_DETACH_OFFSET } else { 72. };
        Rect::new(r.x + 4.0 + lead, r.y + 2.0, (r.w - reserve - lead).max(0.0), 18.0)
    };
    let arr = pl::arrangement_name(s);
    let font = super::standard::title(t, if wide { Font::new(15).bold() } else { Font::new(12) });
    let arr = if wide { format!("{} - {arr}", language.text("Playlist")) } else { arr };
    let arr_width = if wide {
        (ui.c.text_width(font, &arr) + 32.).clamp(186., 310.)
    } else {
        (ui.c.text_width(font, &arr) + 23.).clamp(28., 180.)
    };
    let solo = s.playlist.header_selection.iter().copied().min().filter(|_| {
        s.playlist.header_selection.len() > 1 && shown(pl::SOLO_BUTTON_VISIBILITY)
    });
    let stretch = shown("visible_playlist-stretch");
    let comp = shown("visible_playlist-comp");
    let arranger = shown(crate::arranger::VISIBLE);
    let clips = shown("visible_playlist-clips");
    let full_width = |module| match module {
        Module::Menu if wide => 32.,
        Module::EditTools if wide => if stretch { 208. } else { 166. },
        Module::Snap if wide => 114.,
        Module::Comp if wide && comp => 66.,
        Module::Arranger if wide && arranger => 94.,
        Module::Clips if wide && clips => 72.,
        Module::Solo if wide && solo.is_some() => 56.,
        Module::Menu if s.ml_smooth => 44.,
        Module::Snap if s.ml_smooth => 76.,
        Module::Menu | Module::Snap => 18.0,
        Module::Comp if comp => 49.0,
        Module::Arranger if arranger => if s.graphite { 80.0 } else { 61.0 },
        Module::Clips if clips => 47.0,
        Module::Arrangement => arr_width,
        Module::EditTools => if stretch { 108.0 } else { 86.0 },
        Module::Solo if solo.is_some() => 44.0,
        _ => 0.0,
    };
    let compact = toolbar::row_width(s, kind, 6.0, full_width) > toolbar::capacity(s, kind, bounds);
    let width = |module| {
        let full = full_width(module);
        if !compact || full == 0.0 { return full; }
        match module {
            Module::Snap if wide => 34.,
            Module::Comp | Module::Arranger if wide => 34.,
            Module::Clips if wide => 62.,
            Module::EditTools if wide => if stretch { 158. } else { 126. },
            Module::Arrangement if wide => 150.,
            Module::Comp | Module::Arranger => 24.0,
            Module::Clips => 36.0,
            Module::Arrangement => full.min(58.0),
            Module::EditTools => if stretch { 98.0 } else { 78.0 },
            _ => full,
        }
    };

    let gap = if compact { 4.0 } else { 6.0 };
    toolbar::paint(ui, s, kind, bounds, gap, width, |ui, module, b| {
        match module {
            Module::Menu | Module::Snap => {
                let (icon, action, hint) = if module == Module::Menu {
                    (Icon::ArrowRight, Action::PlOptions, language.text("Playlist options").into())
                } else {
                    (Icon::Magnet, Action::PlSnap, format!("{}: {}", language.text("Snap"), language.text(s.playlist.snap.label())))
                };
                let hot = ui.hit(b, action, hint);
                if wide {
                    if module == Module::Menu {
                        aero::tool(ui, b, Icon::Playlist, true, hot);
                    } else if compact {
                        aero::tool(ui, b, icon, false, hot);
                    } else {
                        let label = format!("{}: {}", language.text("Snap"), language.text(s.playlist.snap.label()));
                        aero::dropdown(ui, b, Font::new(13).bold(), &label, hot);
                    }
                } else if s.ml_smooth {
                    let label = if module == Module::Menu {
                        language.text("Edit").to_string()
                    } else {
                        format!("{}: {}", language.text("Snap"), language.text(s.playlist.snap.label()))
                    };
                    if hot {ui.c.fill_rrect(b,3.,t.button_hi);}
                    ui.c.text_clip(Font::new(11),b.x+4.,b.y+2.,b.w-14.,t.text,&label);
                    icons::draw(ui.c,Icon::ArrowDown,Rect::new(b.right()-10.,b.cy()-3.,7.,6.),t.text_dim);
                } else {icons::draw(ui.c, icon, b, Chrome::PlaylistBarInk.or(t, if hot { t.glyph } else { t.text }));}
            }
            Module::Comp | Module::Arranger => {
                let active = module == Module::Comp && s.playlist.tool == PlTool::Comp;
                let (label, icon, action, hint) = if module == Module::Comp {
                    ("COMP", Icon::Blend, Action::PlTool(if active { PlTool::Paint } else { PlTool::Comp }),
                        if active { "Comping mode: on (G); click to exit" } else { "Comping mode: off (G); click to enable" })
                } else {
                    ("ARRANGER", Icon::Playlist, Action::PlArranger, "Open ML Arranger")
                };
                let hot = ui.hit(b, action, hint);
                if wide && compact {
                    aero::tool(ui, b, icon, active, hot);
                } else if wide {
                    let ink = aero::face(ui, b, active, hot);
                    let label = language.text(label);
                    let font = ui.c.fit_font(Font::new(12).bold(), label, b.w - 8.);
                    ui.c.text_center(font, b, ink, label);
                } else if compact {
                    let ink = tool_face(ui, b, active, hot);
                    icons::draw(ui.c, icon, Rect::new(b.cx() - 8.0, b.y + 1.0, 16.0, 16.0), ink);
                } else {
                    labeled_tool(ui, b, language.text(label), icon, active, hot);
                }
            }
            Module::Clips | Module::Arrangement => {
                let (label, action, hint) = if module == Module::Clips {
                    (language.text("Clips"), Action::PlClips, language.text("Clips: patterns, audio clips and automation clips").into())
                } else {
                    (arr.as_str(), Action::PlArrangement, format!("Arrangement: {arr}"))
                };
                let hot = ui.hit(b, action, hint);
                if wide {
                    let font = if module == Module::Arrangement { font } else { Font::new(13).bold() };
                    aero::dropdown(ui, b, font, label, hot);
                    return;
                }
                let ink = tool_face(ui, b, false, hot);
                if module == Module::Arrangement && t.appearance.custom.title_size.is_some() {
                    let y = b.cy() - ui.c.line_height(font) * 0.5;
                    ui.c.push_clip(b);
                    ui.c.text_clip(font, b.x + 3., y, b.w - 13., ink, label);
                    ui.c.pop_clip();
                } else {
                    ui.c.text_clip(Font::new(12), b.x + 3.0, b.y + 1.0, b.w - 13.0, ink, label);
                }
                let (x, y) = (b.right() - 6.0, b.cy());
                ui.c.fill_polygon(&[(x-3.,y-1.),(x+3.,y-1.),(x,y+2.)], ink);
            }
            Module::EditTools => {
                let button = (b.w + 2.) / if stretch { 5. } else { 4. } - 2.;
                for (i, (tool, icon, vintage)) in [
                    (PlTool::Draw, Icon::Pencil, None),
                    (PlTool::Paint, Icon::Brush, Some(26)),
                    (PlTool::Slice, Icon::Slice, Some(40)),
                    (PlTool::Select, Icon::Select, Some(32)),
                ].into_iter().enumerate() {
                    let hit = Rect::new(b.x + i as f32 * (button + 2.0), b.y, button, b.h);
                    let hot = ui.hit(hit, Action::PlTool(tool), language.text(tool.hint()));
                    let active = s.playlist.tool == tool;
                    if wide {
                        aero::tool(ui, hit, icon, active, hot);
                    } else if !(s.vintage_2005 && vintage.is_some_and(|frame|
                        crate::vintage_skin::native(ui.c, "EETools", frame + usize::from(active || hot), hit.x + 1.0, hit.y)))
                    {
                        let ink = tool_face(ui, hit, active, hot);
                        icons::draw(ui.c, icon, hit.inset(2.0), ink);
                    }
                }
                if stretch {
                    let hit = Rect::new(b.x + 4.0 * (button + 2.0), b.y, button, b.h);
                    let hot = ui.hit(hit, Action::PlStretch, "Stretch (Shift+M): drag a clip edge to stretch its contents");
                    if wide {
                        aero::tool(ui, hit, Icon::StretchBand, s.playlist.stretch, hot);
                        return;
                    }
                    let ink = tool_face(ui, hit, s.playlist.stretch, hot);
                    icons::draw(ui.c, Icon::StretchBand, hit.inset(2.0), ink);
                }
            }
            Module::Solo => {
                let Some(target) = solo else { return };
                let hot = ui.hit(b, Action::PlSoloSelection(target), "Solo selected Playlist tracks");
                let active = s.playlist.solo.as_ref().is_some_and(|(row, _)| s.playlist.header_selection.contains(row));
                let ink = if wide { aero::face(ui, b, active, hot) } else { tool_face(ui, b, active, hot) };
                ui.c.text_center(Font::new(11), b, ink, language.text("Solo"));
            }
            _ => {}
        }
    });

    if shown(pl::PROJECT_NAME_VISIBILITY) && !s.editor_toolbars.editing(kind) {
        let x = bounds.x + toolbar::row_width(s, kind, gap, width) + 16.0;
        let area = Rect::new(x, bounds.y, bounds.right() - x, bounds.h);
        if area.w >= 56.0 {
            // Save As changes the filename while preserving the separately editable Song Info title.
            let name = s.path.as_deref().and_then(std::path::Path::file_stem)
                .map_or_else(|| "Untitled".into(), |stem| stem.to_string_lossy());
            let name = name.replace(['\n', '\r'], " ");
            ui.hit(area, Action::WinDrag(Win::Playlist), format!("Project name: {name}"));
            ui.c.text_clip(Font::new(12), area.x, area.cy() - 8.0, area.w, t.text, &name);
        }
    }
}

pub fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    let t = ui.t;
    window_body(ui, r);
    let outer = r;
    let title = "";
    // The grid covers most of the window and is painted all over (rows and gaps): the frame skips it.
    let (fr, fc) = super::frame_rects(s, Win::Playlist, r);
    let cover = grid_rect(s, fr, fc);
    ui.c.set_cover((fr.h >= 2.0 * crate::app::TITLE_H).then_some(cover));
    let (r, client) = super::framed(ui, s, Win::Playlist, r, &title, 208.0, !aero::expanded(s, fr));
    ui.c.set_cover(None);
    let grid = grid_rect(s, r, client);
    let client = aero::client(s, r, client);
    let flush_header = flush_header(s);
    if flush_header {
        let pixel = 1.0 / ui.c.scale;
        ui.c.fill_cell(Rect::new(r.x, client.y - pixel, r.w, pixel), Chrome::PlaylistBar.or(t, t.window_title));
    }
    toolbar(ui, s, r);
    if r.h < 2.0 * crate::app::TITLE_H {
        return; // collapsed to the title bar
    }

    // Track-header strip: add button and the NOTE / CHAN / PAT filters.
    let pick_w=crate::clip_picker::width(s,r);
    if pick_w>0. {
        let pane=Rect::new(r.x+4.,client.y+2.,pick_w-6.,(r.bottom()-client.y-4.).max(0.));
        // Grid-only damage must not enumerate the clip sources and all their
        // uses again. Include the resize handle just beyond the panel.
        ui.part(crate::app::Seg::PlPicker, pane.outset(6.), |ui| {
            ui.c.fill_rect(pane,t.track_header);
            super::panel_outline(ui.c,pane,t.track_header.mix(t.text_dim,130./255.));
            if crate::workspace_visibility::shown(crate::clip_picker::RESIZE_VISIBILITY) {
                let splitter = Rect::new(pane.right() - 1.0, pane.y, 6.0, pane.h);
                let hot = ui.hit(splitter, Action::PlPickResize, "Drag to resize the Clip Picker");
                ui.c.fill_rect(Rect::new(splitter.cx(), splitter.cy() - 12.0, 2.0, 24.0),
                    if hot { t.accent } else { t.text_dim.with_alpha(130) });
            }
            let language = crate::prefs::language::Language::current();
            for (i, (kind, label)) in [
                (PickKind::Pattern, "Pattern clips"),
                (PickKind::Audio, "Audio clips"),
                (PickKind::Automation, "Automation clips"),
            ].into_iter().enumerate() {
                let b=Rect::new(pane.x+4.+i as f32*((pane.w-8.)/3.),pane.y+4.,(pane.w-8.)/3.-2.,24.);
                let hot = ui.hit(b, Action::PlPickTab(kind), language.text(label));
                let ink=tool_face(ui,b,s.playlist.picker==kind,hot);
                clip_kind_icon(ui, kind, b.inset(4.0), ink);
            }
            let picker = &s.playlist.picker_ui;
            let filtered = s.playlist.picker != PickKind::Automation
                && crate::workspace_visibility::shown(crate::clip_picker::FILTER_VISIBILITY);
            let mut list_top = pane.y + 32.0;
            let preview = crate::workspace_visibility::shown("visible_playlist-picker-preview")
                && s.playlist.picker != PickKind::Automation;
            let looping = crate::clip_picker::looping();
            if preview && crate::workspace_visibility::shown(crate::clip_picker::LOOP_VISIBILITY) {
                let button = Rect::new(pane.x + 4.0, list_top, pane.w - 8.0, 19.0);
                let hover = ui.hit(button, Action::PlPickLoop, "Toggle looping for Clip Picker previews");
                let ink = tool_face(ui, button, looping, hover);
                let label = language.text(if looping { "Loop: On" } else { "Loop: Off" });
                let font = ui.c.fit_font(Font::new(11), label, button.w - 4.0);
                ui.c.text_center(font, button, ink, label);
                list_top += 23.0;
            }
            if filtered && pane.bottom() >= list_top + 24.0 {
                let width = (pane.w - 8.0) / 3.0;
                for (i, (usage, label)) in crate::clip_picker::Usage::OPTIONS.into_iter().enumerate() {
                    let button = Rect::new(pane.x + 4.0 + i as f32 * width, list_top, width - 2.0, 19.0);
                    let hover = ui.hit(button, Action::PlPickUsage(usage), format!("{label} clips in this arrangement"));
                    let ink = tool_face(ui, button, picker.usage[s.playlist.picker as usize] == usage, hover);
                    let label = language.text(label);
                    let font = ui.c.fit_font(Font::new(11), label, button.w - 4.0);
                    ui.c.text_center(font, button, ink, label);
                }
                list_top += 23.0;
            }
            let list = Rect::new(pane.x + 4.0, list_top, pane.w - 8.0, (pane.bottom() - list_top - 4.0).max(0.0));
            ui.hit(list, Action::PlPickList, "Clip sources");
            let rows = crate::clip_picker::rows(s);
            let pitch = s.playlist.pick_row();
            let total = rows.items.len() as f32 * pitch;
            let offset = s.playlist.pick_scroll.min((total - list.h).max(0.0));
            let list = if total > list.h {
                super::scrollbar(ui, Rect::new(list.right() - 10.0, list.y, 10.0, list.h), true, offset, list.h, total, crate::app::Scroll::PlPick);
                Rect::new(list.x, list.y, list.w - 10.0, list.h)
            } else { list };
            let show_colors = crate::workspace_visibility::shown(crate::clip_picker::COLOR_VISIBILITY);
            let name_inset = if show_colors { 10.0 } else { 5.0 };
            ui.c.push_clip(list);
            for (i, &src) in rows.items.iter().enumerate() {
                let row = Rect::new(list.x, list.y + i as f32 * pitch - offset, list.w, pitch - 2.0);
                let visible = row.intersect(&list);
                if visible.is_empty() { continue; }
                let name = pl::source_name(s, src);
                let hover = ui.hit(visible, Action::PlPick(src), name.clone());
                let selected = picker.selected.contains(&src) || (picker.selected.is_empty() && pl::source(s) == src);
                let ink = tool_face(ui, row, selected, hover);
                if show_colors {
                    let assigned = rows.color(s, src).map(rgb);
                    let swatch = if t.style.neon_3036 { os_ui::kit::neon_track_ink(assigned, t.note_top) }
                        else { assigned.unwrap_or(cc(t, TITLE_TOP)) };
                    ui.c.fill_rect(Rect::new(row.x + 2.0, row.y + 2.0, 4.0, row.h - 4.0), swatch);
                }
                let mut left = row.x + name_inset;
                let mut right = row.right() - if preview { 28.0 } else { 5.0 };
                if let Some(children) = rows.groups.get(&src) {
                    let open = rows.expanded(s, src);
                    let arrow = Rect::new(left - 2., row.y, 18., row.h);
                    let label = if open { "Collapse" } else { "Expand" };
                    let hot = ui.hit(arrow.intersect(&list), Action::PlPickGroup(src),
                        format!("{label} {} derived clips · {name}", children.len()));
                    let (x, y) = (arrow.cx(), arrow.cy());
                    let tri = if open {
                        [(x - 4.5, y - 2.5), (x + 4.5, y - 2.5), (x, y + 3.)]
                    } else {
                        [(x - 2.5, y - 4.5), (x + 3., y), (x - 2.5, y + 4.5)]
                    };
                    let current = !open && children.contains(&pl::source(s));
                    let accent = if (current || hot) && !selected { t.accent } else { ink };
                    ui.c.fill_polygon(&tri, accent);
                    left += 17.;
                    let count = children.len().to_string();
                    let w = 9. + 6. * count.len() as f32;
                    let badge = Rect::new(right - w, y - 7., w, 14.);
                    ui.c.fill_rrect(badge, 4., accent.with_alpha(30));
                    ui.c.text_center(Font::new(10).bold(), badge, accent, &count);
                    right -= w + 3.;
                } else if rows.children.contains(&src) {
                    // Indent the child without reducing its preview hit area.
                    ui.c.fill_rect(Rect::new(left + 6., row.y, 1., row.h * 0.5), ink.with_alpha(100));
                    ui.c.fill_rect(Rect::new(left + 6., row.cy(), 8., 1.), ink.with_alpha(100));
                    left += 20.;
                }
                ui.c.text_clip(Font::new(12), left, row.y + 4.0, (right - left).max(0.), ink, &name);
                if preview {
                    let button = Rect::new(row.right() - 25.0, row.y + 2.0, 22.0, (row.h - 4.0).max(8.0));
                    let playing = picker.playing(src);
                    let hot = ui.hit(button.intersect(&list), Action::PlPickPreview(src),
                        if playing { "Stop this preview" } else if looping { "Preview this clip (loop)" } else { "Preview this clip once" });
                    let ink = tool_face(ui, button, playing, hot);
                    if playing {
                        ui.c.fill_rect(Rect::new(button.cx() - 4.0, button.cy() - 4.0, 8.0, 8.0), ink);
                    } else {
                        ui.c.fill_polygon(&[(button.cx() - 3.0, button.cy() - 5.0),
                            (button.cx() + 5.0, button.cy()), (button.cx() - 3.0, button.cy() + 5.0)], ink);
                    }
                }
            }
            let insert_y = match picker.destination {
                Some(crate::clip_picker::Destination::Row(_, after, row)) => Some(if after { row.bottom() } else { row.y }),
                Some(crate::clip_picker::Destination::End) => Some((list.y + total - offset).min(list.bottom() - 2.0)),
                _ => None,
            };
            if let Some(y) = insert_y {
                ui.c.fill_rect(Rect::new(list.x, y, list.w, 2.0), t.accent);
            }
            ui.c.pop_clip();
        });
    }
    let inspector_w = crate::attached_mixer::width(s);
    let sidebar_x = r.x + pick_w;
    if inspector_w > 0.0 {
        let inspector = Rect::new(sidebar_x + 2.0, client.y + 2.0, inspector_w, (r.bottom() - client.y - 4.0).max(0.0));
        ui.c.fill_cell(Rect::span(sidebar_x, inspector.right(), client.y, r.bottom()), if s.ml_smooth { t.inspector_panel } else { t.track_header });
        super::mixer::attached_inspector(ui, s, inspector, f.active_knob);

        // Join the toolbar seam to the side divider without painting into the track headers.
        let scale = ui.c.scale;
        let pixel = 1.0 / scale;
        let top = (client.y * scale).round() / scale;
        let right = (inspector.right() * scale).round() / scale;
        let seam = t.track_header.mix(t.text_dim, 0.24);
        ui.c.fill_cell(Rect::new(sidebar_x, top, right - sidebar_x, pixel), seam);
        ui.c.fill_cell(Rect::new(right - pixel, top, pixel, (r.bottom() - top).max(0.0)), seam);
    }
    let heads = header_bounds(s, r, grid);
    let extra = header_left_extension(s, r);
    let strip = if flush_header {
        Rect::new(heads.x, client.y, heads.w, grid.y - client.y)
    } else {
        Rect::new(sidebar_x + inspector_w + 2.0 - extra, client.y + 1.0, header_width(s) + 10.0 + extra, 38.0)
    };
    if flush_header {
        ui.c.fill_cell(strip, t.track_header);
    } else if super::lemon(ui) {
        ui.c.fill_rrect(strip, lk::r_btn(t), t.track_header);
    } else {
        ui.c.fill_rect_gradient(strip, t.track_header.shade(0.05), t.track_header.shade(-0.03), 0.0);
    }
    clip_controls(ui, s, strip, flush_header);

    // Arrangement geometry.
<<<<<<< HEAD
    let (head_x, head_w) = heads_span(s, r);
    let grid = grid_rect(s, r, client);
||||||| 1e1823b5
    let head_x = r.x + pick_w + crate::attached_mixer::width(s) + 7.0 - extra;
    let head_w = header_width(s) + extra;
    let grid = grid_rect(s, r, client);
=======
    let (head_x, head_w) = (heads.x, heads.w);
>>>>>>> ml-new
    debug_assert_eq!(grid, cover);
    let (grid_x, grid_y, grid_w) = (grid.x, grid.y, grid.w);
    let has_markers = !pl::markers(s).is_empty();
    let lane_y = client.y + 42.0;
    let g = PGeom::new(s, grid);
    let (sx, sy) = s.playlist_scroll;
    let bar_w = s.playlist_bar_w;
    // The zoom counts in four quarter notes (`bar_t`), whatever the time signature; the song's extent is counted in
    // the project's bars.
    let bar_t = (g.ppq * 4) as f32;
    let proj_bar = s.project.bar_ticks() as f32;

    // The overview, thumb and drag limit use the same time span.
    let last = pl::clips(s).iter().map(|c| c.end() as f32 / proj_bar)
        .fold(crate::scoring::timeline_end(s) as f32 / proj_bar, f32::max);
    let adaptive = crate::elastic_scroll::adaptive(crate::app::Scroll::PlaylistX);
    let bars = if adaptive { last.ceil().max(grid_w / bar_w) }
        else { (last.ceil() + 16.0).max(100.0).max((sx + grid_w) / bar_w) };
    let bars = bars * proj_bar / bar_t;
    let (_, vbar) = bar_sizes();
    let over = overview_rect(s, grid);
    let mut span = bars * bar_w;
    if let Some((arrangement, right)) = s.playlist.placement_room
        && arrangement == s.project.arrangement_index()
    {
        let reserved = right * bar_w;
        span = span.max(if adaptive { crate::elastic_scroll::span_for_scroll(over.w, reserved) } else { reserved + grid_w });
    }
    let overview_ticks = span / bar_w * bar_t;
    super::scrollbar(ui, over, false, sx, grid_w, span, crate::app::Scroll::PlaylistX);
    if let Some(face) = Chrome::PlaylistRail.get(t) {
        ui.c.fill_rect(over, face);
    }
    if t.style.vintage_2005 {
        crate::vintage::recess(ui.c, over, Color::rgb(0x252e33));
    }
    // High visibility: two lighter edges at the top and bottom of the track, around the thumb (spec:
    // ui/settings-choices.md "Display: PPI ruler, Force refreshes, Thick lines, High visibility").
    if crate::high_visibility::on() && over.h >= 6.0 {
        for (i, hex) in crate::high_visibility::PLAYLIST_EDGES.into_iter().enumerate() {
            let k = i as f32;
            ui.c.fill_rect(Rect::new(over.x, over.y + k, over.w, 1.0), t.s(hex));
            ui.c.fill_rect(Rect::new(over.x, over.bottom() - 1.0 - k, over.w, 1.0), t.s(hex));
        }
    }
    let show_map = crate::workspace_visibility::shown("visible_playlist-map");
    if crate::prefs::index(&crate::prefs::PLAYLIST_SCROLLBAR_STYLE) == 0 {
        let (offset,width)=if adaptive {
            let (at,w,_)=crate::elastic_scroll::horizontal(over.w,sx,grid_w,span);(at,w)
        } else {let (at,w)=os_ui::kit::thumb(over.w,sx,grid_w,span);crate::elastic_scroll::thumb(&ui.elastic,crate::app::Scroll::PlaylistX,at,w)};
        let window = Rect::new(over.x + offset, over.y + 1.0, width, over.h - 2.0);
        if t.style.vintage_2005 {
            crate::vintage::metal(ui.c, window, Color::rgb(0x65767e));
        } else {
            let thumb = Chrome::PlaylistThumb.or(t, if s.studio { t.text_faint } else { t.text_dim.mix(t.main(), 0.32) });
            ui.c.fill_rrect(window, 2.0, thumb.with_alpha(if show_map { 140 } else { 255 }));
        }
        if show_map {
            let map = Rect::new(over.x + 1.0, over.y + 2.0, over.w - 2.0, over.h - 4.0);
            overview(ui, s, &g.rows, map, overview_ticks, true);
        }
        let edge = if t.style.vintage_2005 {
            Color::rgb(0xb0c2ca)
        } else {
            let edge = if s.studio { t.text_dim } else { t.text.mix(t.main(), 0.40) };
            Chrome::PlaylistThumbEdge.or(t, Chrome::PlaylistThumb.or(t, edge)).with_alpha(255)
        };
        for y in [window.y, window.bottom() - 1.0] {
            ui.c.fill_rect(Rect::new(window.x, y, window.w, 1.0), edge);
        }
    } else {
        // Keep clips and markers out of the thumb's lane, even when the arrangement fills the map.
        let rail_h = if show_map { (over.h * 0.42).floor() } else { over.h - 2.0 };
        let rail = Rect::new(over.x, over.y + 1.0, over.w, rail_h);
        ui.c.fill_rect(rail, Chrome::PlaylistRail.or(t, if s.studio { t.scrollbar.with_alpha(255) } else { Color::rgb(0x22282d) }));
        let (offset,width)=if adaptive {
            let (at,w,_)=crate::elastic_scroll::horizontal(rail.w,sx,grid_w,span);(at,w)
        } else {let (at,w)=os_ui::kit::thumb(rail.w,sx,grid_w,span);crate::elastic_scroll::thumb(&ui.elastic,crate::app::Scroll::PlaylistX,at,w)};
        let thumb = Rect::new(rail.x + offset, rail.y, width, rail.h);
        let face = if t.style.vintage_2005 { Color::rgb(0xb8c8cf) } else { Chrome::PlaylistThumb.or(t, if s.studio { t.text_faint } else { Color::rgb(0x7ac4ff) }) };
        if t.style.vintage_2005 {
            ui.c.fill_rect_gradient(thumb, face.shade(0.16), face.shade(-0.16), 0.0);
        } else {
            ui.c.fill_rrect(thumb, if s.studio { thumb.h / 2.0 } else { 1.5 }, face);
            if let Some(edge) = Chrome::PlaylistThumbEdge.get(t) {
                ui.c.stroke_rrect(thumb.inset(0.5), 1.0, 1.0, edge);
            }
        }
        if show_map {
            let y = rail.bottom() + 1.0;
            let map = Rect::new(over.x + 1.0, y, over.w - 2.0, over.bottom() - y - 1.0);
            overview(ui, s, &g.rows, map, overview_ticks, false);
        }
    }
    let ruler = ruler_rect(s, grid);
    ruler_paint(ui, s, &g, ruler, f);
    ui.c.fill_rect(Rect::new(grid_x + grid_w + 4.0, client.y + 1.0, vbar, client.h), t.scrollbar);
    let vtrack = Rect::new(grid_x + grid_w + 4.0, grid_y, vbar, (r.bottom() - grid_y).max(0.0));
    super::scrollbar(ui, vtrack, true, sy, vtrack.h, g.rows.scroll_height(), crate::app::Scroll::PlaylistY);
    // The corner above the vertical scrollbar is a direct, discoverable track-height control.
    let zoom = if flush_header {
        Rect::new(vtrack.x, over.y, vbar, ruler.bottom() - over.y)
    } else if s.graphite {
        Rect::new(vtrack.x, ruler.y, vbar, ruler.h)
    } else { Rect::new(vtrack.x-2.,over.y,vbar+2.,(grid.y-over.y-2.).min(24.).max(18.)) };
    let hot=ui.hit(zoom,Action::PlTrackZoom,"Track height: drag up/down or use wheel; right-click or Alt-click resets");
    if flush_header {
        ui.c.fill_cell(zoom, if hot { t.button_hi } else { t.sunken });
        let pixel = 1.0 / ui.c.scale;
        ui.c.fill_cell(Rect::new(zoom.x, zoom.y, pixel, zoom.h), t.splitter);
    } else {
        ui.c.fill_rrect(zoom.inset(1.),3.,if hot{t.button_hi}else{t.button});
    }
    let ink=if hot{t.accent}else{t.text_dim};let x=zoom.cx();let y=zoom.cy();
    ui.c.line(x-4.,y,x+4.,y,1.5,ink);
    ui.c.polyline(&[(x-3.,y-4.),(x,y-7.),(x+3.,y-4.)],1.,ink);
    ui.c.polyline(&[(x-3.,y+4.),(x,y+7.),(x+3.,y+4.)],1.,ink);
    if has_markers {
        markers_paint(ui, s, &g, Rect::new(grid_x, lane_y, grid_w, MARKER_H));
    }

    if pl::regions::height(s)>0. {
        let lane=Rect::new(grid_x,grid.y-crate::scoring::height(s)-pl::regions::height(s),grid_w,pl::regions::height(s));
        ui.c.fill_rect(lane,t.ruler);
        ui.hit(lane,Action::PlRegions,"Regions · Click to select, drag to insert, drag edges to resize, right-click for options");
        ui.c.push_clip(lane);
        for (i,r) in pl::regions::all(s).iter().enumerate(){
            let (left,right)=(g.x_of(r.start as f32),g.x_of(r.end as f32));
            if right<=lane.x || left>=lane.right(){continue;}
            let bounds=Rect::new(left,lane.y+1.,(right-left-1.).max(1.),lane.h-2.);
            let color=Color::rgb(r.color);
            ui.c.fill_rect(bounds,color);
            let ink=if u32::from(color.r)*299+u32::from(color.g)*587+u32::from(color.b)*114>145000{Color::rgb(0)}else{Color::rgb(0xffffff)};
            if s.project.playlist_loop==Some((r.start,r.end)){
                ui.c.stroke_rrect(bounds,0.,1.,ink);
            }
            if bounds.w>14.{
                ui.c.text_clip(Font::new(12),left+5.,lane.y+2.,bounds.w-10.,ink,&format!("{}  {}",i+1,r.name));
            }
        }
        ui.c.pop_clip();
    }

    // Grid background and lines; rows follow the track layout (collapsed groups' members are strips, §6a).
    ui.hit(grid, Action::PlaylistArea, "Playlist");
    let mut visible = Vec::new();
    let mut index = g.rows.rank(g.track_at(grid.y));
    while index < TRACKS {
        let row=g.rows.row(i32::from(index));
        if g.y_of(row)>=grid.bottom() || g.rows.top(row) >= g.rows.total() {break;}
        if g.rows.height(row) > 0.0 { visible.push(row); }
        index += 1;
    }
    let spacing = GridSpacing::new(&g, pl::grid_snap(s));
    let fine = Fine::load(t).map(|style| FineLayout { style, spacing, scale: ui.c.scale });
    let gap_of = |row: u16| {
        let gap: f32 = if g.rows.strip(row) || s.vintage_2005 { 1. } else { 3. };
        gap.min(g.rows.height(row))
    };
    ui.c.push_clip(grid);
    if s.fl_aero { crate::wallpaper::aero(ui); }
    // Begin at the viewport edge. The first row's snapped y can differ from
    // the clip boundary by a device pixel at fractional window positions.
    let mut top = grid.y;
    for &row in &visible {
        let bottom = (g.y_of(row) + g.rows.height(row)).min(grid.bottom());
        let c = if pl::track_on(s, row) { t.grid } else { t.grid.mix(t.grid_gap, 0.5) };
        let c = if g.rows.strip(row) { c.mix(t.grid_gap, 0.5) } else { c };
        let gap_top = if fine.is_some() {
            bottom
        } else {
            (g.y_of(row) + g.rows.height(row) - gap_of(row)).clamp(top, bottom.max(top))
        };
        if s.fl_aero {
            let wash = if !pl::track_on(s,row) { Color::rgb(0x224365).with_alpha(151) }
                else { Color::rgb(0x007dcc).with_alpha(if row%2==0 {55} else {72}) };
            ui.c.fill_rect(Rect::new(grid_x,top,grid_w,bottom-top), wash);
            ui.c.fill_rect(Rect::new(grid_x,top,grid_w,1./ui.c.scale), os_ui::aero::WHITE.with_alpha(136));
            top = bottom.max(top);
            continue;
        }
        ui.c.fill_cell(Rect::new(grid_x, top, grid_w, gap_top - top), c);
        if bottom > gap_top {
            ui.c.fill_cell(Rect::new(grid_x, gap_top, grid_w, bottom - gap_top), t.grid);
        }
        top = bottom.max(top);
    }
    if top < grid.bottom() {
        ui.c.fill_cell(Rect::new(grid_x, top, grid_w, grid.bottom() - top), t.grid_gap);
    }
    let start = pl::start_marker(s);
    if let Some(p) = start {
        let x = g.x_of(p as f32).clamp(grid_x, grid.right());
        ui.c.fill_rect(Rect::span(grid_x, x, grid.y, grid.bottom()), t.s(0x000000).with_alpha(70));
    }
<<<<<<< HEAD
    let bars = pl::Bars::new(s);
    grid_lines(ui, s, &g, &bars, start_bar(&bars, start), pl::grid_snap(s));
    for &row in &visible {
        let (y, h) = (g.y_of(row), g.rows.height(row));
||||||| 1e1823b5
    grid_lines(ui, &g, bar_w, start_bar(&g, start), pl::grid_snap(s));
    for &row in &visible {
        let (y, h) = (g.y_of(row), g.rows.height(row));
=======
    grid_lines(ui, &g, start_bar(&g, start), spacing, fine);
    if let Some(fine) = fine {
        // Include the top edge of the first visible row, even when the row above
        // it was scrolled out and only the lower half of its separator is visible.
        let first = visible.first().map_or_else(
            || grid.y - g.scroll_y + g.rows.total(),
            |&row| g.y_of(row),
        );
        let boundaries = std::iter::once(first)
            .chain(visible.iter().map(|&row| g.y_of(row) + g.rows.height(row)));
        for boundary in boundaries {
            let (top, bottom) = fine.style.track.span(boundary, fine.scale);
            ui.c.fill_cell(Rect::new(grid_x, top, grid_w, bottom - top), fine.style.track.color);
        }
    } else {
>>>>>>> ml-new
        // The gap line at the theme's line strength (spec: ui/flstheme.md §3, PLGridContrast).
<<<<<<< HEAD
        let gap = Rect::new(grid_x, y + h - gap_of(row), grid_w, gap_of(row));
        if s.studio {
            ui.c.fill_rect(Rect::new(gap.x, gap.cy() - 0.5, gap.w, 1.0), t.pl_line(t.grid_gap));
        } else {
            ui.c.fill_rect(gap, t.pl_line(t.grid_gap));
        }
    }
    if s.studio {
        // The selected tracks' lanes stand out as their headers do.
        for &row in visible.iter().filter(|row| s.playlist.header_selection.contains(row)) {
            ui.c.fill_rect(Rect::new(grid_x, g.y_of(row), grid_w, g.rows.height(row) - gap_of(row)), t.glyph.with_alpha(12));
        }
||||||| 1e1823b5
        ui.c.fill_rect(Rect::new(grid_x, y + h - gap_of(row), grid_w, gap_of(row)), t.pl_line(t.grid_gap));
=======
        let color = t.pl_line(if t.style.neon_3036 { t.grid.mix(t.grid_gap, 0.62) } else { t.grid_gap });
        for &row in &visible {
            let bottom = g.y_of(row) + g.rows.height(row);
            let gap = gap_of(row);
            ui.c.fill_rect(Rect::new(grid_x, bottom - gap, grid_w, gap), color);
        }
    }
    let detail = t.appearance.details;
    if let Some(alpha) = detail.rows.or_else(|| detail.enabled("detail_row").then_some(22)) {
        for &row in &visible {
            if row % 2 == 1 {
                let height = (g.rows.height(row) - gap_of(row)).max(0.);
                ui.c.fill_rect(Rect::new(grid_x, g.y_of(row), grid_w, height), t.detail_row.with_alpha(alpha));
            }
        }
>>>>>>> ml-new
    }
    // Time selection (§7).
    if let Some((a, b)) = s.project.playlist_loop {
        let (x0, x1) = (g.x_of(a as f32), g.x_of(b as f32));
        ui.c.fill_rect(Rect::span(x0, x1, grid.y, grid.bottom()), ui.t.tx(0xffffff).with_alpha(18));
        ui.c.fill_rect(Rect::new(x0, grid.y, 1.0, grid.h), t.playhead.with_alpha(90));
        ui.c.fill_rect(Rect::new(x1, grid.y, 1.0, grid.h), t.playhead.with_alpha(90));
    }
    // Clips reaching the painted part of the grid (a scrolled-in strip is a small part, see `App::playlist_scrolled`);
    // a clip draws inside its own rect.
    // Paint the source clips first, automation second regardless of saved clip ordering.
    let brightness = s.playlist_brightness();
    let show_waveforms = crate::workspace_visibility::shown("visible_playlist-waves");
    if let Some(bounds) = ui.c.paint_bounds() {
        let motion = s.playlist_motion.borrow();
        let selected: std::collections::HashSet<_> = s.playlist.sel.iter().copied().collect();
        let clips = pl::clips(s);
        let mut automation = Vec::new();
        // Reject stationary clips before looking up channels or automation
        // lanes. Account for minimum width, paint outset and pixel snapping.
        let bounds = bounds.outset(5. + 1. / ui.c.scale);
        let mut draw = |i: usize, c: &Clip, offset| {
            if let Some(offset) = offset {
                let (at, drawn) = crate::playlist_motion::placement(s, &g, c, offset);
                if ui.c.visible(at.clip_rect(&drawn).outset(2.0)) {
                    clip_paint(ui, s, &at, i, &drawn, selected.contains(&i), brightness, show_waveforms, fine);
                }
            } else if ui.c.visible(g.clip_rect(c).outset(2.0)) {
                clip_paint(ui, s, &g, i, c, selected.contains(&i), brightness, show_waveforms, fine);
            }
        };
        for (i, c) in clips.iter().enumerate() {
            if pl::compound::is_collapsed(s, c) { continue; }
            let offset = motion.offset(s.project.current_arrangement, clips.len(), i);
            if offset.is_none() && (g.x64(f64::from(c.position)) as f32 > bounds.right()
                || (g.x64(f64::from(c.position) + f64::from(c.length)) as f32) < bounds.x)
            {
                continue;
            }
            if pl::source_kind(s, c.source) == PickKind::Automation {
                automation.push((i, c, offset));
            } else {
                draw(i, c, offset);
            }
        }
        for (i, c, offset) in automation { draw(i, c, offset); }
        for block in pl::compound::blocks(s, &g) {
            let r = block.rect;
            if !ui.c.visible(r) { continue; }
            let selected = selected.contains(&block.primary);
            let mute = block.parts.iter().all(|clip| clip.muted || !pl::track_on(s, clip.track));
            let accent = if mute { t.text_dim } else { t.accent };
            let face = t.grid.mix(accent, if selected { 0.45 } else { 0.23 });
            ui.c.push_clip(r.intersect(&grid));
            ui.c.fill_rrect(r, 2.0, face);
            ui.c.stroke_rrect(r, 2.0, 1.0, accent);
            if r.w > 16.0 && r.h > 13.0 {
                let title = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, 13.0);
                ui.c.fill_rect(title, accent);
                let ink = os_ui::kit::lemon::ink_on(accent);
                let lock = block.parts.iter().any(|clip| clip.position_locked)
                    && crate::workspace_visibility::shown(pl::CLIP_LOCK_VISIBILITY) && title.w >= 24.0;
                let reserved = if lock { 12.0 } else { 0.0 };
                ui.c.text_clip(Font::new(10).bold(), title.x + 4.0, title.y, title.w - 8.0 - reserved, ink, block.name);
                if lock {
                    draw_padlock(ui.c, title.right() - 7.0, title.cy(), 0.65, ink, true);
                }
            }
            if r.h > 19.0 {
                let first = block.parts.iter().map(|clip| clip.track).min().unwrap_or(0);
                let last = block.parts.iter().map(|clip| clip.track).max().unwrap_or(first);
                let h = ((r.h - 18.0) / f32::from(last - first + 1)).max(1.0);
                for clip in block.parts {
                    let color = match pl::source_kind(s, clip.source) {
                        PickKind::Audio => t.playlist_waveform,
                        PickKind::Pattern => t.note_top,
                        PickKind::Automation => t.accent,
                    };
                    let x = g.x_of(clip.position as f32);
                    let width = (g.x_of(clip.end() as f32) - x).max(1.0);
                    let y = r.y + 15.0 + f32::from(clip.track - first) * h;
                    ui.c.fill_rect(Rect::new(x, y, width, (h - 1.0).max(1.0)), color.with_alpha(if clip.muted { 100 } else { 200 }));
                }
            }
            ui.c.pop_clip();
        }
    }
    stack_edges(ui, s, &g, grid);
    crate::drop_preview::paint(ui,s,&g);
    for (index, live) in s.mixer.recording.live.iter().enumerate() {
        if !visible.contains(&live.row) { continue; }
        ui.live(crate::app::Live::RecordingWave,
            Rect::new(grid.x, g.y_of(live.row), grid.w, g.rows.height(live.row)).intersect(&grid));
        if live.length == 0 { continue; }
        let x=g.x_of(live.start as f32);
        let right=g.x_of(live.start.saturating_add(live.length) as f32);
        let r=Rect::new(x,g.y_of(live.row),(right-x).max(3.),(g.rows.height(live.row)-3.).max(1.));
        let color=live.color.map(rgb).unwrap_or(t.accent);
        let face = color.shade(-0.25);
        ui.c.fill_rect(r, face);
        let header = if r.h >= 24.0 { 14.0 } else { 0.0 };
        if show_waveforms && let Some(wave) = s.mixer.recording.waves.get(index) {
            let body = Rect::new(r.x + 1.0, r.y + header + 1.0, (r.w - 2.0).max(0.0), (r.h - header - 2.0).max(0.0));
            let ink = os_theme::fl::readable(t.playlist_waveform, face, 0.45);
            paint_recording_wave(ui.c, wave, body, grid, x, g.ppt, ink);
        }
        ui.c.stroke_rrect(r,2.,1.2,t.h(0xff5252));
        if header > 0.0 {
            ui.c.text_clip(Font::new(12),r.x+4.,r.y+1.,(r.w-8.).max(0.),t.text,&format!("REC - {}",live.name));
        }
    }
    crate::vocal::paint(ui,s,&g);
    ui.clip_hit_rows(g.grid, |ui| crate::warp::inline(ui,s,&g));
    // Overlays.
    match s.playlist.overlay {
        Some(Overlay::Comp{clip,a,b}) => {
            if let Some(c)=pl::clips(s).get(clip) {
                let bounds=g.clip_rect(c);
                let rect=Rect::new(g.x_of(a as f32),bounds.y,(g.x_of(b as f32)-g.x_of(a as f32)).max(1.),bounds.h);
                ui.c.fill_rect(rect,ui.t.glyph.with_alpha(50));
                ui.c.stroke_rrect(rect,0.,1.,ui.t.glyph);
            }
        }
        Some(Overlay::Marquee(m)) => {
            let (fill, edge) = if crate::clean_preview::design(s).is_some() {
                (t.accent, t.accent)
            } else {
                (Color::rgb(0xff5050), Color::rgb(0xff6060))
            };
            let (fill, edge) = detail.selection_colors(t, fill, edge, 30);
            ui.c.fill_rect(m, fill);
            ui.c.stroke_rrect(m, 0.0, 1.0, edge);
        }
        Some(Overlay::ZoomBox(m)) => {
            ui.c.fill_rect(m, ui.t.main().with_alpha(65));
            ui.c.stroke_rrect(m, 0.0, 1.5, ui.t.main());
        }
        Some(Overlay::Region(a,b,edge))=>{
            ui.c.fill_rect(Rect::span(g.x_of(a as f32),g.x_of(b as f32),grid.y,grid.bottom()).intersect(&grid),t.accent.with_alpha(45));
            ui.c.fill_rect(Rect::new(g.x_of(edge as f32)-1.,grid.y,2.,grid.h),t.accent);
        }
        Some(Overlay::TrackInsertion(y)) => {
            if crate::workspace_visibility::shown("visible_playlist-track-destination") {
                ui.c.fill_rect(Rect::new(grid.x, y.clamp(grid.y, grid.bottom() - 2.0), grid.w, 2.0), t.accent);
            }
        }
        Some(Overlay::Slice { tick, t0, t1 }) => {
            let x = g.x_of(tick as f32);
            let (y0,y1)=(g.y_of(t0).min(g.y_of(t1)),(g.y_of(t0)+g.rows.height(t0)).max(g.y_of(t1)+g.rows.height(t1))-3.);
            ui.c.fill_rect(Rect::new(x - 0.5, y0, 1.5, y1 - y0), Color::rgb(0xff7a5a));
        }
        None => {}
    }
    if let Some(crate::clip_picker::Destination::Playlist { track, tick }) = s.playlist.picker_ui.destination {
        let items = crate::clip_picker::selected(s, pl::source(s));
        if let Ok(rows) = pl::picker_drop_rows(s, &g.rows, &items, track, tick) {
            for (row, source) in rows.zip(items) {
                let len = pl::picker_source_len(s, source);
                let ghost = os_model::Clip::new(tick, len, row, source);
                let bounds = g.clip_rect(&ghost);
                let face = fine.map_or(bounds, |layout| layout.clip_rect(&g, &ghost, bounds)).intersect(&grid);
                if !face.is_empty() {
                    ui.c.fill_rect(face, t.accent.with_alpha(65));
                    ui.c.stroke_rrect(face, 1.0, 1.0, t.accent);
                }
            }
        }
    }
    // Playhead.
    if f.playing && f.song {
        let x = g.x64(f.visual_tick) as f32;
        if !f.paused && crate::synthwave::active(s) && x >= grid.x && x <= grid.right()+30. {
            let [accent,_,highlight] = s.neon_colors.inks;
            let energy = s.synthwave.level;
            for (offset,width,alpha) in [(30.,12.,5),(18.,9.,10),(9.,6.,16),(3.,3.,23)] {
                ui.c.fill_rect(Rect::new(x-offset,grid.y,width,grid.h),accent.with_alpha(alpha+energy/24));
            }
            for clip in pl::clips(s).iter().filter(|clip| !clip.muted && f.visual_tick >= f64::from(clip.position)
                && f.visual_tick < f64::from(clip.end()) && pl::track_on(s,clip.track)) {
                let bounds = g.clip_rect(clip);
                let face = fine.map_or(bounds, |layout| layout.clip_rect(&g, clip, bounds)).intersect(&grid);
                if face.is_empty() { continue; }
                let flare = Rect::new(x-22.,face.y+1.,23.,2.).intersect(&face);
                ui.c.fill_rect(flare,highlight.with_alpha(70+energy/2));
                ui.c.fill_rect(Rect::new(x-2.,face.y+2.,3.,(face.h-3.).max(0.)).intersect(&face),accent.with_alpha(52+energy/3));
            }
        }
        let (color, width) = detail.head(t, false, 1.5);
        if s.fl_aero { aero::glow(ui, grid, x, color); }
        ui.c.fill_rect(Rect::new(x, grid.y, width, grid.h), color);
    } else if crate::workspace_visibility::shown("visible_playlist-position-line") {
        let x = g.x64(f64::from(s.playlist.pos)) as f32;
        let (color, width) = detail.head(t, false, 2.0);
        if s.fl_aero { aero::glow(ui, grid, x, color); }
        ui.c.fill_rect(Rect::new(x, grid.y, width, grid.h), color);
    }
    if let Some(edit) = f.clip_adjustment {
        clip_adjustment(ui, s, &g, edit);
    }
    ui.c.pop_clip();

    // Track headers (§6, §6a).
    debug_assert!({
        let p = scroll_parts(s, grid);
        p.ruler == ruler && p.heads == heads && p.lane == has_markers.then(|| Rect::new(grid_x, lane_y, grid_w, MARKER_H))
    });
    ui.c.push_clip(heads);
    let levels = if s.studio && ui.c.visible(heads) { crate::playlist_tracks::levels(s, &visible) } else { Vec::new() };
    if g.rows.can_add {
        let bottom = g.y_of(TRACKS);
        let y = bottom.max(heads.y);
        if y < heads.bottom() {
            ui.c.fill_rect(Rect::new(heads.x, y, heads.w, heads.bottom() - y), t.grid_gap);
        }
        if (g.rows.count == 0 || crate::workspace_visibility::shown("visible_playlist-add-track"))
            && bottom >= heads.y - 1. && bottom < heads.bottom() {
            let button = Rect::new(heads.cx() - 12., bottom + 2., 24., 24.).intersect(&heads);
            let hot = ui.hit(button, Action::PlAddTrack, "Add a Playlist track");
            ui.c.fill_rrect(button.inset(2.), 4., if hot { t.button_hi } else { t.button });
            let ink = if hot { t.accent } else { t.text };
            ui.c.line(button.cx()-5., button.cy(), button.cx()+5., button.cy(), 1.5, ink);
            ui.c.line(button.cx(), button.cy()-5., button.cx(), button.cy()+5., 1.5, ink);
        }
    }
    for (i, &row) in visible.iter().enumerate() {
        if g.rows.folding(row) {
            let clip = Rect::new(head_x, g.y_of(row), head_w, g.rows.height(row)).intersect(&heads);
            ui.c.push_clip(clip);
            ui.clip_live_controls(clip, |ui| header(ui, s, f, &g, row, heads, levels.get(i).copied().flatten()));
            ui.c.pop_clip();
        } else {
            ui.clip_hit_rect(heads, |ui| header(ui, s, f, &g, row, head_x, head_w));
        }
    }
    if s.graphite && let Some(fine) = fine {
        // Extend the same device-pixel separator through the header, including at fractional DPI.
        for &row in &visible {
            let (top, bottom) = fine.style.track.span(g.y_of(row) + g.rows.height(row), fine.scale);
            ui.c.fill_cell(Rect::new(heads.x, top, heads.w, bottom - top), fine.style.track.color);
        }
    }
    if crate::workspace_visibility::shown("visible_playlist-track-destination") {
        if let Some(Overlay::TrackInsertion(y)) = s.playlist.overlay {
            let y = y.clamp(heads.y + 2., heads.bottom() - 3.);
            ui.c.fill_rect(Rect::new(heads.x, y - 1., heads.w, 3.), t.accent);
            ui.c.fill_polygon(&[(heads.x,y-5.),(heads.x+7.,y),(heads.x,y+5.)], t.accent);
        }
        if let Some(row) = s.playlist.drop_folder {
            ui.c.stroke_rrect(Rect::new(heads.x+1.,g.y_of(row)+1.,heads.w-2.,g.rows.height(row)-4.),3.,2.,t.accent);
        }
    }
    ui.c.pop_clip();
    crate::scoring::paint(ui, s, &g, grid.y - crate::scoring::height(s), heads);
    if flush_header && let Some(fine) = fine {
        let line = fine.style.track;
        let height = line.width(fine.scale);
        let bottom = (grid.y * fine.scale).round() / fine.scale;
        ui.c.fill_cell(Rect::new(heads.x, bottom - height, vtrack.right() - heads.x, height), line.color);
        let join = (over.bottom() * fine.scale).round() / fine.scale;
        ui.c.fill_cell(Rect::new(over.x, join - height, over.w, height), line.color);
        let top = (strip.y * fine.scale).round() / fine.scale;
        ui.c.fill_cell(Rect::new(outer.x, top, vtrack.right() - outer.x, height), line.color);
    }
    resize_zones(ui, s, Win::Playlist, outer);
}

fn flush_header(s: &State) -> bool {
    crate::clean_preview::design(s).is_some_and(|design| design.playlist_header_flush)
}

fn marker_lane_y(s: &State, grid: Rect) -> f32 {
    grid.y - crate::scoring::height(s) - pl::regions::height(s) - if pl::markers(s).is_empty() { 0.0 } else { MARKER_H }
}

/// The overview bar above `grid` (a miniature of the clips that is also the horizontal scroll bar, §1).
pub fn overview_rect(s: &State, grid: Rect) -> Rect {
    let (height, right_bar) = bar_sizes();
    let (offset, extra_width) = if flush_header(s) { (42.0, 4.0) }
        else if s.graphite { (41.0, 4.0 + right_bar) }
        else { (41.0, 0.0) };
    Rect::new(grid.x, marker_lane_y(s, grid) - offset, grid.w + extra_width, height)
}

/// The time ruler above `grid`, 3 px under the overview bar: 17 px tall, taller by what thin scroll bars free.
pub fn ruler_rect(s: &State, grid: Rect) -> Rect {
    let o = overview_rect(s, grid);
    if flush_header(s) {
        return Rect::new(o.x, o.bottom(), o.w, marker_lane_y(s, grid) - o.bottom());
    }
    Rect::new(grid.x, o.bottom() + 3.0, grid.w + if s.graphite { 4.0 } else { 0.0 }, 17.0 + 18.0 - o.h)
}

/// Thickness of the overview bar (the horizontal scroll bar) and of the vertical scroll bar: 18 px, or 9 and 10 px
/// with "Small scrollbars in editors" (FL measured 17 → 9 and about 19 → 10 px; spec: ui/settings-choices.md
/// "Miscellaneous").
fn bar_sizes() -> (f32, f32) {
    if super::small_scrollbars() { (9.0, 10.0) } else { (18.0, 18.0) }
}

/// The grid the playlist would paint now: None while it is collapsed to its title bar.
pub fn grid_of(s: &State) -> Option<Rect> {
    let (fr, fc) = super::frame_rects(s, Win::Playlist, s.win_rect(Win::Playlist));
    (fr.h >= 2.0 * crate::app::TITLE_H).then(|| grid_rect(s, fr, fc))
}

/// The parts of a playlist painted with its grid at `grid` that follow the view (`App::playlist_scrolled`): the
/// grid, the ruler and marker lane above it (sideways), the track headers (up and down); and the scroll bars.
pub struct ScrollParts {
    pub grid: Rect,
    pub ruler: Rect,
    pub lane: Option<Rect>,
    pub scoring: Option<Rect>,
    pub heads: Rect,
    pub overview: Rect,
    /// The vertical scroll bar's column.
    pub vbar: Rect,
}

pub fn scroll_parts(s: &State, grid: Rect) -> ScrollParts {
    let overview = overview_rect(s, grid);
    let (r, _) = super::frame_rects(s, Win::Playlist, s.win_rect(Win::Playlist));
<<<<<<< HEAD
    let (head_x, head_w) = heads_span(s, r);
||||||| 1e1823b5
    let width = header_width(s) + header_left_extension(s, r);
=======
>>>>>>> ml-new
    ScrollParts {
        grid,
        ruler: ruler_rect(s, grid),
        lane: (!pl::markers(s).is_empty()).then(|| Rect::new(grid.x, marker_lane_y(s, grid), grid.w, MARKER_H)),
        scoring: (crate::scoring::height(s) + pl::regions::height(s) > 0.0).then(|| {
            let h = crate::scoring::height(s) + pl::regions::height(s);
            Rect::new(grid.x, grid.y - h, grid.w, h)
        }),
<<<<<<< HEAD
        heads: Rect::new(head_x, grid.y, head_w, grid.h),
||||||| 1e1823b5
        heads: Rect::new(grid.x-width-5.,grid.y,width,grid.h),
=======
        heads: header_bounds(s, r, grid),
>>>>>>> ml-new
        vbar: Rect::new(grid.right(), overview.y, 4.0 + bar_sizes().1, grid.bottom() - overview.y),
        overview,
    }
}

fn header_bounds(s: &State, frame: Rect, grid: Rect) -> Rect {
    let width = header_width(s) + header_left_extension(s, frame);
    let left = grid.x - width - 5.;
    let right = if s.graphite { grid.x } else { grid.x - 5. };
    Rect::new(left, grid.y, right - left, grid.h)
}

// Removing the inset well exposes the floating frame padding. Expand cards
// into that unused space, keeping the timeline and the five-pixel right gap fixed.
fn header_left_extension(s: &State, r: Rect) -> f32 {
    if s.vintage_2005 || crate::attached_mixer::width(s) > 0. { return 0.; }
    if crate::clip_picker::width(s, r) > 0. { return 4.; }
    let outer = s.win_rect(Win::Playlist);
    if r.x > outer.x { 8. } else { 2. }
}

/// Left edge and width of the track headers in the playlist's inner rect `r`. One sum for painting and scrolling
/// (`scroll_parts`): worked out two ways, a window at a fractional x gave them edges a rounding apart.
fn heads_span(s: &State, r: Rect) -> (f32, f32) {
    let extra = header_left_extension(s, r);
    (r.x + crate::clip_picker::width(s, r) + crate::attached_mixer::width(s) + 7.0 - extra, header_width(s) + extra)
}

fn header_width(s: &State) -> f32 {
    if s.studio {return 246.;}
    
    if s.fl_aero && s.work_rect().w >= 950. { return 211.; }
    if s.ml_smooth { return if s.work_rect().w >= 950. {212.} else {161.}; }
    let stock = if crate::attached_mixer::active(s) || crate::playlist_tracks::enabled() { 144.0 } else { 98.0 };
    crate::clean_preview::design(s).and_then(|d| d.playlist_header_width)
        .map_or(stock, |width| if crate::attached_mixer::active(s) { width.max(stock) } else { width })
}
pub(crate) fn grid_rect(s: &State, r: Rect, client: Rect) -> Rect {
    let client = aero::client(s, r, client);
    // Keep the timeline anchored when reclaiming the old left frame padding.
    let grid_x = r.x + crate::clip_picker::width(s,r) + crate::attached_mixer::width(s) + 2.0 + header_width(s) + 10.0;
    let grid_w = (r.right() - grid_x - 4.0 - bar_sizes().1).max(1.0);
    let grid_y = client.y + 42.0 + crate::scoring::height(s) + pl::regions::height(s) + if pl::markers(s).is_empty() { 0.0 } else { MARKER_H };
    Rect::new(grid_x, grid_y, grid_w, (r.bottom() - grid_y).max(0.0))
}

/// The icon of a kind of clip source: its picker tab's, also drawn on the left of its picker items and clip titles
/// (Lemon Studio, ui/playlist.md §1).
fn kind_icon(kind: PickKind) -> Icon {
    match kind {
        PickKind::Pattern => Icon::PianoRoll,
        PickKind::Audio => Icon::Wave,
        PickKind::Automation => Icon::Slide,
    }
}

fn clip_kind_icon(ui: &mut Ui, kind: PickKind, bounds: Rect, ink: Color) {
    if ui.t.style.vintage_2005 && kind == PickKind::Automation {
        crate::vintage::automation_glyph(ui.c, bounds, ink);
    } else {
        icons::draw(ui.c, kind_icon(kind), bounds, ink);
    }
}


/// Sources listed in the picker: used patterns only (scrolling the selector must not add rows).
pub fn pick_items(s: &State) -> Vec<ClipSource> {
    match s.playlist.picker {
        PickKind::Pattern => {
            let v = crate::patterns::listed(s);
            if v.is_empty() { vec![ClipSource::Pattern(1)] } else { v.into_iter().map(ClipSource::Pattern).collect() }
        }
        PickKind::Audio => crate::clip_picker::rows(s).items,
        PickKind::Automation => s.project.automations.iter().map(|a| ClipSource::Channel(a.channel)).collect(),
    }
}

/// Miniature of the arrangement inside the overview bar (§1).
fn overview(ui: &mut Ui, s: &State, rows: &pl::Rows, inner: Rect, total_ticks: f32, classic: bool) {
    // All map artwork is clipped to inner. The scrollbar itself still gets
    // registered by the caller when this frame only moves the playhead.
    if !ui.c.visible(inner) { return; }
    let cs = pl::clips(s);
    let k = inner.w / total_ticks.max(1.0);
    ui.c.push_clip(inner);
    if !cs.is_empty() {
        let top = cs.iter().map(|c|rows.rank(c.track)).min().unwrap_or(0);
        let bottom = cs.iter().map(|c|rows.rank(c.track)).max().unwrap_or(0);
        let span = f32::from(bottom - top);
        let row_h = (inner.h / (span + 1.0)).clamp(2.0, 5.0);
        let (muted, active) = if classic { (0.25, 0.58) } else { (0.12, 0.36) };
        for c in cs {
            let col = pl::source_color(s, c.source).map(rgb).unwrap_or(ui.t.clip);
            // The Aero rail is light glass. Give the tiny arrangement its own
            // dark ink while retaining source colour and the muted state.
            let col = if s.fl_aero {
                col.mix(os_theme::fl_aero::INK, if c.muted { 0.39 } else { 0.76 })
            } else {
                col.mix(Color::rgb(0xffffff), if c.muted { muted } else { active })
            };
            let lane = if span > 0.0 { f32::from(rows.rank(c.track) - top) / span } else { 0.0 };
            let y = inner.y + lane * (inner.h - row_h);
            let x = inner.x + c.position as f32 * k;
            let width = (c.length as f32 * k).max(3.0);
            ui.c.fill_rect(Rect::new(x.round(), y.round(), width, row_h), col.with_alpha(255));
        }
    }
    // A flag per time marker (§7a "Look"): a 5 x 5 px right triangle with its upright edge on the marker's place, in its
    // action's colour, the edge a darker shade.
    for m in pl::markers(s) {
        let x = (inner.x + m.position as f32 * k).round();
        let col = Color::rgb(match m.kind {
            TimeMarker::PLAIN | TimeMarker::LOOP | TimeMarker::SKIP => if s.studio { 0x9a9aa0 } else { 0x7ac4ff },
            TimeMarker::MARKER_LOOP => 0xa9ffff,
            TimeMarker::PAUSE => 0xffa9ff,
            TimeMarker::START => 0xff0000,
            _ => 0xffffff,
        });
        let (y, size) = if classic { (inner.y - 1.0, 6.0) } else { (inner.y, inner.h.min(6.0)) };
        ui.c.fill_polygon(&[(x, y), (x + size, y), (x, y + size)], col.shade(-0.4));
        ui.c.fill_polygon(&[(x, y), (x + size - 1.0, y), (x, y + size - 1.0)], col);
    }
    ui.c.pop_clip();
}

/// The bar the Start marker is in (0 without one): bars count from it (§7a).
<<<<<<< HEAD
fn start_bar(bars: &pl::Bars, start: Option<u32>) -> i32 {
    start.map_or(0, |p| bars.index(p))
||||||| 1e1823b5
fn start_bar(g: &PGeom, start: Option<u32>) -> i32 {
    start.map_or(0, |p| (p / (g.ppq * 4).max(1)) as i32)
=======
fn start_bar(g: &PGeom, start: Option<u32>) -> i32 {
    start.map_or(0, |p| g.bar_index(p) as i32)
}

/// Visible bar groups across signature regions, with group sizes falling back at wide zooms.
fn metered_lines(g: &PGeom, left: f32, right: f32, min_px: f32)
    -> Vec<(u32, u32, u32, u32)> {
    let first = g.tick_at(left).max(0.0) as u32;
    let last = g.tick_at(right).ceil().max(0.0) as u32;
    let mut lines = Vec::new();
    for (i, meter) in g.meters.iter().enumerate() {
        let next = g.meters.get(i + 1).map_or(u32::MAX, |m| m.tick);
        if next < first || meter.tick > last { continue; }
        let step = label_spacing(meter.bar as f32 * g.ppt, min_px);
        let stride = meter.bar.saturating_mul(step);
        let mut tick = meter.tick + first.saturating_sub(meter.tick) / stride * stride;
        while tick < next && tick <= last {
            let end = tick.saturating_add(stride).min(next);
            lines.push((tick, end, meter.index + (tick - meter.tick) / meter.bar, step));
            if end == tick { break; }
            tick = end;
        }
    }
    lines
>>>>>>> ml-new
}

/// Bar numbers, time selection, song position (§7).
fn ruler_paint(ui: &mut Ui, s: &State, g: &PGeom, ruler: Rect, f: &FrameInfo) {
    let t = ui.t;
    let vintage = t.style.vintage_2005;
    let face = if vintage { Color::rgb(0x151824) } else { t.ruler };
    if s.fl_aero {
        ui.c.fill_rect_gradient(ruler,Color::rgb(0x06679f),Color::rgb(0x088ec9),0.);
    } else { ui.c.fill_rect(ruler, face); }
    let hint = if s.project.playlist_loop.is_some() && pl::regions::shown() {
        "Right-click the loop for Regions · Right-drag to select time · Shift-drag to move the range"
    } else {
        "Song position · Ctrl-drag, right-drag or double-click and drag to select time · Shift-drag to move the range"
    };
    ui.hit(ruler, Action::PlRuler, hint);
    ui.c.push_clip(ruler);
    if let Some((a, b)) = s.project.playlist_loop {
        let cycle = Rect::span(g.x_of(a as f32), g.x_of(b as f32), ruler.y, ruler.bottom());
        if s.studio {
            ui.c.fill_rrect(cycle.inset(1.0), 4.0, os_theme::design::lemon::CYCLE);
        } else {
            ui.c.fill_rect(cycle, t.playhead.with_alpha(60));
        }
    }
    // Bars count from the Start marker (§7a): "1" on its bar; before it the ruler is darker and the bars have no
    // numbers.
    let start = pl::start_marker(s);
    let bars = pl::Bars::new(s);
    let sb = start_bar(&bars, start);
    if let Some(p) = start {
        let x = g.x_of(p as f32).clamp(ruler.x, ruler.right());
        ui.c.fill_rect(Rect::span(ruler.x, x, ruler.y, ruler.bottom()), offset(face, -8));
    }
    if crate::scoring::time_ruler(s) {
        crate::scoring::paint_seconds(ui, s, g, ruler);
    } else {
<<<<<<< HEAD
        // Labels by the project's bar width; the song's bars follow the time-signature markers (`pl::Bars`).
        let every = label_step(s.project.bar_ticks() as f32 * g.ppt);
||||||| 1e1823b5
        let bar_w = g.bar_w;
        let every = label_step(bar_w);
=======
        let bar_w = g.bar_w;
        let spacing = if s.fl_aero { 74. } else { 24. };
        let every = label_spacing(bar_w, spacing) as i32;
        if s.fl_aero { aero::ticks(ui, g, ruler); }
>>>>>>> ml-new
        // From the bars whose numbers still reach into view (a number is up to ~40 px wide): which labels are drawn must
        // not depend on the scroll position, or a scrolled ruler would differ from a repainted one.
        let t0 = ((g.scroll_x - 48.0) / g.ppt).max(0.0) as u32;
        let t1 = ((g.scroll_x + ruler.w) / g.ppt).max(0.0) as u32 + 1;
        let digits = Font { width: 5, ..Font::vintage(11) };
        let number_y = if vintage {
            (ruler.bottom() - 2.0 - (15.0 + ui.c.line_height(digits)) * 0.5)
                .max(ruler.y + 1.0)
        } else { ruler.y };
<<<<<<< HEAD
        for (b, tick, _) in bars.lines(t0, t1) {
            let n = b - sb;
            if n < 0 || n % every != 0 {
                continue;
            }
            let x = g.xs(f64::from(tick) * f64::from(g.bar_w) / f64::from(g.ppq * 4));
            let major = n % (every * 4) == 0;
||||||| 1e1823b5
        for b in first_bar.max(sb)..last_bar {
            let n = b - sb;
            if n % every != 0 {
                continue;
            }
            let x = g.xs(f64::from(b) * f64::from(bar_w));
            let major = n % (every * 4) == 0;
=======
        let labels: Vec<_> = if g.mixed_meter() {
            metered_lines(g, ruler.x - 48.0, ruler.right(), spacing).into_iter()
                .filter(|&(_, _, index, _)| index as i64 >= i64::from(sb))
                .map(|(tick, _, index, step)| (index as i64 - i64::from(sb), g.x_of(tick as f32), step as i64)).collect()
        } else {
            (first_bar.max(sb)..last_bar).filter_map(|b| {
                let n = b - sb;
                (n % every == 0).then(|| (i64::from(n), g.xs(f64::from(b) * f64::from(bar_w)), i64::from(every)))
            }).collect()
        };
        for (n, x, spacing) in labels {
            let major = n % (spacing * 4) == 0;
>>>>>>> ml-new
            let label = (n + 1).to_string();
            if vintage {
                let ink = Color::rgb(if major { 0xc0c7d3 } else { 0xa8afc0 });
                ui.c.text(digits, x + 2.0, number_y, ink, &label);
            } else if s.fl_aero {
                let font = Font::new(14).bold();
                let left = x - ui.c.text_width(font, &label) * 0.5;
                let left = if n == 0 { left.max(x + 2.) } else { left };
                let top = ruler.cy() - ui.c.line_height(font) * 0.5 - 2.;
                ui.c.text(font, left, top + 1., Color::rgb(0x065588), &label);
                ui.c.text(font, left, top, os_ui::aero::WHITE, &label);
            } else {
                let size = if s.studio { 12.0 } else if major { 15.0 } else { 13.0 };
                let cycled = s.studio && s.playlist.range.is_some_and(|(a, b)| (a..b).contains(&tick));
                let ink = if cycled { Color::rgb(0x231b00) } else if s.studio && !major { t.ruler_text.mix(face, 0.35) } else { t.ruler_text };
                let dx = if s.studio { 5.0 } else { 2.0 };
                ui.c.text(super::fnt(size), x + dx, ruler.bottom() - 17.0 + (16.0 - size), ink, &label);
                if s.studio {
                    ui.c.fill_rect(Rect::new(x, if major { ruler.y + 4.0 } else { ruler.cy() }, 1.0, ruler.h), if cycled { ink.with_alpha(120) } else { t.ruler_text.with_alpha(70) });
                }
        }
        }
    }
    // Song position: a flag ◤ on the playhead while playing the song, else on the start position (§7: its left edge
    // on the position, its top along the ruler's top).
    let tick = if f.playing && f.song { f.visual_tick } else { f64::from(s.playlist.pos) };
    let x = g.x64(tick) as f32;
    if vintage {
        ui.c.fill_rect(Rect::new(ruler.x, ruler.y, ruler.w, 1.0), Color::rgb(0x647079));
        ui.c.fill_rect(Rect::new(ruler.x, ruler.bottom() - 2.0, ruler.w, 1.0), Color::rgb(0x080b12));
        ui.c.fill_rect(Rect::new(ruler.x, ruler.bottom() - 1.0, ruler.w, 1.0), Color::rgb(0x606774));
    }
    if s.fl_aero {
        // The scroll thumb extends beyond the playback damage region on the right.
        ui.c.push_clip(Rect::new(g.grid.x, ruler.y, g.grid.w, ruler.h));
        aero::marker(ui, x, ruler);
        ui.c.pop_clip();
    } else if !vintage || !crate::vintage_skin::alpha_native(ui.c, "TimeArrow", 0, x.round() - 7.0, ruler.y + 2.0) {
        super::piano::play_start_marker(ui, x, ruler.y);
    }
    ui.c.pop_clip();
}

/// Label every n bars so numbers don't overlap.
fn label_spacing(bar_w: f32, min: f32) -> u32 {
    ((min / bar_w.max(0.00001)).ceil().max(1.0) as u32).next_power_of_two()
}

fn markers_paint(ui: &mut Ui, s: &State, g: &PGeom, lane: Rect) {
    let t = ui.t;
    ui.c.fill_rect(lane, t.ruler.shade(0.03));
    ui.hit(lane, Action::PlMarkers, "Time marker (click: song position, drag moves, right-click: menu)");
    ui.c.push_clip(lane);
    if s.studio {
        arrangement_blocks(ui, s, g, lane);
        ui.c.pop_clip();
        return;
    }
    // A tab per marker (§7a): flat left edge on its position, rounded top-right corner, slanted right edge; its action's
    // icon, then its name.
    for m in pl::markers(s) {
        let x64 = g.x64(crate::scoring::marker_x(s, m));
        let x = x64 as f32;
        let w = pl::marker_w(s, m);
        if x > lane.right() || x + w < lane.x {
            continue;
        }
        let (top, bottom) = (lane.y + 1.0, lane.bottom());
        let slant = (bottom - top) * 0.45;
        // Offsets from the marker's grid point (`PGeom::xs64`).
        let at = |d: f32| pl::snap(x64 + f64::from(d));
        let right = at(w - slant);
        let tab = [
            (x, bottom),
            (x, top),
            (right - 3.0, top),
            (at(w - slant - 1.2), top + 0.4),
            (at(w - slant - 0.3), top + 1.5),
            (at(w), bottom),
        ];
        ui.c.fill_polygon(&tab, m.color.map_or_else(||t.ruler.mix(t.track_header,0.55),|c|Color::rgb(c).mix(t.ruler,0.45)));
        marker_glyph(ui, m.kind, x, top + 8.0);
        let tx = x + 3.0 + pl::marker_icon(m.kind).0;
        ui.c.text_clip(Font::new(12), tx, lane.y + 1.0, right - tx, t.text, &marker_label(m));
    }
    ui.c.pop_clip();
}

/// The Studio lane: a plain marker opens a section of the song, a coloured block up to the next one, and any other
/// marker is a tab of its own width.
fn arrangement_blocks(ui: &mut Ui, s: &State, g: &PGeom, lane: Rect) {
    const COLORS: [u32; 7] = [0x5a8dee, 0x3fb68b, 0xe0a13a, 0xd9607a, 0x9a6ce0, 0x3aaec4, 0xd9804a];
    let t = ui.t;
    let mut marks: Vec<(f64, &TimeMarker)> = pl::markers(s).iter().map(|m| (g.x64(crate::scoring::marker_x(s, m)), m)).collect();
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let section = |m: &TimeMarker| m.kind == 0 && m.linear_us.is_none();
    let mut names: Vec<&str> = Vec::new();
    let (top, h) = (lane.y + 1.0, lane.h - 3.0);
    // Sections first, so the tabs stand on them.
    for pass in [true, false] {
        for (i, &(x64, m)) in marks.iter().enumerate().filter(|(_, (_, m))| section(m) == pass) {
            let x = pl::snap(x64);
            let end = if pass {
                marks[i + 1..].iter().find(|(_, m)| section(m)).map_or(f64::from(lane.right()) + 20.0, |&(end, _)| end)
            } else {
                x64 + f64::from(pl::marker_w(s, m))
            };
            let right = pl::snap(end.min(f64::from(lane.right()) + 20.0));
            // Sections of one name share a colour, in the order in which the names come.
            let at = names.iter().position(|n| *n == m.name).unwrap_or(names.len());
            if pass && at == names.len() { names.push(&m.name); }
            if x > lane.right() || right < lane.x || right - x < 1.0 {
                continue;
            }
            let color = m.color.map_or(if pass { Color::rgb(COLORS[at % COLORS.len()]) } else { Color::rgb(0x8e8e93) }, Color::rgb);
            let block = Rect::new(x, top, right - x - 1.0, h);
            let radius = 4.0f32.min(block.w / 2.0);
            let face = color.mix(t.ruler, if pass { 0.46 } else { 0.30 });
            ui.c.fill_rrect(block, radius, face);
            let ink = lk::ink_on(face);
            let icon = pl::marker_icon(m.kind).0;
            marker_glyph(ui, m.kind, x + if icon > 0.0 { 3.0 } else { 0.0 }, block.cy());
            let font = Font::new(11).bold();
            let y = (block.cy() - ui.c.line_height(font) / 2.0).round();
            // The name of a section that began off the left edge stays in view.
            let tx = (x + 7.0 + icon).max(if pass { lane.x + 7.0 } else { x });
            ui.c.text_clip(font, tx, y, block.right() - 4.0 - tx, ink, &marker_label(m));
        }
    }
}

/// A time marker's action icon (§7a "Look"), Lemon Studio's own drawing at FL's measured sizes: light grey, the
/// recording markers' dot red; none for a plain marker. `x` is the marker's place, `cy` the middle of its tab.
fn marker_glyph(ui: &mut Ui, kind: u8, x: f32, cy: f32) {
    let grey = ui.t.s(0xa8abae);
    // Points on an ellipse around (cx, cy) from angle a0 to a1 (degrees, clockwise from the right).
    let arc = |cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32, n: usize| -> Vec<(f32, f32)> {
        (0..=n).map(|i| (a0 + (a1 - a0) * i as f32 / n as f32).to_radians()).map(|a| (cx + rx * a.cos(), cy + ry * a.sin())).collect()
    };
    match kind {
        // A "(" 5 x 13 px.
        TimeMarker::START => ui.c.polyline(&arc(x + 9.5, cy, 8.0, 8.0, 125.0, 235.0, 10), 1.5, grey),
        // A thick arrow down, its tip on the tick: 3 px stem, 9 px head.
        TimeMarker::LOOP => {
            ui.c.fill_rect(Rect::new(x - 1.5, cy - 6.5, 3.0, 6.5), grey);
            ui.c.fill_polygon(&[(x - 4.5, cy), (x + 4.5, cy), (x, cy + 6.0)], grey);
        }
        // An arrow turning back (↶), about 12 x 12 px from 5 px left of the tick.
        TimeMarker::MARKER_LOOP => {
            let mut pts = vec![(x + 6.0, cy + 6.5)];
            pts.extend(arc(x + 1.5, cy - 0.5, 4.5, 4.5, 0.0, -180.0, 12));
            ui.c.polyline(&pts, 1.5, grey);
            ui.c.fill_polygon(&[(x - 5.5, cy - 1.0), (x - 0.5, cy - 1.0), (x - 3.0, cy + 3.5)], grey);
        }
        // A filled ▶, 6 x 9 px.
        TimeMarker::SKIP => ui.c.fill_polygon(&[(x + 3.0, cy - 4.5), (x + 9.0, cy), (x + 3.0, cy + 4.5)], grey),
        // Two bars 2 x 7 px, 1 px apart.
        TimeMarker::PAUSE => {
            ui.c.fill_rect(Rect::new(x + 3.0, cy - 3.5, 2.0, 7.0), grey);
            ui.c.fill_rect(Rect::new(x + 6.0, cy - 3.5, 2.0, 7.0), grey);
        }
        // A red dot, 11 x 9 px.
        TimeMarker::PUNCH_IN | TimeMarker::PUNCH_OUT => ui.c.fill_polygon(&arc(x + 8.5, cy, 5.5, 4.5, 0.0, 360.0, 24), Color::rgb(0xf86159)),
        // A clock outline, 11 px.
        TimeMarker::SIGNATURE => {
            let cx = x + 8.5;
            ui.c.stroke_circle(cx, cy, 5.0, 1.0, grey);
            ui.c.line(cx, cy, cx, cy - 3.5, 1.0, grey);
            ui.c.line(cx, cy, cx + 2.5, cy, 1.0, grey);
        }
        // An eighth note.
        TimeMarker::KEY => {
            ui.c.fill_polygon(&arc(x + 5.5, cy + 3.5, 2.6, 2.0, 0.0, 360.0, 16), grey);
            ui.c.line(x + 7.6, cy + 3.5, x + 7.6, cy - 6.0, 1.2, grey);
            ui.c.polyline(&[(x + 7.6, cy - 6.0), (x + 10.5, cy - 3.0), (x + 10.0, cy - 0.5)], 1.2, grey);
        }
        _ => {}
    }
}

/// A marker's label: its name; a time signature first shows the signature (spec: ui/pattern-time-signature.md §2).
pub(crate) fn marker_label(m: &TimeMarker) -> String {
    if m.linear_us.is_some() { return format!("[Time] {}", m.name); }
    if m.kind == TimeMarker::SIGNATURE {
        // FL names a new signature marker after its signature ("3/8", spec: ui/pattern-time-signature.md §4): shown once.
        let sig = format!("{}/{}", m.numerator, m.denominator);
        if m.name.is_empty() || m.name == sig { sig } else { format!("{sig} {}", m.name) }
    } else {
        m.name.clone()
    }
}

#[derive(Clone, Copy)]
struct GridSpacing {
    bar_step: i32,
    bar_ticks: i64,
    stride: Option<i64>,
    snap: pl::Snap,
}

impl GridSpacing {
    fn new(g: &PGeom, snap: pl::Snap) -> Self {
        let mut bar_step = 1;
        while g.bar_w * (bar_step as f32) < 8.0 {
            bar_step *= 2;
        }
        let bar_ticks = 4 * i64::from(g.ppq);
        let ticks = i64::from(if snap == pl::Snap::None {
            pl::grid_ticks(g.ppq, g.bar_w)
        } else {
            snap.ticks(g.ppq, g.bar_w)
        });
        let stride = if ticks as f64 * f64::from(g.ppt) >= 5.0 { ticks } else { i64::from(g.ppq) };
        let stride = (bar_step == 1 && ticks < bar_ticks && stride as f32 * g.ppt >= 5.0).then_some(stride);
        Self { bar_step, bar_ticks, stride, snap }
    }
}

#[derive(Clone, Copy)]
struct FineLayout {
    style: Fine,
    spacing: GridSpacing,
    scale: f32,
}

impl FineLayout {
    fn line_at(self, g: &PGeom, tick: i64) -> Option<Line> {
        if g.mixed_meter() || g.detail(self.spacing.snap,g.meters[0]).is_some() {
            let tick = u32::try_from(tick).ok()?;
            let (meter, _) = g.meter_at(tick);
            let delta = tick - meter.tick;
            let step = label_spacing(meter.bar as f32 * g.ppt, 8.0);
            if delta % meter.bar == 0 {
                return (delta / meter.bar % step == 0).then_some(self.style.bar);
            }
            if let Some(detail)=g.detail(self.spacing.snap,meter) {
                return detail.lines(tick,tick.saturating_add(1),g.ppt).next().map(|_|self.style.beat);
            }
            let stride = meter_stride(g, meter, self.spacing.snap, step)?;
            return (delta % meter.bar % stride == 0).then_some(self.style.beat);
        }
        if tick % self.spacing.bar_ticks == 0 {
            return (tick % (self.spacing.bar_ticks * i64::from(self.spacing.bar_step)) == 0)
                .then_some(self.style.bar);
        }
        self.spacing.stride.filter(|stride| tick % stride == 0).map(|_| self.style.beat)
    }

    fn clip_rect(self, g: &PGeom, clip: &Clip, bounds: Rect) -> Rect {
        if !g.full_row_clip(clip) || bounds.is_empty() {
            return bounds;
        }
        // Preserve the audio title, waveform origin and trim handles. Only its
        // lower edge needs to meet the separator in the original Playlist.
        if !g.graphite && matches!(clip.source, ClipSource::Channel(_)) {
            let bottom = pl::snap(f64::from(self.style.track.span(bounds.bottom(), self.scale).0));
            return Rect::new(bounds.x, bounds.y, bounds.w, (bottom - bounds.y).max(1.));
        }
        let edge = |tick: i64| {
            let x = g.x64(tick as f64) as f32;
            self.line_at(g, tick).map_or((x, x), |line| line.span(x, self.scale))
        };
        let start = i64::from(clip.position);
        let left = bounds.x.max(edge(start).1);
        let right = bounds.right().min(edge(start + i64::from(clip.length)).0);
        // Keep extremely short clips visible even at the zoom limit.
        let (left, right) = if right - left >= 3.0 { (left, right) } else { (bounds.x, bounds.right()) };
        let top = self.style.track.span(bounds.y, self.scale).1;
        let bottom = self.style.track.span(bounds.bottom(), self.scale).0;
        // Line::span converts device pixels back to logical coordinates. A repeating
        // fraction plus a title/edge offset can land on either side of half a pixel
        // after a scroll. Restore the same drawing precision as PGeom before adding
        // those offsets, keeping each border on its original device pixel.
        let [left, top, right, bottom] = [left, top, right, bottom].map(|v| pl::snap(f64::from(v)));
        Rect::new(left, top, right - left, bottom - top)
    }
}

/// Vertical lines: grid units (dim), beats, bars (bright); every fourth bar group tinted, counted from bar `sb` (the
/// Start marker's, §7a).
<<<<<<< HEAD
fn grid_lines(ui: &mut Ui, s: &State, g: &PGeom, bars: &pl::Bars, sb: i32, snap: pl::Snap) {
||||||| 1e1823b5
fn grid_lines(ui: &mut Ui, g: &PGeom, bar_w: f32, sb: i32, snap: pl::Snap) {
=======
fn grid_lines(ui: &mut Ui, g: &PGeom, sb: i32, spacing: GridSpacing, fine: Option<FineLayout>) {
>>>>>>> ml-new
    let t = ui.t;
    let grid = g.grid;
<<<<<<< HEAD
    let bar_w = g.bar_w;
    // A bar's width is the project's (the time signature); bars of another length follow its markers (`pl::Bars`).
    let pb = s.project.bar_ticks() as f32 * g.ppt;
    let mut bar_step = 1;
    while pb * (bar_step as f32) < 8.0 {
        bar_step *= 2;
    }
||||||| 1e1823b5
    let mut bar_step = 1;
    while bar_w * (bar_step as f32) < 8.0 {
        bar_step *= 2;
    }
    let first_bar = ((g.scroll_x / bar_w) as i32 / bar_step) * bar_step;
    let n = (grid.w / bar_w).ceil() as i32 + bar_step + 1;
=======
    let bar_w = g.bar_w;
    let GridSpacing { bar_step, bar_ticks, stride, .. } = spacing;
    let first_bar = ((g.scroll_x / bar_w) as i32 / bar_step) * bar_step;
    let past_last = first_bar + (grid.w / bar_w).ceil() as i32 + bar_step + 1;
    // At the left edge, part of the preceding centered stroke can still be visible.
    let first_bar = if fine.is_some() && first_bar > 0 { first_bar - bar_step } else { first_bar };
>>>>>>> ml-new
    // Lines at the theme's line strength (spec: ui/flstheme.md §3, PLGridContrast).
<<<<<<< HEAD
    let beat = t.pl_line(t.grid_gap.mix(t.grid, if s.studio { 0.62 } else { 0.4 }));
    let bar_line = t.pl_line(if s.studio { t.grid_bar.mix(t.grid, 0.4) } else { t.grid_bar });
    let unit_t = if snap == pl::Snap::None { pl::grid_ticks(g.ppq, bar_w) } else { snap.ticks(g.ppq, bar_w) };
    let ref_t = g.ppq * 4;
    // The snap's unit while its lines stand 5 px apart, else beats (and none closer than that).
    let stride = if unit_t as f32 * g.ppt >= 5.0 { unit_t.max(1) } else { g.ppq };
    let fine = stride as f32 * g.ppt >= 5.0;
    // Content x of `tick` (`PGeom::xs`): the same exact products as bars counted from 0 in 4/4.
    let tick_x = |tick: u32, d: f32| g.xs(f64::from(tick) * f64::from(bar_w) / f64::from(ref_t) + f64::from(d));
    let t0 = (g.scroll_x / g.ppt).max(0.0) as u32;
    let t1 = ((g.scroll_x + grid.w) / g.ppt).max(0.0) as u32 + 1;
    for (b, at, len) in bars.lines(t0, t1) {
        if b.rem_euclid(bar_step) != 0 {
            continue;
||||||| 1e1823b5
    let beat = t.pl_line(t.grid_gap.mix(t.grid, 0.4));
    let bar_line = t.pl_line(t.grid_bar);
    let ticks = if snap == pl::Snap::None { pl::grid_ticks(g.ppq, bar_w) } else { snap.ticks(g.ppq, bar_w) };
    let unit = f64::from(ticks) * f64::from(g.ppt);
    let beat_ticks = i64::from(g.ppq);
    let bar_ticks = 4 * beat_ticks;
    // Bar b's x on the drawing grid (`PGeom::xs`), plus `d` content pixels.
    let bar_x = |b: i32, d: f32| g.xs(f64::from(b) * f64::from(bar_w) + f64::from(d));
    let mut b = first_bar;
    while b < first_bar + n {
        let x = bar_x(b, 0.0);
        if (b - sb).div_euclid(4).rem_euclid(2) == 1 {
            ui.c.fill_rect(Rect::new(x, grid.y, bar_x(b + bar_step, 0.0) - x, grid.h), t.grid_alt.with_alpha(160));
=======
    let beat = fine.map_or_else(|| t.pl_line(t.grid_gap.mix(t.grid, 0.4)), |layout| layout.style.beat.color);
    // Behind clips, the bar lines carry a quieter light than a clip's rim.
    let bar_line = fine.map_or_else(
        || t.pl_line(if t.style.neon_3036 { t.grid.mix(t.grid_bar, 0.53) } else { t.grid_bar }),
        |layout| layout.style.bar.color,
    );
    let (beat, bar_line) = if t.style.fl_aero {
        (os_ui::aero::WHITE.with_alpha(23), os_ui::aero::WHITE.with_alpha(93))
    } else { (beat, bar_line) };
    if g.mixed_meter() || g.detail(spacing.snap,g.meters[0]).is_some() {
        for (start, end, index, step) in metered_lines(g, grid.x - 3.0, grid.right(), 8.0) {
            let x = g.x_of(start as f32);
            if (i64::from(index) - i64::from(sb)).div_euclid(4).rem_euclid(2) == 1 {
                ui.c.fill_rect(Rect::new(x, grid.y, g.x_of(end as f32) - x, grid.h), t.grid_alt.with_alpha(if t.style.fl_aero { 19 } else { 160 }));
            }
            let (meter, _) = g.meter_at(start);
            if let Some(detail)=g.detail(spacing.snap,meter){
                let first=start.saturating_add(1).max(g.tick_at(grid.x-3.).max(0.) as u32);
                let last=end.min(g.tick_at(grid.right()+3.).ceil() as u32);
                for tick in detail.lines(first,last,g.ppt){
                    let color=if (tick-meter.tick)%meter.beat==0 {beat}else{beat.mix(t.grid,0.42)};
                    meter_line(ui,g,tick,1.,color,fine.map(|f|(f.style.beat,f.scale)));
                }
            } else if let Some(stride) = meter_stride(g, meter, spacing.snap, step) {
                for tick in (start.saturating_add(stride)..end).step_by(stride as usize) {
                    let color = if (tick - meter.tick) % meter.beat == 0 { beat } else { beat.mix(t.grid, 0.5) };
                    meter_line(ui, g, tick, 1.0, color, fine.map(|f| (f.style.beat, f.scale)));
                }
            }
            meter_line(ui, g, start, if step == 1 { 2.0 } else { 1.0 }, bar_line, fine.map(|f| (f.style.bar, f.scale)));
        }
        return;
    }
    let beat_ticks = i64::from(g.ppq);
    let bar_width = if bar_step == 1 && !t.style.fl_aero { 2.0 } else { 1.0 };
    // Bar b's x on the drawing grid (`PGeom::xs`), plus `d` content pixels.
    let bar_x = |b: i32, d: f32| g.xs(f64::from(b) * f64::from(bar_w) + f64::from(d));
    let mut b = first_bar;
    while b < past_last {
        let start = i64::from(b) * bar_ticks;
        let x = if fine.is_some() { g.x64(start as f64) as f32 } else { bar_x(b, 0.0) };
        if (b - sb).div_euclid(4).rem_euclid(2) == 1 {
            ui.c.fill_rect(Rect::new(x, grid.y, bar_x(b + bar_step, 0.0) - x, grid.h), t.grid_alt.with_alpha(if t.style.fl_aero { 19 } else { 160 }));
>>>>>>> ml-new
        }
<<<<<<< HEAD
        let x = tick_x(at, 0.0);
        if (b - sb).div_euclid(4).rem_euclid(2) == 1 {
            let next = if bar_step == 1 { at + len } else { bars.floor(at + len * bar_step as u32).max(at + len) };
            ui.c.fill_rect(Rect::new(x, grid.y, tick_x(next, 0.0) - x, grid.h), t.grid_alt.with_alpha(if s.studio { 90 } else { 160 }));
        }
        if bar_step == 1 && unit_t < ref_t && fine {
            let mut q = 1;
            while q * stride < len {
                let c = if (q * stride) % g.ppq == 0 { beat } else { beat.mix(t.grid, 0.5) };
                ui.c.fill_rect(Rect::new(tick_x(at, (q * stride) as f32 * g.ppt), grid.y, 1.0, grid.h), c);
                q += 1;
||||||| 1e1823b5
        if bar_step == 1 && i64::from(ticks) < bar_ticks {
            let stride = if unit >= 5.0 { i64::from(ticks) } else { beat_ticks };
            if stride as f32 * g.ppt >= 5.0 {
                let start = i64::from(b) * bar_ticks;
                let first = start.div_euclid(stride) * stride + stride;
                for tick in (first..start + bar_ticks).step_by(stride as usize) {
                    let c = if tick % beat_ticks == 0 { beat } else { beat.mix(t.grid, 0.5) };
                    let x = bar_x(b, (tick - start) as f32 * g.ppt);
                    ui.c.fill_rect(Rect::new(x, grid.y, 1.0, grid.h), c);
                }
=======
        if let Some(stride) = stride {
            let first = start.div_euclid(stride) * stride + stride;
            for tick in (first..start + bar_ticks).step_by(stride as usize) {
                let c = if tick % beat_ticks == 0 { beat } else { beat.mix(t.grid, 0.5) };
                if let Some(layout) = fine {
                    let (left, right) = layout.style.beat.span(g.x64(tick as f64) as f32, layout.scale);
                    ui.c.fill_cell(Rect::new(left, grid.y, right - left, grid.h), c);
                } else {
                    let x = bar_x(b, (tick - start) as f32 * g.ppt);
                    ui.c.fill_rect(Rect::new(x, grid.y, 1.0, grid.h), c);
                }
>>>>>>> ml-new
            }
        }
<<<<<<< HEAD
        ui.c.fill_rect(Rect::new(x, grid.y, if bar_step == 1 && !s.studio { 2.0 } else { 1.0 }, grid.h), bar_line);
||||||| 1e1823b5
        ui.c.fill_rect(Rect::new(x, grid.y, if bar_step == 1 { 2.0 } else { 1.0 }, grid.h), bar_line);
        b += bar_step;
=======
        if let Some(layout) = fine {
            let (left, right) = layout.style.bar.span(x, layout.scale);
            ui.c.fill_cell(Rect::new(left, grid.y, right - left, grid.h), bar_line);
        } else {
            ui.c.fill_rect(Rect::new(x, grid.y, bar_width, grid.h), bar_line);
        }
        b += bar_step;
>>>>>>> ml-new
    }
}

fn meter_stride(g: &PGeom, meter: pl::MeterRegion, snap: pl::Snap, step: u32) -> Option<u32> {
    let ticks = g.snap_unit(if snap == pl::Snap::None { pl::Snap::Line } else { snap }, meter.tick);
    let stride = if ticks as f32 * g.ppt >= 5.0 { ticks } else { meter.beat };
    (step == 1 && ticks < meter.bar && stride as f32 * g.ppt >= 5.0).then_some(stride)
}

fn meter_line(ui: &mut Ui, g: &PGeom, tick: u32, width: f32, color: Color, fine: Option<(Line, f32)>) {
    let x = g.x_of(tick as f32);
    if let Some((line, scale)) = fine {
        let (left, right) = line.span(x, scale);
        ui.c.fill_cell(Rect::new(left, g.grid.y, right - left, g.grid.h), color);
    } else {
        ui.c.fill_rect(Rect::new(x, g.grid.y, width, g.grid.h), color);
    }
}

/// `c` with `d` added to each component, clamped (spec: ui/playlist.md §2, "Channel-colour rule").
fn offset(c: Color, d: i16) -> Color {
    let f = |v: u8| (i16::from(v) + d).clamp(0, 255) as u8;
    Color { r: f(c.r), g: f(c.g), b: f(c.b), a: c.a }
}

/// One clip (§2): a near-black outline with rounded top corners, the title strip (pattern clips neutral, audio and
/// automation clips in their channel's colour), the body in the track's colour, then the content.
/// Clips of one track at once (a copy laid on another, or two overlapping in part): each lies on the ones before it,
/// whose edges show as a stack above it over the time they share, a 3 px layer for each clip under it, three at most
/// (the piano roll's notes have 2 px ones). The clips keep their places; only the layers tell that more lie there.
fn stack_edges(ui: &mut Ui, s: &State, g: &PGeom, grid: Rect) {
    const LAYER: f32 = 3.0;
    const MOST: usize = 3;
    let t = ui.t;
    // Clips in view, by track, in painting order (a collapsed group's strip shows none).
    let mut tracks: std::collections::BTreeMap<u16, Vec<Rect>> = std::collections::BTreeMap::new();
    for c in pl::clips(s).iter().filter(|c| !g.rows.strip(c.track)) {
        let r = g.clip_rect(c);
        if r.right() > grid.x && r.x < grid.right() && r.bottom() > grid.y && r.y < grid.bottom() {
            tracks.entry(c.track).or_default().push(r);
        }
    }
    let (rim, face) = (cc(t, CLIP_BORDER), cc(t, TITLE_TOP));
    for rects in tracks.values().filter(|v| v.len() > 1) {
        for (a, r) in rects.iter().enumerate() {
            let mut layer = 0;
            for under in rects[..a].iter().rev() {
                let (x0, x1) = (r.x.max(under.x) + 1.0, r.right().min(under.right()) - 1.0);
                if x1 - x0 < 1.0 {
                    continue;
                }
                layer += 1;
                let y = r.y - LAYER * layer as f32;
                ui.c.fill_rect(Rect::new(x0, y, x1 - x0, 1.0), rim);
                ui.c.fill_rect(Rect::new(x0, y + 1.0, x1 - x0, LAYER - 1.0), face);
                if layer == MOST {
                    break;
                }
            }
        }
    }
}

/// A Studio region's colours: the title strip, the body, the title's ink and what is drawn in the body.
struct Region { title: Color, body: Color, text: Color, content: Color }

impl Region {
    /// A region in `color`. Selected it keeps its hue and turns light; muted it goes grey.
    fn of(t: &os_theme::Palette, color: Color, selected: bool, muted: bool, brightness: f32) -> Region {
        let (black, white) = (Color::rgb(0x101012), Color::rgb(0xffffff));
        let color = if muted { t.grid.mix(t.glyph, 0.26) } else { color };
        let title = if selected { color.mix(white, 0.62) } else { color.mix(black, 0.10) };
        let body = if selected { color.mix(black, 0.18) } else { color.mix(black, 0.50 - 0.16 * brightness) };
        let content = if muted { body.mix(white, 0.28) } else { color.mix(white, 0.74) };
        Region { title, body, text: lk::ink_on(title), content }
    }
}

fn clip_paint(ui: &mut Ui, s: &State, g: &PGeom, i: usize, c: &Clip, selected: bool, brightness: f32, show_waveforms: bool, fine: Option<FineLayout>) {
    if let Some(row) = g.displayed_track(c).filter(|row| g.rows.folding(*row)) {
        let clip = Rect::new(g.grid.x, g.y_of(row), g.grid.w, g.rows.height(row)).intersect(&g.grid);
        if clip.is_empty() { return; }
        ui.c.push_clip(clip);
        ui.clip_hit_rect(clip, |ui| clip_contents(ui, s, g, i, c, selected, brightness, show_waveforms, fine));
        ui.c.pop_clip();
    } else {
        clip_contents(ui, s, g, i, c, selected, brightness, show_waveforms, fine);
    }
}

/// Display fallback only; switching appearances never assigns project colors.
fn smooth_region_color(source: ClipSource) -> Color {
    match source {
        ClipSource::Pattern(_) => Color::rgb(0x5ca94c),
        ClipSource::Channel(_) => Color::rgb(0x348bca),
    }
}

fn graphite_track_color(track: u16) -> Color {
    const COLORS: [u32; 8] = [0xe88e56, 0x84bf78, 0xac80c9, 0x65a9d8, 0xd98099, 0xe9b653, 0x8976ab, 0xd89776];
    Color::rgb(COLORS[usize::from(track) % COLORS.len()])
}

pub(crate) fn clip_color(s: &State, c: &Clip) -> Option<os_model::Rgb> {
    c.color.or_else(|| {
        if s.graphite && matches!(c.source, ClipSource::Pattern(_)) && crate::attached_mixer::active(s)
            && crate::prefs::check(&crate::prefs::ATTACHED_COLORS) {
            crate::attached_mixer::owner(s, c.track).and_then(|n| crate::mixer::track(s,n)?.color)
        } else { None }
    }).or_else(|| pl::track_info(s, c.track).and_then(|t| t.color)).or_else(|| pl::source_color(s, c.source))
}

fn clip_contents(ui: &mut Ui, s: &State, g: &PGeom, i: usize, c: &Clip, selected: bool, brightness: f32, show_waveforms: bool, fine: Option<FineLayout>) {
    let take=crate::comping::parent(s,c.track).is_some();
    let muted=c.muted && !take;
    let t = ui.t;
    let clean = crate::clean_preview::design(s).is_some();
    let clean_selected = selected && clean && !s.fl_aero;
    let (bounds, clip_x) = g.clip_draw_rect(c);
    let r = fine.map_or(bounds, |layout| layout.clip_rect(g, c, bounds));
    let full_w = g.clip_rect(c).w;
    if let ClipSource::Channel(ch)=c.source {
        if g.automation_overlay_row(c).is_some() {
            let base = Color::rgb(0xf2cf7d);
            let col = if clean_selected { crate::clean_preview::selected_clip_face(base) } else { base };
            let title = if s.fl_aero {os_theme::fl_aero::INK} else if clean_selected { lk::ink_on(col) } else { col };
            ui.c.push_clip(r.intersect(&g.grid));
            ui.c.fill_rect(r, col.with_alpha(if clean_selected { 120 } else { 24 }));
            if !clean_selected { ui.c.stroke_rrect(r, 1.0, 1.0, col.with_alpha(160)); }
            let band = if s.fl_aero { os_ui::aero::tint(ui.c, Color::rgb(0xc9f691), 0.56).with_alpha(175) } else if clean_selected { col } else { Color::rgb(0x17232b).with_alpha(150) };
            ui.c.fill_rect(Rect::new(r.x, r.y, r.w, r.h.min(TITLE_H)), band);
            ui.c.text_clip(Font::new(11),r.x+4.0,r.y+1.0,(r.w-8.0).max(0.0),title,&pl::source_name(s,c.source));
            let body=g.body(c);
            let edges=Body {r:body,x:clip_x+1.0,w:f64::from((full_w-2.0).max(1.0))};
            curve(ui,s,g,i,c,ch,edges,Color::rgb(0x21313b).with_alpha(24),title);
            ui.c.pop_clip();return;
        }
    }
    let assigned = clip_color(s, c).filter(|&color| {
        // The normal DAW assigns a random muted colour to each audio source.
        // Leave named choices and explicit track / clip colours intact.
        !(s.fl_aero && c.color.is_none() && pl::track_info(s,c.track).is_none_or(|tr|tr.color.is_none())
            && matches!(c.source, ClipSource::Channel(_)) && !s.clip_colors.note_colors
            && crate::clip_colors::default_audio_color(color))
    });
    let flat_body = if s.graphite {
        let color = assigned.map(rgb).unwrap_or_else(|| if s.fl_aero { os_theme::fl_aero::track(usize::from(c.track)) } else if s.ml_clear { os_theme::ml_clear::track(usize::from(c.track)) } else if s.ml_smooth { smooth_region_color(c.source) } else { graphite_track_color(c.track) });
        let color = if clean && !s.fl_aero && !s.ml_smooth && !s.ml_clear { color.mix(t.text, 0.13) } else { color };
        let face = if muted || !pl::track_on(s, c.track) { color.mix(t.grid, 0.65) } else { color };
        Some(if s.ml_clear && selected { t.accent_dim } else if clean_selected { crate::clean_preview::selected_clip_face(face) } else { face })
    } else { t.appearance.assigned_colors.playlist_clips.fill(cc(t, DEFAULT_BODY), assigned.map(rgb)) };
    // On a collapsed group's strip a clip is a bar in its colour (§6a).
    if g.rows.strip(c.track) {
        if let Some(face) = flat_body {
            ui.c.fill_rrect(r, 1.5, face);
            if selected && !clean_selected {
                ui.c.stroke_rrect(r, 1.5, 1.0, os_theme::fl::readable(t.accent, face, 0.35));
            }
            return;
        }
        let col = if selected {
            cc(t, SEL_TITLE)
        } else {
            c.color.or_else(|| pl::clip_tint(s, c.source))
                .or_else(|| pl::source_color(s, c.source))
                .or_else(|| pl::track_info(s, c.track).and_then(|t| t.color))
                .map_or(cc(t, TITLE_TOP), rgb)
        };
        let col = if muted || !pl::track_on(s, c.track) {
            col.mix(t.grid, 0.6)
        } else if brightness > 0.0 && !selected {
            col.mix(Color::rgb(0xffffff), 0.17 * brightness)
        } else {
            col
        };
        ui.c.fill_rrect(r, 1.5, col);
        return;
    }
    let kind = pl::source_kind(s, c.source);
    let track_on = take || pl::track_on(s, c.track);
    if s.vintage_2005 && kind==PickKind::Pattern && r.h<=30. {
        let face = pl::source_color(s, c.source).map(rgb).unwrap_or(Color::rgb(0xb4b8c3));
        let face = if muted || !track_on {
            face.mix(t.grid, 0.6)
        } else if brightness > 0.0 && !selected {
            face.mix(Color::rgb(0xffffff), 0.17 * brightness)
        } else {
            face
        };
        ui.c.push_clip(r.intersect(&g.grid));
        let block=Rect::new(r.x+1.,r.y+2.,(r.w-2.).max(1.),(r.h-4.).max(1.));
        ui.c.fill_rect(block,Color::rgb(0x171c26));
        if let Some(face) = flat_body {
            ui.c.fill_rect(block.inset(1.0), face);
        } else {
            ui.c.fill_rect_gradient(block.inset(1.),face.shade(0.08),face.shade(-0.12),0.);
        }
        let pitch=g.bar_w.max(8.);
        let visible=block.intersect(&g.grid);
        let origin=clip_x as f32;
        let first=((visible.x-origin)/pitch).ceil().max(1.);
        let mut x=origin+first*pitch;
        while x<visible.right() {ui.c.fill_rect(Rect::new(x,block.y,1.,block.h),Color::rgb(0x565f71));x+=pitch;}
        if selected {ui.c.stroke_rrect(block,0.,1.,t.accent);}
        if muted {ui.c.line(block.x+3.,block.y+3.,block.x+8.,block.bottom()-3.,1.,t.text_dim);}
        ui.c.pop_clip();
        return;
    }
    let dim = |col: Color| if track_on { col } else { col.mix(t.grid, 0.5) };
    // Body colour: the track's colour, else the source's (§2 "Body colour source").
    let brightness = if track_on && !muted && !selected { brightness } else { 0.0 };
    let ink = |hex| {
        let color = rgb(hex);
        if t.style.vintage_2005 { color.mix(t.grid_alt, 0.28 * (1.0 - brightness)) } else { color }
    };
    let color = assigned.map(ink);
    let darken = |c: Color| c.mix(ui.t.s(0x000000), 0.55 - 0.33 * brightness);
    let tint = c.color.or_else(|| pl::clip_tint(s, c.source)).map(ink);

    // Title strip: (edge rows, highlight row, gradient top, gradient bottom, text).
    let (edge, high, top, bottom, text, body) = if selected {
        let sel = cc(t, SEL_TITLE);
        (sel.shade(-0.25), sel.shade(0.08), sel, sel.shade(-0.1), cc(t, SEL_TEXT), cc(t, SEL_BODY))
    } else if muted {
        let m = cc(t, MUTED_TITLE);
        (m.shade(-0.2), m, m, m, cc(t, MUTED_TEXT), cc(t, DEFAULT_BODY))
    } else {
        let neutral=cc(t, DEFAULT_BODY).mix(cc(t, TITLE_TOP), brightness);
        let body = color.map_or(neutral, darken);
        match (kind, tint) {
            (PickKind::Audio | PickKind::Automation, Some(c)) => {
                (offset(c, -42), offset(c, -8), offset(c, -17), offset(c, -26), cc(t, TITLE_TEXT), body)
            }
            _ => {
                let accent = color.map(|c| c.mix(cc(t, TITLE_TOP), 0.25));
                let tint = |base, adjust: fn(Color) -> Color| {
                    let base = cc(t, base);
                    accent.map_or(base, |c| base.mix(adjust(c), brightness))
                };
                (tint(CLIP_BORDER, |c| c.shade(-0.3)), tint(TITLE_TOP, |c| c),
                    tint(TITLE_TOP, |c| c.shade(-0.10)), tint(TITLE_BOTTOM, |c| c.shade(-0.18)),
                    cc(t, TITLE_TEXT), body)
            }
        }
    };
    let region = s.studio.then(|| Region::of(t, color.unwrap_or(Color::rgb(0x8e8e93)), selected, muted, brightness));
    let (edge, high, top, bottom, text, body) = region.as_ref()
        .map_or((edge, high, top, bottom, text, body), |r| (r.title, r.title, r.title, r.title, r.text, r.body));
    // Outline (rounded at the top only); a clip a few pixels wide keeps its colours to its edges.
<<<<<<< HEAD
    let outline = if s.studio { dim(t.grid.mix(Color::rgb(0x000000), 0.45)) } else { dim(t.s(0x03090d)) };
    let body_alpha=|c:Color| if s.studio {
        c.with_alpha(if kind == PickKind::Automation { AUTO_ALPHA } else { 255 })
    } else { c.with_alpha((48.0 + 64.0 * brightness).round() as u8) };
||||||| 1e1823b5
    let outline = dim(t.s(0x03090d));
    let body_alpha=|c:Color| c.with_alpha((48.0 + 64.0 * brightness).round() as u8);
=======
    let default_light = match kind {
        PickKind::Audio => t.playlist_waveform,
        PickKind::Automation => t.accent,
        _ => t.note_top,
    };
    let neon_ink = if s.neon_3036 {
        tint.or(color).and_then(|c| {
            let (h,s,_) = c.hsl();
            (s > 0.16).then(|| Color::from_hsl_pub(h,0.95,0.63,255))
        }).unwrap_or(default_light)
    } else { default_light };
    let (edge, high, top, bottom, text, body) = if s.neon_3036 && !muted {
        let rim = if selected { t.accent } else { dim(neon_ink) };
        (rim, rim.with_alpha(120), t.grid.mix(rim, 0.20), t.grid.mix(rim, 0.09), t.text, rim)
    } else { (edge, high, top, bottom, text, body) };
    let outline = if s.neon_3036 && !muted { edge } else if let Some(face) = flat_body.filter(|_| selected) {
        os_theme::fl::readable(t.accent, face, 0.35)
    } else { dim(t.s(0x03090d)) };
    let body_alpha=|c:Color| c.with_alpha((48.0 + 64.0 * brightness).round() as u8);
>>>>>>> ml-new
    let narrow = r.w < 8.0;
    let lemon = super::lemon(ui);
    // An automation clip's body lets the clips under it show through; its title strip stays solid.
    let see = |col: Color| if kind == PickKind::Automation { col.with_alpha(AUTO_ALPHA) } else { col };
    // Rect fills with the top corners knocked out (cheaper than rounded paths for hundreds of clips).
    if !s.graphite && lemon {
        ui.c.stroke_rrect(r, lk::r_btn(t).min(r.w / 2.0).min(r.h / 2.0), 1.0, outline);
    } else if !s.graphite {
        ui.c.stroke_rrect(r,0.0,1.0,outline);
    }
    let row = if track_on { t.grid } else { t.grid.mix(t.grid_gap, 0.5) };
    if !s.graphite && !narrow && !lemon {
        ui.c.fill_rect(Rect::new(r.x, r.y, 1.0, 1.0), row);
        ui.c.fill_rect(Rect::new(r.right() - 1.0, r.y, 1.0, 1.0), row);
    }
    let side = if narrow { 0.0 } else { 1.0 };
    let inner = Rect::new(r.x + side, r.y + 1.0, (r.w - 2.0 * side).max(1.0), r.h - 2.0);
    let title_h = TITLE_H - 2.0;
    // Edge colour behind the strip (its top corners in the outline's colour), then the highlight row and the gradient.
    // Lemon (spec: ui/lemon-design.md §7): a rounded tile with a flat title strip.
    let ir = (lk::r_btn(t) - 1.0).min(inner.w / 2.0).min(inner.h / 2.0);
    if s.graphite {
        let face = flat_body.unwrap_or(t.clip);
        if selected && !clean_selected && !s.fl_aero {
            ui.c.fill_rrect_matched(r, 2.0, os_theme::fl::readable(t.accent, face, 0.45));
        }
        let tile = if selected && !clean_selected { r.inset(1.0 / ui.c.scale) } else { r };
        // A slightly denser title band separates the clip name from the notes or waveform.
        if s.fl_aero {
            if kind == PickKind::Automation && !muted && track_on {
                ui.c.fill_rrect(tile,4.,face.with_alpha(69));
                ui.c.stroke_rrect(tile.inset(0.5),4.,1.,face.with_alpha(211));
            } else {
                os_ui::aero::glass(ui.c,tile,face.with_alpha(234),4.);
            }
            if selected { ui.c.stroke_rrect(r.inset(1.),4.,2.,t.accent); }
        } else if s.ml_clear {
            let line=1./ui.c.scale;
            ui.c.fill_cell(tile,if selected {t.text} else {t.window_border});
            let b=tile.inset(line);
            if !b.is_empty() {
                ui.c.fill_cell(b,face.mix(t.text,0.25));
                ui.c.fill_cell(Rect::new(b.x,b.y,b.w,b.h.min(TITLE_H)),face);
            }
        } else if s.ml_smooth {
            let radius = 3.0_f32.min(tile.w * 0.5).min(tile.h * 0.5);
            ui.c.fill_rrect_matched(tile, radius, if selected { t.text } else { face.shade(-0.26) });
            let body = tile.inset(1.0 / ui.c.scale);
            ui.c.fill_rrect_matched(body, (radius - 1.).max(0.), face);
            let band = Rect::new(body.x, body.y, body.w, body.h.min(TITLE_H));
            ui.c.push_clip(band);
            ui.c.fill_rrect_matched(body, (radius - 1.).max(0.), face.shade(-0.08));
            ui.c.pop_clip();
        } else {
            ui.c.fill_cell(tile, face.with_alpha(235));
            ui.c.fill_cell(Rect::new(tile.x, tile.y, tile.w, tile.h.min(TITLE_H)), face.shade(-0.10));
        }
        if clean_selected && !s.ml_smooth && !s.ml_clear {
            ui.c.fill_cell(Rect::new(tile.x, tile.y, tile.w, (1.0 / ui.c.scale).min(tile.h)),
                face.mix(Color::rgb(0xffffff), 0.65));
        }
    } else if lemon {
        ui.c.fill_rrect(Rect::new(inner.x, inner.y, inner.w, title_h + 1.0), ir, dim(top));
        if s.studio && inner.w > 2.0 * ir + 2.0 {
            // Light falls on its upper edge.
            ui.c.fill_rect(Rect::new(inner.x + ir, inner.y, inner.w - 2.0 * ir, 1.0), dim(top.mix(Color::rgb(0xffffff), 0.28)));
        }
    } else {
        ui.c.fill_rect(Rect::new(inner.x, inner.y, inner.w, title_h + 1.0), dim(edge));
    }
    if !s.graphite && !narrow && inner.w > 4.0 && !lemon {
        ui.c.fill_rect(Rect::new(inner.x, inner.y, 1.0, 1.0), outline);
        ui.c.fill_rect(Rect::new(inner.right() - 1.0, inner.y, 1.0, 1.0), outline);
    }
    if !s.graphite && inner.w > 3.0 && !lemon {
        // Round the shared edge with the gradient below at fractional display scales.
        ui.c.fill_cell(Rect::new(inner.x + 1.0, inner.y + 1.0, inner.w - 2.0, 1.0), dim(high));
        ui.c.fill_rect_gradient(Rect::new(inner.x + 1.0, inner.y + 2.0, inner.w - 2.0, title_h - 3.0), dim(top), dim(bottom), 0.0);
    }
    // Body: a slightly darker first row and a darker last row.
    // Let the waveform and notes fill the glass. The clip's identity and
    // interactive handles always return on hover, selection or editing.
    let full_preview = s.fl_aero && !take && !selected && !muted && track_on
        && s.playlist.hover_clip != Some(i) && c.name.is_none() && !c.position_locked
        && c.pitch_offset()==0 && c.compound.is_none() && c.gain_regions.is_empty()
        && crate::workspace_visibility::shown("visible_aero-clip-preview")
        && match c.source {
            ClipSource::Pattern(n)=>s.project.pattern(n).is_some_and(|p|!p.notes.is_empty()),
            ClipSource::Channel(ch)=>kind==PickKind::Audio && show_waveforms
                && c.stored_fade_in().is_none() && c.stored_fade_out().is_none()
                && s.project.channel(ch).and_then(|channel|channel.sample_path.as_deref())
                    .is_some_and(|path|s.playlist.request_wave(path).is_some()),
        };
    let body_top = r.y + if full_preview {3.} else {TITLE_H};
    let body_r = Rect::new(inner.x, body_top, inner.w, inner.bottom() - body_top);
    // The content is measured from the body's true edges (the drawn ones may be pulled in, `clip_draw_rect`).
    let body_at = Body { r: body_r, x: clip_x + f64::from(side), w: f64::from((full_w - 2.0 * side).max(1.0)) };
    let fill = if s.neon_3036 && !muted { dim(body).with_alpha((28. + 40. * brightness) as u8) } else { flat_body.unwrap_or_else(|| body_alpha(dim(body))) };
    if !s.graphite && lemon {
        ui.c.fill_rrect(body_r, ir, fill);
        ui.c.fill_rect(Rect::new(body_r.x, body_r.y, body_r.w, ir.min(body_r.h)), fill);
        if s.studio && kind != PickKind::Automation && body_r.h > 2.0 * ir + 8.0 {
            // The body darkens a little toward its foot.
            ui.c.fill_rect_gradient(Rect::new(body_r.x, body_r.y, body_r.w, body_r.h - ir), dim(body.mix(Color::rgb(0xffffff), 0.05)), dim(body), 0.0);
        }
    } else if !s.graphite {
        ui.c.fill_rect(body_r, fill);
        if flat_body.is_none() {
            ui.c.fill_rect(Rect::new(body_r.x, body_r.y, body_r.w, 1.0), dim(body.shade(-0.08)));
            ui.c.fill_rect(Rect::new(body_r.x, body_r.bottom() - 1.0, body_r.w, 1.0), dim(body.shade(-0.3)));
        }
    }

    ui.c.push_clip(inner.intersect(&g.grid));
    // Type icon (✕ when muted) and name; a narrow clip shows only its strip.
    let (ix, iy) = (inner.x + 3.0, inner.y + 2.0);
    let ic = if s.fl_aero { os_theme::fl_aero::INK } else if s.graphite { os_ui::kit::lemon::ink_on(flat_body.unwrap_or(t.clip)) } else { dim(text) };
    if !full_preview && r.w >= 12.0 {
        if muted {
            ui.c.line(ix, iy + 1.0, ix + 7.0, iy + 8.0, 1.2, ic);
            ui.c.line(ix + 7.0, iy + 1.0, ix, iy + 8.0, 1.2, ic);
        } else {
            // On whole pixels: a partial repaint draws it exactly as a full one (smooth scrolling stops between them).
            clip_kind_icon(ui, kind, Rect::new((ix - 0.5).round(), iy.round(), 10.0, 10.0), ic);
        }
    }
<<<<<<< HEAD
    if r.w > 16.0 {
        // Level with the icon (its middle is iy + 5).
        let nf = Font::new(12);
        let ty = iy + 5.0 - ui.c.cap_mid(nf);
        let mut name = pl::clip_name(s, c).into_owned();
        // An audio clip's own pitch after its name (spec: ui/audio-clip-pitch-reverse.md "What the owner sees").
        if let Some(p) = crate::clip_props::pitch_label(c).filter(|_| kind == PickKind::Audio) {
            name = format!("{name} {p}");
        }
        let (nf, x) = if s.studio { (Font::new(11).bold(), inner.x + 17.0) } else { (nf, inner.x + 14.0) };
        let ty = if s.studio { iy + 5.0 - ui.c.cap_mid(nf) } else { ty };
        ui.c.text_clip(nf, x, ty, inner.right() - 2.0 - x, ic, &name);
||||||| 1e1823b5
    if r.w > 16.0 {
        ui.c.text_clip(Font::new(12), inner.x + 14.0, inner.y - 1.0, inner.w - 16.0, ic, &pl::clip_name(s, c));
=======
    if !full_preview && r.w > 16.0 {
        let font = if s.ml_smooth { Font::new(11).bold() } else { Font::new(if s.graphite { 10 } else { 12 }) };
        let y = if s.graphite { r.y + (TITLE_H - ui.c.line_height(font)) / 2. } else { inner.y - 1. };
        let lock = c.position_locked && inner.w >= 27.0
            && crate::workspace_visibility::shown(pl::CLIP_LOCK_VISIBILITY);
        let reserved = if lock { 12.0 } else { 0.0 };
        let name = pl::clip_name(s, c);
        let name = if c.pitch_offset() != 0 && crate::workspace_visibility::shown(pl::clip_pitch::VISIBILITY) {
            std::borrow::Cow::Owned(format!("{} · {name}", pl::clip_pitch::label(c)))
        } else { name };
        ui.c.text_clip(font, inner.x + 14.0, y, inner.w - 16.0 - reserved, ic, &name);
        if lock {
            draw_padlock(ui.c, inner.right() - 7.0, inner.y + title_h / 2.0, 0.65, ic, true);
        }
>>>>>>> ml-new
    }
    // Content.
    let readable = |ink| if s.fl_aero && assigned.is_none() && !muted {
        if matches!(c.source, ClipSource::Pattern(_)) && matches!(c.track % 16, 2 | 4 | 12) {
            Color::rgb(0x46389c)
        } else { os_ui::aero::WHITE }
    } else if s.graphite { ic } else { flat_body.map_or(ink, |face| os_theme::fl::readable(ink, face, 0.45)) };
    let content = readable(if let Some(r) = &region { dim(r.content) } else if muted { dim(text).with_alpha(90) } else if s.neon_3036 { dim(neon_ink) } else { dim(cc(t, NOTE)) });
    if !(muted && kind == PickKind::Pattern) {
        match (kind, c.source) {
            (PickKind::Pattern, ClipSource::Pattern(n)) => {
                if t.style.vintage_2005 && flat_body.is_none() {
                    let visible = body_r.intersect(&g.grid);
                    let pitch = g.bar_w.max(8.0);
                    let mut x = body_at.x as f32
                        + ((visible.x - body_at.x as f32) / pitch).floor().max(0.0) * pitch;
                    let face = dim(body.mix(t.glyph, 0.20));
                    while x < visible.right() {
                        let block = Rect::new(x + 1.0, body_r.y + 1.0, pitch - 2.0, (body_r.h - 3.0).max(0.0))
                            .intersect(&body_r);
                        ui.c.fill_rect(block, face);
                        if block.h > 2.0 {
                            ui.c.fill_rect(Rect::new(block.x, block.y, block.w, 1.0), face.shade(0.16));
                        }
                        x += pitch;
                    }
                }
                pattern_notes(ui, s, g, c, n, body_at, content);
            }
            (PickKind::Audio, ClipSource::Channel(ch)) => {
                // The channel colour lifted by 80 (§2); without one the measured default.
<<<<<<< HEAD
                let wave = if let Some(r) = &region { r.content } else { tint.map_or(cc(t, WAVE), |c| offset(c, 80)) };
                let col = if muted { content } else { dim(wave) };
||||||| 1e1823b5
                let wave = tint.map_or(cc(t, WAVE), |c| offset(c, 80));
                let col = if muted { content } else { dim(wave) };
=======
                let wave = if s.neon_3036 { t.playlist_waveform } else { tint.map_or(cc(t, WAVE), |c| offset(c, 80)) };
                let col = if muted { content } else { readable(dim(wave)) };
>>>>>>> ml-new
                // Colorful waveforms colour a clip that plays; a muted one keeps its grey.
                let waves = (!muted).then(|| pl::transients::WaveColors::current().waves(t));
                if show_waveforms {
                    let ink = |color| readable(dim(color));
                    waveform(ui, s, g, c, ch, body_at, col, waves.as_ref().map(|w| (w, &ink as &dyn Fn(Color) -> Color)));
                }
                if !c.gain_regions.is_empty() && crate::workspace_visibility::shown(pl::range_gain::VISIBILITY) {
                    clip_gain_regions(ui, c, body_at, col);
                }
            }
            (PickKind::Automation, ClipSource::Channel(ch)) => {
                let col = if muted || s.studio { content } else { readable(dim(cc(t, CURVE))) };
                curve(ui, s, g, i, c, ch, body_at, flat_body.unwrap_or_else(|| dim(body)), col);
            }
            _ => {}
        }
    }
    if !c.muted && pl::clip_has_fade_handles(s, g, c) {
        fades(ui, s, g, i, c, body_at);
        if s.playlist.hover_clip == Some(i)
            && s.playlist.controls.fades
            && matches!(s.playlist.tool, pl::PlTool::Draw | pl::PlTool::Paint | pl::PlTool::Select)
            && let Some(handle) = pl::gain_handle(g, c)
        {
            let lit = s.playlist.hover_handle == Some(pl::Handle::Gain);
            if s.ml_smooth && let Some(edge) = pl::gain_edge(g, c, handle) {
                let line = Rect::new(edge.x, handle.bottom() - 1.0, edge.w, 1.0);
                ui.c.fill_cell(line, t.text.with_alpha(if lit { 165 } else { 75 }));
            }
            paint_gain_handle(ui, handle, lit);
        }
    }
    ui.c.pop_clip();
    if take {
        ui.c.push_clip(r.intersect(&g.grid));
        for (a,b) in crate::comping::used(s,c) {
            let x=g.x_of(a as f32);let w=(g.x_of(b as f32)-x).max(1.);
            let region=Rect::new(x,r.y,w,r.h);
            ui.c.fill_rect(region,ui.t.glyph.with_alpha(28));
            ui.c.fill_rect(Rect::new(x,r.bottom()-3.,w,3.),ui.t.glyph);
        }
        ui.c.pop_clip();
    }

}

/// A clip's body as drawn (`r`, its edges possibly pulled in by `PGeom::clip_draw_rect`) and its true left edge and
/// width, where the content is measured from: content positions are `x` plus a fixed offset, on the drawing grid
/// (`PGeom::xs64`).
#[derive(Clone, Copy)]
struct Body {
    r: Rect,
    x: f64,
    w: f64,
}

fn clip_gain_regions(ui: &mut Ui, clip: &Clip, body: Body, color: Color) {
    let Some((start, end)) = clip.window.filter(|(start, end)| start < end) else { return };
    let x = |ms| (body.x + ((ms - start) / (end - start) * body.w)) as f32;
    let band = Rect::new(body.r.x, body.r.y, body.r.w, body.r.h.clamp(0.0, 12.0));
    for region in &clip.gain_regions {
        let left = x(region.start.max(start));
        let right = x(region.end.min(end));
        if right <= left { continue; }
        let area = Rect::new(left, band.y, right - left, band.h).intersect(&band);
        ui.c.fill_rect(area, color.with_alpha(45));
        if area.w > 39.0 && area.h >= 11.0 {
            let label = format!("{:+.1} dB", region.db);
            ui.c.text_clip(Font::new(9), area.x + 2.0, area.y, area.w - 4.0, color, &label);
        }
    }
}

fn pattern_notes(ui: &mut Ui, s: &State, g: &PGeom, c: &Clip, n: u16, body: Body, col: Color) {
    let Some(p) = s.project.pattern(n) else { return };
    if p.notes.is_empty() {
        return;
    }
    let br = body.r;
    let (w0, wl) = pl::window(s, c);
    let (lo, hi) = p.notes.iter().fold((u16::MAX, 0u16), |(lo, hi), n| (lo.min(n.key), hi.max(n.key)));
    let span = f32::from(hi - lo + 1);
    let mut h = ((br.h - 4.0) / span).clamp(1.0, 3.0);
    // A drum pattern, several channels on one key: the Studio region gives each channel a lane, the first at the foot.
    let mut lanes: Vec<u16> = Vec::new();
    if s.studio && lo == hi {
        let mut last = None;
        for note in &p.notes {
            if last != Some(note.channel) && !lanes.contains(&note.channel) {
                lanes.push(note.channel);
            }
            last = Some(note.channel);
        }
        lanes.sort_unstable();
        if lanes.len() > 1 {
            h = ((br.h - 6.0) / lanes.len() as f32 * 0.55).clamp(1.0, 6.0);
        }
    }
    let usable = br.h - 4.0 - h;
    let step = (g.ppq / 4).max(1);
    // Only the notes reaching the painted part of the body.
    let Some(area) = ui.c.paint_bounds() else { return };
    let (x_min, x_max) = (area.x.max(br.x), area.right().min(br.right()));
    let ppt = f64::from(g.ppt)/c.pattern_rate();
    for note in &p.notes {
        let pos = f64::from(note.position);
        let len = f64::from(if note.length == 0 { step } else { note.length });
        if pos + len <= w0 || pos >= w0 + wl {
            continue;
        }
        let a = pos.max(w0) - w0;
        let b = (pos + len).min(w0 + wl) - w0;
        let x0 = pl::snap(body.x + a * ppt);
        let x1 = pl::snap(body.x + b * ppt).max(x0 + 1.0);
        if x1 < x_min || x0 > x_max {
            continue;
        }
        let k = if lanes.len() > 1 {
            lanes.binary_search(&note.channel).unwrap_or(0) as f32 / (lanes.len() - 1) as f32
        } else if span <= 1.0 { 0.5 } else { f32::from(note.key - lo) / (span - 1.0) };
        let y = pl::snap(f64::from(br.y) + 2.0 + f64::from(usable * (1.0 - k)));
        let y1 = pl::snap(f64::from(y) + f64::from(h));
        let color = match s.playlist.controls.note_color {
            0 => crate::piano_note_mode::custom_color(ui.t, note.group)
                .or_else(|| s.clip_colors.list.get(usize::from(note.group & 15)).copied().map(rgb)).unwrap_or_else(|| {
                let greens = [0x9fcf8d, 0x8dbfcf, 0xcfb18d, 0xc38dcf]; Color::rgb(greens[usize::from(note.group & 3)])
            }),
            1 => s.project.channel(note.channel).and_then(|c| c.color).map(rgb).unwrap_or(col),
            _ => p.color.map(rgb).unwrap_or(col),
        };
<<<<<<< HEAD
        // On a region's own colour the notes stand out as light.
        let color = if s.studio { color.mix(col, 0.8) } else { color };
        ui.c.fill_rect(Rect::new(x0, y, (x1 - x0 - 1.0).max(1.0), y1 - y), if c.muted { color.mix(ui.t.grid, 0.65) } else { color });
||||||| 1e1823b5
        ui.c.fill_rect(Rect::new(x0, y, (x1 - x0 - 1.0).max(1.0), y1 - y), if c.muted { color.mix(ui.t.grid, 0.65) } else { color });
=======
        // Keep pitch and rhythm legible over fully colored tiles, including Pattern color mode.
        let color = if s.graphite { color.mix(col, 0.84) } else { color };
        let note=Rect::new(x0,y,(x1-x0-1.0).max(1.0),y1-y);
        if s.fl_aero && !c.muted {
            ui.c.fill_rrect(note,0.7,color);
        } else {
            ui.c.fill_rect(note, if c.muted { color.mix(ui.t.grid, 0.65) } else { color });
        }
>>>>>>> ml-new
    }
}

fn paint_recording_wave(canvas: &mut os_ui::Canvas, wave: &crate::recording_wave::TakeWave,
    body: Rect, grid: Rect, origin_x: f32, pixels_per_tick: f32, ink: Color) {
    let area = body.intersect(&grid).intersect(&canvas.clip_rect());
    if area.is_empty() || !canvas.visible(area) { return; }
    let left = area.x.floor();
    let width = (area.right().ceil() - left) as usize;
    let ticks_per_pixel = 1.0 / f64::from(pixels_per_tick);
    let columns = wave.columns(f64::from(left - origin_x) * ticks_per_pixel, ticks_per_pixel, width);
    canvas.push_clip(area);
    let mid = body.cy();
    let scale = body.h * 0.5;
    for (i, peak) in columns.into_iter().enumerate() {
        if let Some((lo, hi)) = peak {
            let top = mid - hi.clamp(0.0, 1.0) * scale;
            let bottom = mid - lo.clamp(-1.0, 0.0) * scale;
            canvas.fill_rect(Rect::new(left + i as f32, top, 1.0, (bottom - top).max(1.0)), ink);
        }
    }
    canvas.pop_clip();
}

/// The clip's part of the sample: every device-pixel column spans the minimum to the maximum of its samples, times
/// the clip's fades and gain, filled as one anti-aliased shape (§2, §9a). With `colours` (the colourful waveforms
/// setting, and how the clip dims its colours) each column takes the colour of the frames behind it.
#[allow(clippy::too_many_arguments)]
fn waveform(ui: &mut Ui, s: &State, g: &PGeom, c: &Clip, ch: u16, body: Body, col: Color, colours: Option<(&Waves, &dyn Fn(Color) -> Color)>) {
    let Some(channel) = s.project.channel(ch) else { return };
    let Some(path) = channel.sample_path.as_deref() else { return };
    if let Some(preview) = &s.playlist.after_wave
        && preview.clip == *c && preview.arrangement == s.project.arrangement_index()
        && crate::workspace_visibility::shown(crate::signal_tools::AFTER) {
        let map=s.project.tempo_map(s.tempo);
        let w=&preview.wave;
        let start=map.seconds(f64::from(c.position));
        let Some(bounds)=ui.c.paint_bounds() else { return };
        let left=body.x.max(f64::from(bounds.x)).max(f64::from(body.r.x));
        let right=(body.x+body.w).min(f64::from(bounds.right())).min(f64::from(body.r.right()));
        let mut x=left;
        while x<right {
            let frame=|x:f64| ((map.seconds(f64::from(c.position)+(x-body.x)/f64::from(g.ppt))-start).max(0.)*f64::from(w.rate)) as usize / w.per;
            let a=frame(x).min(w.peaks.len()); let b=frame(x+1.).saturating_add(1).min(w.peaks.len());
            if let Some(peaks)=w.peaks.get(a..b).filter(|v|!v.is_empty()) {
                let (lo,hi)=peaks.iter().fold((0f32,0f32),|(l,h),&(a,b)|(l.min(a),h.max(b)));
                let amp=(body.r.h/2.-1.).max(0.);
                ui.c.line(x as f32,body.r.cy()-hi.clamp(-1.,1.)*amp,x as f32,body.r.cy()-lo.clamp(-1.,1.)*amp,1.,col);
            }
            x+=1.;
        }
        return;
    }
    let Some(w) = s.playlist.request_wave(path) else { return };
    let Some(area) = ui.c.paint_bounds() else { return };
    // A reversed clip is drawn from its window's end backwards, and a pitch that changes the speed runs through the
    // sample that much faster, stopping at the window's end: the drawing shows what plays (spec:
    // ui/audio-clip-pitch-reverse.md "What the owner sees").
    let (w0, w1) = pl::window(s, c);
    let rev = c.reversed();
    let ppt = f64::from(g.ppt);
    let ms_per_tick = pl::to_src(s, c.source, 1.0) * crate::edit::playlist::clip_pitch_speed(&s.session, c);
    // The sample's millisecond `d` px into the body, or `None` past the window.
    let at = move |d: f64| -> Option<f64> {
        let ms = d / ppt * ms_per_tick;
        (ms <= w1 - w0 + 1e-9).then_some(if rev { w1 - ms } else { w0 + ms })
    };
    let frames_per_ms = f64::from(w.rate) / 1000.0;
    let br = body.r;
    let mid = f64::from(br.y) + f64::from(br.h) / 2.0;
    let amp = f64::from(br.h / 2.0 - 2.0);
    // Columns one device pixel wide, counted from the body's left edge (so a repaint of a strip draws the columns a
    // whole repaint draws), over the painted part and a few columns beyond it (the shape's ends change the pixels
    // next to them).
    let px = 1.0 / f64::from(ui.c.scale.max(1.0));
    let (lo, hi) = (f64::from(area.x) - 3.0 * px, f64::from(area.right()) + 3.0 * px);
    let j0 = ((lo - body.x) / px).floor().max(0.0);
    let j1 = ((hi - body.x) / px).ceil();
    let x1 = (body.x + body.w).min(body.x + j1 * px);
    if body.x + j0 * px >= x1 {
        return;
    }
    // From the clip's start (the body starts a pixel in).
    let side = body.x - g.x64(f64::from(c.position));
    // The fades count the song's milliseconds (`pl::ms_px`), the window the sample's.
    let fade_ms = pl::fade_ms_per_tick(s);
    let total_ms = f64::from(c.length) * fade_ms;
    let (fin, fout, gain) = (c.stored_fade_in(), c.stored_fade_out(), f64::from(c.gain()));
    let normalize = channel.sound.fx.normalize && w.frames > 3 && w.source_peak.is_finite() && w.source_peak > 0.0;
    let normalization_gain = if normalize { f64::from(w.source_peak).recip() } else { 1.0 };
    // Gain of the fades `d` px into the body (the engine's law, os_model::fade_curve).
    let shape = |d: f64| -> f64 {
        let ms = (side + d) / ppt * fade_ms;
        let mut k = gain;
        if let Some((l, t)) = fin {
            k *= os_model::fade_curve(ms / f64::from(l), f64::from(t));
        }
        if let Some((l, t)) = fout {
            k *= os_model::fade_curve((total_ms - ms) / f64::from(l), f64::from(t));
        }
        k
    };
    let detail=crate::prefs::text("playlist_wave_detail").and_then(|v|v.parse::<u8>().ok()).unwrap_or(0);
    let fine=if detail>0 && ms_per_tick*frames_per_ms/ppt*px < w.per as f64 {
        if w.fine.borrow().is_none() {
            s.playlist.request_fine(path);
        }
        w.fine.borrow().clone()
    }else{None};
    // Peaks from `da` to `db` px into the body.
    let reversed = channel.sound.fx.flags & os_model::SampleFx::REVERSE != 0;
    let range = |da: f64, db: f64| -> Option<(f32, f32)> {
        let ms_a = w0 + da / ppt * ms_per_tick;
        let ms_b = w0 + db / ppt * ms_per_tick;
        let (ms_a,ms_b)=if reversed{let end=w.frames as f64/frames_per_ms;((end-ms_b).max(0.),(end-ms_a).max(0.))}else{(ms_a,ms_b)};
        if let Some(sample)=&fine {
            let per=if detail==1 {8} else {1};
            let a=(ms_a*frames_per_ms).max(0.) as usize/per*per;
            let b=(((ms_b*frames_per_ms).max(0.) as usize).div_ceil(per)*per).max(a+1).min(sample.frames());
            if a>=b {return None;}
            return Some(sample.left[a..b].iter().zip(&sample.right[a..b]).fold((f32::MAX,f32::MIN),|(lo,hi),(&l,&r)|{let v=(l+r)*0.5;(lo.min(v),hi.max(v))}));
        }
        let fa = (ms_a * frames_per_ms).max(0.0) as usize / w.per;
        let fb = ((ms_b * frames_per_ms).max(0.0) as usize / w.per).max(fa + 1);
        if fa >= w.peaks.len() {
            return None;
        }
        let fb = fb.min(w.peaks.len());
        // Cap the work per column when zoomed far out.
        let stride = ((fb - fa) / 32).max(1);
        Some(w.peaks[fa..fb].iter().step_by(stride).fold((f32::MAX, f32::MIN), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b))))
    };
    let n = ((x1 - body.x) / px - j0).ceil().max(0.0) as usize;
    let mut top: Vec<(f32, f32)> = Vec::with_capacity(n + 2);
    let mut bottom: Vec<(f32, f32)> = Vec::with_capacity(n + 2);
    let mut j = j0;
    let mut x = body.x + j * px;
    while x < x1 {
        let d = j * px;
        let Some((lo, hi)) = range(d, d + px) else { break };
        let k = shape(d + px * 0.5) * amp;
        let y = |peak: f32| mid - (f64::from(peak) * normalization_gain).clamp(-1.0, 1.0) * k;
        let (mut yt, mut yb) = (y(hi), y(lo));
        // Keep a hairline where the column is flat (a DC sample, silence).
        if yb - yt < 0.7 {
            let m = (yt + yb) / 2.0;
            (yt, yb) = (m - 0.35, m + 0.35);
        }
        let (yt, yb) = (pl::snap(yt), pl::snap(yb));
        let xm = pl::snap((x + px * 0.5).min(x1));
        if top.is_empty() {
            top.push((pl::snap(x), yt));
            bottom.push((pl::snap(x), yb));
        }
        top.push((xm, yt));
        bottom.push((xm, yb));
        j += 1.0;
        x = body.x + j * px;
    }
    let (Some(&(_, yt)), Some(&(_, yb))) = (top.last(), bottom.last()) else { return };
    let x = pl::snap(x.min(x1));
    top.push((x, yt));
    bottom.push((x, yb));
    let mut outline = top;
    outline.extend(bottom.into_iter().rev());
    // Colorful waveforms (spec: ui/settings-choices.md "Display: Colorful waveforms (2026-10-16)"): the same shape,
    // each device-pixel column in the colour of the frames it shows; silence keeps the plain colour.
    let tones = colours.filter(|(w, _)| w.on()).and_then(|_| s.playlist.tones(path));
    // Boosted peaks may exceed full scale; contain all waveform drawing in the clip body.
    ui.c.push_clip(br);
    match (colours, tones) {
        (Some((waves, dim)), Some(tones)) => {
            let frames = |d: f64| at(d).unwrap_or(if rev { w0 } else { w1 }) * frames_per_ms;
            ui.c.fill_polygon_columns(&outline, &mut |x| {
                let d = ((f64::from(x) - body.x) / px).floor() * px;
<<<<<<< HEAD
                let (fa, fb) = (frames(d), frames(d + px));
                let t = tones.span(fa.min(fb), fa.max(fb));
||||||| 1e1823b5
                let t = tones.span(frames(d), frames(d + px));
=======
                let (start, end) = (frames(d), frames(d + px));
                let (start, end) = if reversed { (w.frames as f64 - end, w.frames as f64 - start) }
                    else { (start, end) };
                let t = tones.span(start, end);
>>>>>>> ml-new
                waves.colour(t.centroid(), t.band_powers()).map_or(col, dim)
            });
        }
        _ => ui.c.fill_polygon(&outline, col),
    }
    ui.c.pop_clip();
}

fn clip_adjustment(ui: &mut Ui, s: &State, g: &PGeom, edit: pl::ClipAdjustment) {
    match edit {
        pl::ClipAdjustment::Fade { clip, out } => {
            let Some(clip) = pl::clips(s).get(clip) else { return };
            let (left, right) = pl::fade_xs(s, g, clip);
            let fade = if out { clip.stored_fade_out() } else { clip.stored_fade_in() };
            if fade.is_some() {
                let body = g.body(clip);
                let x = if out { right - 1.0 } else { left };
                ui.c.fill_rect(Rect::new(x, body.y, 1.0, (body.h - 1.0).max(0.0)), ui.t.tx(0xffffff).with_alpha(70));
            }
        }
        pl::ClipAdjustment::Gain(index) => {
            let Some(clip) = pl::clips(s).get(index) else { return };
            let Some(bounds) = pl::clip_gain_readout_bounds(s, g, clip) else { return };
            let label = pl::handle_hint(clip, pl::Handle::Gain);
            ui.c.fill_rrect(bounds, 4.0, ui.t.sunken);
            ui.c.stroke_rrect(bounds, 4.0, 1.0, ui.t.splitter);
            ui.c.text_center(Font::new(11), bounds, ui.t.text, &label);
        }
    }
}

/// Draw the half-disc at the same position used for pointer hit testing.
fn paint_gain_handle(ui: &mut Ui, handle: Rect, lit: bool) {
    if ui.t.style.ml_smooth && handle.w > 10. {
        let tab = handle.inset(1.);
        ui.c.fill_rrect(tab, 3., ui.t.sunken.with_alpha(if lit { 245 } else { 190 }));
        ui.c.fill_rrect(Rect::new(tab.cx() - 5., tab.cy() - 1., 10., 2.), 1., ui.t.text);
        return;
    }
    let radius = if lit { handle.h } else { handle.h - 1.0 };
    let points: [(f32, f32); 9] = std::array::from_fn(|i| {
        let angle = std::f32::consts::PI * i as f32 / 8.0;
        (handle.cx() - radius * angle.cos(), handle.bottom() - radius * angle.sin())
    });
    let color = ui.t.tx(0xffffff).with_alpha(if lit { 255 } else { 215 });
    ui.c.fill_polygon(&points, color);
}

/// An audio clip's fade curves, and its handles while the mouse is over it (§9a): fade triangles at the top
/// corners (at the fades' ends) and tension rings in the middle of each curve. A crossfade is drawn by its later clip, over both bodies: an X of the two fades across the overlap, with its handle
/// in the middle.
fn fades(ui: &mut Ui, s: &State, g: &PGeom, i: usize, c: &Clip, edges: Body) {
    let body = edges.r;
    if body.w < 12.0 || body.h < 10.0 {
        return;
    }
    let white = ui.t.tx(0xffffff);
    let hovered = s.playlist.hover_clip == Some(i);
    let lit = |h: pl::Handle| hovered && s.playlist.hover_handle == Some(h);
    let (fx_in, fx_out) = pl::fade_xs(s, g, c);
    // Points on the drawing grid, from the body's true edges (`Body`).
    let (bottom, h) = (f64::from(body.bottom()), f64::from(body.h));
    let curve = |ui: &mut Ui, xa: f64, xb: f64, t: f32, out: bool| {
        let n = ((xb - xa) / 2.0).ceil().max(2.0) as usize;
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|k| {
                let u = k as f64 / n as f64;
                let x = if out { 1.0 - u } else { u };
                (pl::snap(xa + (xb - xa) * u), pl::snap(bottom - os_model::fade_curve(x, f64::from(t)) * h))
            })
            .collect();
        ui.c.polyline(&pts, 1.4, white.with_alpha(230));
    };
    // This clip's crossfade with an earlier clip, and whether a later clip draws this clip's fade-out in its own.
    let xf = pl::crossfade(s, g, i);
    let later = os_model::crossfade::partner_after(&s.project, pl::clips(s), i).filter(|&b| pl::crossfade(s, g, b).is_some());
    if let Some((_, t)) = c.stored_fade_in() {
        if xf.is_none() {
            curve(ui, edges.x, f64::from(fx_in), t, false);
        }
    }
    if let Some((_, t)) = c.stored_fade_out() {
        if later.is_none() {
            curve(ui, f64::from(fx_out), edges.x + edges.w, t, true);
        }
    }
    if let Some(xf) = xf {
        curve(ui, edges.x, f64::from(xf.x1), xf.t_in, false);
        curve(ui, edges.x, f64::from(xf.x1), xf.t_out, true);
    }
    // Handles only while the mouse is over the clip (as FL): white, brighter on the one under the mouse.
    if !hovered || !s.playlist.controls.fades {
        return;
    }
    let col = |h: pl::Handle| if lit(h) { white } else { white.with_alpha(215) };
    let (a, b) = pl::fade_handles(s, g, c);
    ui.c.fill_polygon(&[(a.x, a.y), (a.right(), a.y), (a.x, a.bottom())], col(pl::Handle::FadeIn));
    ui.c.fill_polygon(&[(b.right(), b.y), (b.x, b.y), (b.right(), b.bottom())], col(pl::Handle::FadeOut));
    if hovered {
        // The crossfade's handle: a big filled circle at the later clip's gain in the middle, a small ring at the
        // earlier clip's (§9a); where they meet the ring shows inside the circle.
        if let Some(xf) = xf.filter(|xf| xf.x1 - xf.x0 > 10.0) {
            let (hx, hy, ry) = pl::xfade_handle(g, c, &xf);
            let on = lit(pl::Handle::Crossfade);
            ui.c.fill_circle(hx, hy, if on { pl::XFADE_R + 1.0 } else { pl::XFADE_R }, col(pl::Handle::Crossfade));
            ui.c.fill_circle(hx, ry, 2.5, ui.t.s(0x1c2328).with_alpha(200));
            ui.c.stroke_circle(hx, ry, 2.5, 1.1, white);
        }
        for (h, on, xa, xb, out) in [
            (pl::Handle::TensionIn, c.stored_fade_in().filter(|_| !pl::managed(s, c, false)), body.x, fx_in, false),
            (pl::Handle::TensionOut, c.stored_fade_out().filter(|_| !pl::managed(s, c, true)), fx_out, body.right(), true),
        ] {
            let Some((_, t)) = on else { continue };
            if xb - xa <= 10.0 {
                continue;
            }
            let (mx, my) = pl::fade_mid(body, xa, xb, t, out);
            if lit(h) {
                ui.c.fill_circle(mx, my, 5.5, white);
            } else {
                ui.c.fill_circle(mx, my, 4.0, ui.t.s(0x1c2328).with_alpha(200));
                ui.c.stroke_circle(mx, my, 4.0, 1.3, white);
                ui.c.line(mx - 2.2, my + 2.2, mx + 2.2, my - 2.2, 1.1, white);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn curve(ui: &mut Ui, s: &State, g: &PGeom, i: usize, c: &Clip, ch: u16, edges: Body, bg: Color, col: Color) {
    let Some(a) = s.project.automation(ch) else { return };
    if a.points.is_empty() {
        return;
    }
    let Some(paint) = ui.c.paint_bounds() else { return };
    let body = edges.r;
    // A point every 2 px from the body's left edge (so a repaint of a strip draws the points a whole repaint draws),
    // over the painted part and a few points beyond it (the line's ends change the pixels next to them).
    let (lo, hi) = (f64::from(paint.x) - 8.0, f64::from(paint.right()) + 8.0);
    let k0 = ((lo - edges.x) / 2.0).floor().max(0.0);
    let x1 = (edges.x + edges.w).min(edges.x + 2.0 * ((hi - edges.x) / 2.0).ceil());
    let x0 = edges.x + 2.0 * k0;
    if x0 > x1 {
        return;
    }
    // The beat under content x (measured from the clip's start, as `pl::beat_at`).
    let (w0, _) = pl::window(s, c);
    let clip_x = g.x64(f64::from(c.position));
    let beat = |x: f64| w0 + (x - clip_x) / f64::from(g.ppt) / f64::from(g.ppq);
    let point = |x: f64| (pl::snap(x), pl::value_y(body, a.value_at(beat(x)).unwrap_or(0.0)));
    let mut pts = Vec::new();
    let mut k = k0;
    while edges.x + 2.0 * k <= x1 {
        pts.push(point(edges.x + 2.0 * k));
        k += 1.0;
    }
    pts.push(point(x1));
    let (x0, x1) = (pl::snap(x0), pl::snap(x1));
    let mut area = pts.clone();
    area.push((x1, body.bottom()));
    area.push((x0, body.bottom()));
    let overlay = g.automation_overlay_row(c).is_some();
    let aero = s.fl_aero && !overlay && !c.muted && pl::track_on(s,c.track);
    if aero {
        ui.c.fill_polygon(&area,bg.mix(os_ui::aero::lime(ui.c),0.42).with_alpha(131));
        ui.c.polyline(&pts,3.,os_theme::fl_aero::INK.with_alpha(105));
        ui.c.polyline(&pts,1.6,Color::rgb(0xeeff45));
    } else {
        ui.c.fill_polygon(&area, if overlay {col.with_alpha(18)} else {bg.shade(0.07).with_alpha(24)});
        ui.c.polyline(&pts, 1.5, col);
    }
    // Points and tension handles while the mouse is over the clip (§8).
    let selection = s.playlist.selected_points.as_ref().filter(|(ch, _)| c.source == ClipSource::Channel(*ch));
    let handles = s.playlist.hover_clip == Some(i) || selection.is_some();
    let labels = crate::workspace_visibility::shown(crate::playlist_controls::VALUE_LABELS);
    if handles || labels || aero {
        for (k, p) in a.points.iter().enumerate() {
            let px = pl::point_x(s, g, c, p.beat);
            if px < body.x - 4.0 || px > body.right() + 4.0 {
                continue;
            }
            let py = pl::value_y(body, p.value);
            if labels && body.h >= 12. && px >= paint.x - 100. && px < paint.right() + 100. {
                let font = Font::new(10);
                let label = pl::value_text(s, ch, p.value);
                let width = ui.c.text_width(font, &label).min(body.w);
                let left = (px - width * 0.5).clamp(body.x, (body.right() - width).max(body.x));
                let top = (py - 15.).clamp(body.y, body.bottom() - 12.);
                ui.c.text_clip(font, left, top, width + 1., ui.t.text, &label);
            }
            if !handles {
                if aero {
                    ui.c.fill_circle(px,py,3.3,os_theme::fl_aero::INK.with_alpha(162));
                    ui.c.fill_circle(px,py,2.6,os_ui::aero::WHITE);
                }
                continue;
            }
            ui.c.fill_circle(px, py, 4.0, if selection.is_some_and(|(_, points)| points.contains(p)) { col } else { bg.with_alpha(255) });
            ui.c.stroke_circle(px, py, 4.0, 1.5, col);
            if k > 0 {
                let q = a.points[k - 1];
                let x_a = pl::point_x(s, g, c, q.beat);
                if p.mode.has_tension() && p.mode != AutoMode::Hold && px - x_a > 16.0 {
                    let mid = (q.beat + p.beat) / 2.0;
                    let hx = pl::point_x(s, g, c, mid);
                    let hy = pl::value_y(body, a.value_at(mid).unwrap_or(0.0));
                    ui.c.stroke_circle(hx, hy, 2.5, 1.0, col.with_alpha(200));
                }
            }
        }
    }
}

pub(crate) fn draw_padlock(c: &mut os_ui::Canvas, x: f32, y: f32, scale: f32, ink: Color, locked: bool) {
    c.fill_rrect(Rect::new(x - 5. * scale, y - 2. * scale, 10. * scale, 8. * scale), 1.5 * scale, ink);
    let closed = [(-3., -2.), (-3., -5.), (-1.5, -7.), (1.5, -7.), (3., -5.), (3., -2.)];
    // End the free side high enough to leave a visible gap even on narrow mixer strips.
    let open = [(-3., -5.), (-2.7, -6.), (-1.7, -6.8), (0., -7.1),
        (1.7, -6.8), (2.7, -6.), (3., -4.9), (3., -1.7)];
    let point = |(dx, dy)| (x + dx * scale, y + dy * scale);
    if locked {
        c.polyline(&closed.map(point), 1.6 * scale, ink);
    } else {
        c.polyline(&open.map(point), 1.6 * scale, ink);
    }
}

/// A compact octave with stable pixel-width lines and pitch-specific activity.
pub(crate) fn mini_keyboard(c:&mut os_ui::Canvas,t:&os_theme::Palette,badge:Rect,notes:u16){
    // Layout in device pixels, not fractional logical key heights. The frame and
    // separators remain exactly one pixel, independently of track height and DPI.
    let scale=c.scale;
    let (x0,y0,x1,y1)=((badge.x*scale).round() as i32,(badge.y*scale).round() as i32,
        (badge.right()*scale).round() as i32,(badge.bottom()*scale).round() as i32);
    let rect=|x:i32,y:i32,w:i32,h:i32|Rect::new(x as f32/scale,y as f32/scale,w as f32/scale,h as f32/scale);
    let (x,y,w,h)=(x0+1,y0+1,x1-x0-2,y1-y0-2);
    if w<1||h<1{return;}
    let frame=t.playlist_key_frame;
    let white=t.playlist_key_white;
    let separator=t.playlist_key_separator;
    let ink=t.playlist_key_black;
    c.fill_rrect_matched(rect(x0,y0,x1-x0,y1-y0),2./scale,frame);
    let keys=rect(x,y,w,h);
    c.fill_cell(keys,white);
    if h<14{
        for i in 1..3{c.fill_cell(rect(x,y+h*i/3,(w*3/5).max(1),1),if notes!=0{t.playlist_key_black_active}else{ink});}
        if notes!=0{c.fill_cell(rect(x+w-1,y,1,h),t.playlist_key_white_active);}
        return;
    }
    let edge=|i:i32|y+(i*h+3)/7;
    let white_notes=[11,9,7,5,4,2,0];
    for (i,note) in white_notes.into_iter().enumerate(){
        if notes&(1<<note)==0{continue;}
        let top=edge(i as i32);let bottom=edge(i as i32+1);
        // Opaque and uniform over the entire key, including its exposed edge.
        c.fill_cell(rect(x,top,w,(bottom+1).min(y+h)-top),t.playlist_key_white_active);
    }
    for i in 1..7 {
        if notes&((1<<white_notes[i-1])|(1<<white_notes[i]))==0 {
            c.fill_cell(rect(x,edge(i as i32),w,1),separator);
        }
    }
    let black_h=((h as f32*0.6/7.).round() as i32).max(1);
    let black_w=((w as f32*0.62).round() as i32).max(1);
    for (boundary,note) in [(1,10),(2,8),(3,6),(5,3),(6,1)]{
        let top=edge(boundary)-black_h/2;
        c.fill_cell(rect(x,top,black_w,black_h),if notes&(1<<note)!=0{t.playlist_key_black_active}else{ink});
    }
}

/// Shared with the theme preview; strength is resolved once when loading a theme.
pub(crate) fn activity_halo(c:&mut os_ui::Canvas,t:&os_theme::Palette,face:Rect,radius:f32) {
    if t.appearance.playlist_halo_visible==Some(false){return;}
    let strength=t.appearance.playlist_halo_strength.unwrap_or(1.);
    let color=|a:f32|t.playlist_activity_halo.with_alpha((a*strength).round().clamp(0.,255.) as u8);
    let scale=c.scale;
    c.fill_rrect_matched(face,radius,color(15.));
    c.stroke_rrect(face.inset(0.5/scale),radius,1./scale,color(115.));
    c.stroke_rrect(face.inset(1.5/scale),(radius-1./scale).max(0.),2./scale,color(42.));
}

fn mute_led(ui: &mut Ui, led: Rect, on: bool, hovered: bool, vintage: bool) {
    if ui.t.style.graphite {
        super::mixer::preview_enable_square(ui, led.cx(), led.cy(), on);
        return;
    }
    if vintage {
        let r = Rect::new(led.cx() - 7., led.cy() - 7., 14., 14.);
        if on { crate::vintage_rack_art::led_on(ui.c, r); } else { crate::vintage_rack_art::led_off(ui.c, r); }
    } else {
        // Match the registered hit target so crossing its interior cannot change the LED during a partial paint.
        os_ui::kit::led(ui.c, ui.t, led.cx(), led.cy(), 6.0, os_ui::kit::State::hover(hovered).with_on(on));
    }
}

/// Draw the name inside the space left by the header controls, including glyph overhangs.
fn header_name(
    c: &mut os_ui::Canvas, bounds: Rect, upper_controls: Option<Rect>,
    sizes: &[u16], vintage: bool, centered: bool, ink: Color, name: &str,
) {
    let max_size = if c.fl_aero { 14 } else if c.graphite { 12 } else { u16::MAX };
    let Some((font, height)) = sizes.iter().copied().filter(|&size| size <= max_size).find_map(|size| {
        let font = if vintage { Font::vintage(size) } else if c.fl_aero {Font::new(size).bold()} else { Font::new(size) };
        let height = c.line_height(font);
        (height <= bounds.h).then_some((font, height))
    }) else {
        return;
    };
    let y = if centered { bounds.cy() - height / 2.0 } else { bounds.y };
    let right = upper_controls
        .filter(|r| r.y < y + height + 2.0 && r.bottom() > y - 2.0)
        .map_or(bounds.right(), |r| bounds.right().min(r.x - 2.0));
    if right <= bounds.x {
        return;
    }
    c.push_clip(Rect::new(bounds.x, y, right - bounds.x, height));
    c.text(font, bounds.x, y, ink, name);
    c.pop_clip();
}

/// Track face, grouped corners and direct instrument/recording controls.
fn header(ui: &mut Ui, s: &State, f: &FrameInfo, g: &PGeom, row: u16, heads: Rect, level: Option<Level>) {
    let (x, w) = (heads.x, heads.w);
    const INDENT: f32 = 6.0;
    const RADIUS: f32 = 4.0;
    let t = ui.t;
    let (y, h) = (g.y_of(row), g.rows.expanded_height(row));
    let strip = g.rows.strip(row);
    let leader = pl::group_track(s, row);
    let lead = pl::is_group_track(s, row);
    let member = leader.is_some();
    let next_member = pl::track_info(s, row + 1).is_some_and(|x| x.grouped);
    let joins_below = (lead || member) && next_member;
    let on = pl::track_on(s, row);
    // A member takes its group track's colour, so the block reads as one.
    let colored = crate::attached_mixer::owner(s,row).and_then(|n|crate::mixer::track(s,n)).and_then(|m|m.color).or_else(||s.mixer.recording.live.iter().find(|l|l.row==row).and_then(|l|l.color).or_else(||pl::track_info(s, leader.unwrap_or(row)).and_then(|i| i.color))).map(rgb);
<<<<<<< HEAD
    let neutral_card = s.studio || colored.is_none() && !crate::attached_mixer::active(s) && !s.vintage_2005;
    let chosen = s.playlist.header_selection.contains(&row) || crate::attached_mixer::owner(s,row)==Some(s.selected_mixer);
    let base = if s.studio { if chosen { t.button } else { t.track_header } } else {colored.unwrap_or(if neutral_card {t.track_header.shade(-0.16)}else{t.track_header})};
||||||| 1e1823b5
    let neutral_card = colored.is_none() && !crate::attached_mixer::active(s) && !s.vintage_2005;
    let base = colored.unwrap_or(if neutral_card {t.track_header.shade(-0.16)}else{t.track_header});
=======
    let flat = t.appearance.assigned_colors.playlist_tracks.fill(t.track_header, colored);
    let neutral_card = colored.is_none() && !s.vintage_2005;
    let base = colored.unwrap_or(if neutral_card {t.track_header.shade(-0.16)}else{t.track_header});
>>>>>>> ml-new
    let base = if s.playlist.header_selection.contains(&row) { base.shade(0.1) } else { base };
    let base = if on { base } else { base.mix(t.grid_gap, 0.4) };
    let (bx, bw) = if member { (x + INDENT, w - INDENT) } else { (x, w) };
    let gap = if s.graphite { 0.0 } else if strip || s.vintage_2005 { 1.0 } else { 3.0 };
    let bh = h - gap;
    let hr = Rect::new(bx, y, bw, bh);
    if member {
        let guide = colored.unwrap_or(t.glyph).mix(t.grid_gap, 0.4);
        ui.c.fill_rect(Rect::new(x + 2.0, y, 2.0, h), guide);
    }
    // Flat faces: spacing and rounded corners separate tracks without a beveled rim.
    let face = if s.ml_clear {
        let base=colored.unwrap_or_else(||os_theme::ml_clear::track(usize::from(row)));
        if s.playlist.header_selection.contains(&row) { t.name_button_sel }
        else { t.track_header.mix(base,if on {0.17} else {0.04}) }
    } else if s.graphite {
        if s.playlist.header_selection.contains(&row) { t.track_header.shade(0.10) }
        else if !on { t.track_header.shade(-0.15) } else { t.track_header }
    } else { flat.unwrap_or_else(|| if t.style.vintage_2005 && colored.is_none() { Color::rgb(0x5f686d) } else { base }) };
    let k = if t.style.vintage_2005 || s.graphite { 0.0 } else if super::lemon(ui) { lk::r_btn(t) + 1.0 } else { RADIUS }.min(bh / 2.0);
    // Match the clip's device-pixel bounds. Fractional window positions and DPI
    // scaling otherwise leave different coverage on the left and right edges.
    let scale=ui.c.scale;
    let pixel=|v:f32|(v*scale).round()/scale;
    let face_rect=Rect::new(pixel(hr.x),pixel(hr.y),pixel(hr.right())-pixel(hr.x),pixel(hr.bottom())-pixel(hr.y));
    // Whole device pixels: squared corners would otherwise round differently as the tracks scroll.
    let k=if s.studio {pixel(k)} else {k};
    let rim=face.shade(0.06);
    // Reuse identical corner coverage on both sides, without cap/straight-edge seams.
    if s.graphite {
        if s.fl_aero { os_ui::aero::glass(ui.c,face_rect,face.mix(os_ui::aero::SKY,0.28),6.); }
        else { ui.c.fill_cell(face_rect, face); }
        let rail = colored.unwrap_or_else(|| if s.fl_aero { os_theme::fl_aero::track(usize::from(row)) } else if s.ml_clear { os_theme::ml_clear::track(usize::from(row)) } else if s.ml_smooth { t.knob_ring } else { graphite_track_color(row) });
        if s.ml_smooth {
            ui.c.fill_cell(Rect::new(face_rect.x, face_rect.bottom() - 1. / scale, face_rect.w, 1. / scale), t.window_border);
        }
        ui.c.fill_cell(Rect::new(face_rect.x, face_rect.y, 5.0, face_rect.h), rail);
    } else if neutral_card {
        // A flat, single-device-pixel rim makes uncolored cards legible without bevels.
        ui.c.fill_rrect_matched(face_rect,k,rim);
        ui.c.fill_rrect_matched(face_rect.inset(1./scale),(k-1./scale).max(0.),face);
    } else {ui.c.fill_rrect_matched(face_rect, k, face);}
    // Square the corners that continue into the rows above / below.
    if member {
        ui.c.fill_rect(Rect::new(face_rect.x, face_rect.y, face_rect.w, k), face);
    }
    if joins_below {
        let left = if lead { face_rect.x + k } else { face_rect.x };
        ui.c.fill_rect(Rect::new(left, face_rect.bottom() - k, face_rect.right() - left, k), face);
    }
    if s.studio {
        // The rim runs on through the squared corners.
        let px=1./scale;
        if member {ui.c.fill_rect(Rect::new(face_rect.right()-px,face_rect.y,px,k),rim);}
        if joins_below {ui.c.fill_rect(Rect::new(face_rect.right()-px,face_rect.bottom()-k,px,k),rim);}
    }
    let hint = if crate::attached_mixer::active(s) {
        "Drag to reorder the track. Click to select its mixer channel. Ctrl/Cmd+Shift-drag selects tracks and clips."
    }else if crate::workspace_visibility::shown(crate::playlist_tools::RANGE_SELECTION_VISIBILITY) {
        "Drag to move. Ctrl/Cmd+Shift-drag selects tracks and their clips."
    } else {
        "Drag to move a track; Shift-drag selects a range, Ctrl/Cmd toggles a track; right-click to create a folder"
    };
    ui.hit_in(heads, hr, Action::PlHeader(row), hint);
    if s.playlist.header_selection.contains(&row) || (s.playlist.drop_folder==Some(row) && crate::workspace_visibility::shown("visible_playlist-track-destination")) || crate::attached_mixer::owner(s,row)==Some(s.selected_mixer){
<<<<<<< HEAD
        if !s.studio {ui.c.fill_rrect(Rect::new(hr.x+1.,hr.y+3.,3.,(hr.h-6.).max(1.)),1.5,t.accent);}
    }
    // The track's colour stands at the left edge, clear of its controls.
    const STRIPE: f32 = 5.0;
    if s.studio {
        let col = colored.unwrap_or(t.text_faint);
        let col = if on { col } else { col.mix(face, 0.6) };
        ui.c.push_clip(Rect::new(face_rect.x, face_rect.y, STRIPE, face_rect.h));
        ui.c.fill_rrect_matched(Rect::new(face_rect.x, face_rect.y, STRIPE + 2.0 * k, face_rect.h), k, col);
        if member { ui.c.fill_rect(Rect::new(face_rect.x, face_rect.y, STRIPE, k), col); }
        if joins_below && !lead { ui.c.fill_rect(Rect::new(face_rect.x, face_rect.bottom() - k, STRIPE, k), col); }
        ui.c.pop_clip();
||||||| 1e1823b5
        ui.c.fill_rrect(Rect::new(hr.x+1.,hr.y+3.,3.,(hr.h-6.).max(1.)),1.5,t.accent);
=======
        let ink = flat.map_or(t.accent, |face| os_theme::fl::readable(t.accent, face, 0.35));
        if s.graphite {
            ui.c.fill_cell(Rect::new(hr.right()-2.,hr.y,2.,hr.h),ink);
        } else { ui.c.fill_rrect(Rect::new(hr.x+1.,hr.y+3.,3.,(hr.h-6.).max(1.)),1.5,ink); }
>>>>>>> ml-new
    }
    if strip {return;}
    let hr = if s.studio { Rect::new(hr.x + STRIPE, hr.y, hr.w - STRIPE, hr.h) } else { hr };
    let show_lock = crate::workspace_visibility::shown(pl::TRACK_LOCK_VISIBILITY) && hr.w >= 42. && bh >= 12.;
    let hr = if show_lock {
        let h = (bh - 3.).min(16.);
        let lock = Rect::new(hr.right() - 19., hr.y + (bh - h) / 2., 16., h);
        let locked = pl::track_info(s, row).is_some_and(|track| track.locked);
        let hint = if locked { "Unlock Playlist track" } else { "Lock Playlist track" };
        let hot = ui.hit(lock, Action::PlTrackLock(row), crate::prefs::language::Language::current().text(hint));
        if hot || locked {
            ui.c.fill_rrect(lock, 2., if locked { t.sunken } else { t.button_hi });
        }
        draw_padlock(ui.c, lock.cx(), lock.cy(), 0.8, if locked { t.accent } else { t.text }, locked);
        Rect::new(hr.x, hr.y, hr.w - 20., hr.h)
    } else { hr };
    if s.ml_smooth {
        return smooth_track_header(ui, s, g, row, hr, colored, on, lead);
    }
    // Reserve a narrow gutter so the loaded-instrument marker never covers the
    // track name, record buttons, folder handle or existing Piano Roll shortcut.
    let instrument=crate::workspace_visibility::shown(crate::playlist_tracks::INSTRUMENT_FEEDBACK)
        .then(||crate::playlist_tracks::header_instrument(s,row)).flatten();
    let hr=if let Some(ch)=instrument {
        let id=s.project.channels[ch].index;
        let lit=f.sounding.iter().any(|&(channel,_)|channel==id);
        let height=(g.rows.base_height(row)-gap-8.).max(7.);
        let width=(height*0.18).clamp(8.,22.);
        let multiple=crate::playlist_tracks::instruments(s,row).len()>1;
        let badge=Rect::new(hr.x+if s.studio{4.}else{6.},hr.y+4.,width,(height-if multiple{10.}else{0.}).max(3.));
        ui.hit_in(heads, badge.outset(2.),Action::Mix(crate::mixer::MHit::PlaylistInstrument(row)),"Open track instrument; right-click to choose an instrument");
        // Audio activity (including effect tails) lights the channel, not a note.
        // Damage the entire header so both the halo and keys clear together.
        ui.live(crate::app::Live::Sounding,if s.studio {face_rect} else {hr});
        if lit { activity_halo(ui.c,t,face_rect,k); }
        let color=if lit {t.playlist_waveform_active}else{t.playlist_waveform};
        if s.project.channels[ch].kind==os_model::ChannelKind::Sampler&&s.project.channels[ch].sample_path.as_ref().is_some_and(|p|!p.is_empty()){
            // A lightweight waveform symbol, not sample decoding on the paint path.
            let bars=[0.20,0.45,0.85,0.55,1.0,0.65,0.35,0.60,0.25];
            let step=badge.h/bars.len() as f32;
            ui.c.fill_rect(Rect::new(badge.cx()-0.5,badge.y,1.,badge.h),color);
            for (i,level) in bars.into_iter().enumerate(){
                let w=badge.w*level;
                ui.c.fill_rrect(Rect::new(badge.cx()-w/2.,badge.y+i as f32*step,w,(step*0.55).max(0.6)),0.6,color);
            }
        }else{
            let notes=f.sounding.iter().filter(|&&(channel,key)|channel==id&&key!=u16::MAX)
                .fold(0u16,|mask,&(_,key)|mask|(1u16<<(key%12)));
            mini_keyboard(ui.c,t,badge,notes);
        }
        if multiple{
            let choose=Rect::new(badge.x-2.,badge.bottom()+1.,badge.w+4.,10.);
            ui.hit_in(heads, choose,Action::Mix(crate::mixer::MHit::PlaylistInstruments(row)),"Choose track instrument");
            icons::draw(ui.c,Icon::ArrowDown,choose,t.text);
        }
        Rect::new(hr.x+width+8.,hr.y,(hr.w-width-8.).max(1.),hr.h)
    } else if s.fl_aero && hr.w >= 178. && bh >= 38. && !lead {
        let color = colored.unwrap_or_else(||os_theme::fl_aero::track(usize::from(row)));
        let badge = Rect::new(hr.x+8.,hr.y+g.rows.base_height(row)*0.5-12.,24.,24.);
        os_ui::aero::glass(ui.c,badge,color,5.);
        for (i,h) in [2.,6.,11.,4.,16.,9.,5.,8.,2.].into_iter().enumerate() {
            let x=badge.x+4.+i as f32*2.;
            ui.c.line(x,badge.cy()-h/2.,x,badge.cy()+h/2.,1.4,os_ui::aero::WHITE);
        }
        Rect::new(hr.x+32.,hr.y,hr.w-32.,hr.h)
    } else {hr};
    let editing = matches!(s.playlist.edit.as_ref().map(|e| e.target), Some(pl::EditTarget::TrackName(r)) if r == row);
    let text = if colored.is_some() && !s.studio { t.tx(0xdce8f0) } else { t.text };
    let text = if on || crate::comping::parent(s, row).is_some() { text } else { text.mix(t.grid_gap, 0.32) };
    let text = if colored.is_some() || flat.is_some() {
        crate::theme_library::track_label_ink(text, ui.c.presented_flat_surface(face))
    } else {
        text
    };
    let base_height = g.rows.base_height(row);
    if s.studio {
        if !crate::playlist_tracks::buttons(s,row) && !crate::attached_mixer::active(s) {
            ui.hit_in(heads, Rect::new(face_rect.x, face_rect.y, STRIPE, base_height - gap), Action::PlTrackGrip(row), "Drag tracks onto a folder to add them, or onto another track to reorder");
        }
        studio_header(ui, s, row, heads, Rect::new(hr.x, hr.y, hr.w, base_height - gap), text, editing, colored, level);
        crate::vocal::keys(ui, s, g, row, hr);
        ui.hit_in(heads, Rect::new(hr.x,hr.bottom()-3.,hr.w,4.),Action::PlRowResize(row),"Drag to resize this Playlist track");
        return;
    }
    let piano = crate::playlist_tracks::buttons(s, row);
    if base_height < 36.0 {
        let face = Rect::new(hr.x, hr.y, hr.w, base_height - gap);
        let led = Rect::new(face.right() - 17.0, face.y, 16.0, face.h);
        let hovered = ui.hit_in(heads, led, Action::PlLed(row), "Mute track (right-click / Ctrl+click: solo)");
        mute_led(ui, led, on, hovered, s.vintage_2005);
        let expanded = crate::vocal::expanded(s, row);
        let record = crate::attached_mixer::record_button_visible(s,row);
        let record_width = crate::record_light::playlist_width(t, face.w - 115.);
        let record_rect = Rect::new(led.x - record_width - 2., led.cy() - 7., record_width, 14.);
        let tuning_x = if record { record_rect.x - 19. } else { led.x - 19. };
        let warp = Rect::new(tuning_x - 18.0, led.cy() - 7.0, 16.0, 14.0);
        crate::warp::head(ui, s, row, warp);
        if !editing {
            let name_x = face.x + if piano { 18.0 } else { 5.0 };
            let bounds = Rect::new(name_x, face.y, warp.x - 3.0 - name_x, face.h);
            let sizes: &[u16] = if s.vintage_2005 { &[11, 10, 9] } else { &[12, 11, 10, 9] };
            header_name(ui.c, bounds, None, sizes, s.vintage_2005, true, text, &pl::track_name(s, row));
        }
        crate::vocal::head(ui, s, row, Rect::new(tuning_x, led.cy() - 7.0, 17.0, 14.0));
        crate::attached_mixer::record_button(ui,s,row,record_rect);
        if piano {let b=Rect::new(face.x+2.,led.cy()-7.,14.,14.);ui.hit_in(heads, b,Action::Mix(crate::mixer::MHit::AttachedPiano(row)),"Piano Roll; right-click to insert an instrument");icons::draw(ui.c,Icon::PianoRoll,b,text);}
        if expanded {
            crate::vocal::keys(ui, s, g, row, hr);
        }
        return;
    }
    // Keep the bottom controls anchored when the track height changes (Alt+wheel).
    let short = g.rows.base_height(row) < pl::ROW_H - 8.0;
    let led = Rect::new(hr.right() - 19.0, (g.rows.base_height(row) - gap - 15.0).max(1.0) + hr.y, 14.0, 14.0);
    let auto = Rect::new(led.x, led.y - 17.0, 14.0, 14.0);
    let active = s.playlist.automation_views.get(&row);
    let hint = active.map(|ch| format!("Automation: {} (click to select another)", pl::source_name(s, ClipSource::Channel(*ch)))).unwrap_or_else(|| "Track automation: choose a parameter".into());
    let toggle=Rect::new(auto.x-21.0,auto.y+2.0,18.0,10.0);
    let toggle_hot=ui.hit_in(heads, toggle.outset(2.0),Action::PlAutomationToggle(row),"Show / hide automation overlay");
    let automation_on = active.is_some();
    let rail = if automation_on { t.glyph } else { t.text_faint.shade(-0.5) };
    let thumb = if automation_on { t.s(0x253039) } else { t.text };
    if s.fl_aero {
        let tint = if automation_on { os_ui::aero::lime(ui.c) } else { os_ui::aero::ICE };
        os_ui::aero::glass(ui.c, toggle, tint, 5.);
        os_ui::aero::orb(ui.c,toggle.x+if automation_on {13.} else {5.},toggle.cy(),4.,
            if toggle_hot {os_ui::aero::SKY} else {os_ui::aero::BLUE});
    } else {
        ui.c.fill_rect(toggle, rail);
        ui.c.fill_rect(
            Rect::new(toggle.x + if automation_on { 10.0 } else { 2.0 }, toggle.y + 2.0, 6.0, 6.0),
            os_theme::fl::readable(thumb, rail, 0.45),
        );
    }
    let hot = ui.hit_in(heads, auto, Action::PlAutomation(row), hint);
    clip_kind_icon(ui, PickKind::Automation, auto.inset(1.0), crate::attached_mixer::lane_icon(s,row,hot).unwrap_or(if automation_on || hot { t.glyph } else { t.text_faint }));
    let hovered = ui.hit_in(heads, led, Action::PlLed(row), "Mute track (right-click / Ctrl+click: solo; with Alt: the whole group)");
    let record_right = led.x - if lead { 23. } else { 5. };
    let record_width = crate::record_light::playlist_width(t, record_right - hr.x - 64.);
    let record = Rect::new(record_right-record_width,led.cy()-7.,record_width,14.);
    let controls_right = if crate::attached_mixer::record_button_visible(s, row) { record.x - 3. } else { record_right };
    crate::warp::head(ui, s, row, Rect::new(controls_right - 14., led.y, 14., 14.));
    crate::vocal::head(ui, s, row, Rect::new(controls_right - 34., led.y, 17., 14.));
    crate::attached_mixer::record_button(ui, s, row, record);
    // On regular Aero lanes the badge, track name and mute/solo pair
    // share one centre line. Short or grouped rows keep the lower pair.
    let pair=s.fl_aero && !short && controls_right-hr.x>=104.;
    let inline=pair && !lead && !editing && base_height>=48. && toggle.x-hr.x>=126.;
    let pair_x=if inline {toggle.x-44.} else {hr.x+26.};
    let middle=(hr.y+base_height*0.5).min(led.y-11.);
    if pair {
        let solo = s.playlist.solo.as_ref().is_some_and(|(lead, _)| *lead==row);
        for (x,label,action,hint,lit) in [
            (0.,"M",Action::PlLed(row),"Mute track",!on),
            (19.,"S",Action::PlSoloSelection(row),"Solo track",solo),
        ] {
            let target=Rect::new(pair_x+x,if inline {middle-8.5} else {led.y-2.},19.,17.);
            let hot=ui.hit(target,action,hint);
            os_ui::aero::button(ui.c,target,os_ui::kit::State::hover(hot).with_on(lit));
            ui.c.text_center(Font::new(12).bold(),target,t.text,label);
        }
    }
    if !editing {
        let indent=if lead {15.}else{0.}+if short {15.}else{0.};
        if lead {icons::draw(ui.c,Icon::Folder,Rect::new(hr.x+2.+if short{15.}else{0.},hr.y+3.,13.,13.),text);}
        let name_x = hr.x + (if s.ml_clear { 10. } else { 6. }) + indent;
        let pad = if s.ml_clear || s.fl_aero { 3. } else { 1. };
        let bounds = if inline {
            Rect::new(name_x,middle-10.,pair_x-name_x-4.,20.)
        } else {
            Rect::new(name_x,hr.y+pad,hr.right()-6.-name_x,led.y-hr.y-pad-2.)
        };
        header_name(ui.c, bounds, Some(toggle.outset(2.0)), &[16, 14, 12, 11, 10, 9],
            false, s.fl_aero, text, &pl::track_name(s, row));
    }
    {
        let grip=if short{Rect::new(hr.x+1.,hr.y+1.,14.,13.)}else{Rect::new(hr.x+5.,led.y,18.,13.)};
        if piano {
            ui.hit_in(heads, grip,Action::Mix(crate::mixer::MHit::AttachedPiano(row)),"Piano Roll; right-click to insert an instrument on this channel");icons::draw(ui.c,Icon::PianoRoll,grip,text);
        }else if !crate::attached_mixer::active(s){
            ui.hit_in(heads, grip,Action::PlTrackGrip(row),"Drag tracks onto a folder to add them, or onto another track to reorder");
        }

    }
    let info = pl::track_info(s, row);
    if lead {
        // Collapse arrow left of the LED: up while open, down while collapsed.
        let a = Rect::new(led.x - 18.0, led.y, 14.0, 14.0);
        let hov = ui.hit_in(heads, a, Action::PlGroupArrow(row), "Collapse / expand the group");
        let col = if hov { ui.t.tx(0xffffff) } else { text };
        let (cx, cy) = (a.cx(), a.cy());
        if info.is_some_and(|i| i.collapsed) {
            ui.c.fill_polygon(&[(cx - 4.5, cy - 2.5), (cx + 4.5, cy - 2.5), (cx, cy + 2.5)], col);
        } else {
            ui.c.fill_polygon(&[(cx - 4.5, cy + 2.5), (cx + 4.5, cy + 2.5), (cx, cy - 2.5)], col);
        }
    }
    if !show_lock && lead && info.is_some_and(|i| i.locked) {
        // FL draws a lock where the LED is on such a group (§6a).
        draw_padlock(ui.c, led.cx(), led.cy() + 1., 1., t.led(0xa0dd48), true);
    } else {
        mute_led(ui, led, on, hovered, s.vintage_2005);
    }
    crate::vocal::keys(ui,s,g,row,hr);
    ui.hit_in(heads, Rect::new(hr.x,hr.bottom()-3.,hr.w,4.),Action::PlRowResize(row),"Drag to resize this Playlist track");
}

/// Whether pitch and timing can be edited on track `row`: it holds audio, or one of the two is open.
fn holds_audio(s: &State, row: u16) -> bool {
    crate::vocal::expanded(s, row) || crate::warp::expanded(s, row)
        || pl::clips(s).iter().any(|c| c.track == row && pl::source_kind(s, c.source) == PickKind::Audio)
}

/// The picture of track `row`: what its name says, else what it holds.
fn track_picture(s: &State, row: u16) -> Picture {
    if pl::is_group_track(s, row) {
        return Picture::Folder;
    }
    if let Some(picture) = Picture::named(&pl::track_name(s, row)) {
        return picture;
    }
    match pl::clips(s).iter().find(|c| c.track == row).map(|c| pl::source_kind(s, c.source)) {
        Some(PickKind::Audio) => Picture::Audio,
        Some(PickKind::Automation) => Picture::Riser,
        _ => Picture::Notes,
    }
}

/// The Studio header's contents: the track's picture, its name above mute, solo and record, then its volume and pan,
/// with the tools at the top right. One line holds the picture, the name and the letters on a low track.
#[allow(clippy::too_many_arguments)]
fn studio_header(ui: &mut Ui, s: &State, row: u16, heads: Rect, r: Rect, text: Color, editing: bool, color: Option<Color>, level: Option<Level>) {
    use os_theme::design::lemon as brand;
    let t = ui.t;
    let low = r.h < 40.0;
    let on = pl::track_on(s, row);
    let info = pl::track_info(s, row);
    let lead = pl::is_group_track(s, row);
    let locked = lead && info.is_some_and(|i| i.locked);
    let instruments = crate::playlist_tracks::buttons(s, row);
    let records = crate::attached_mixer::record_button_visible(s, row);
    // The picture.
    let side = if low { (r.h - 6.0).clamp(10.0, 24.0) } else { (r.h - 14.0).clamp(24.0, 46.0) };
    let picture = Rect::new(r.x + 7.0, (r.y + (r.h - side) / 2.0).round(), side, side);
    track::tile(ui, picture, track_picture(s, row), color, on);
    let left = picture.right() + if low { 7.0 } else { 10.0 };
    // Two lines, name and controls, stand together in the middle of a tall track.
    let block = 41.0;
    let top = r.y + ((r.h - block) / 2.0).max(0.0).round();
    // Letters.
    let (bw, bh) = (21.0, if low { (r.h - 4.0).clamp(9.0, 16.0) } else { 17.0 });
    let letters = if records { 3.0 } else { 2.0 };
    let letters_w = letters * bw + (letters - 1.0) * 3.0;
    let by = if low { r.cy() - bh / 2.0 } else { top + 22.0 };
    let mut x = if low { r.right() - letters_w - 6.0 } else { left };
    let mute = Rect::new(x, by, bw, bh);
    let hover = ui.hit_in(heads, mute, Action::PlLed(row), "Mute track (right-click / Ctrl+click: solo; with Alt: the whole group)");
    if locked {
        draw_padlock(ui.c, mute.cx(), mute.cy() + 1., 1., t.text_dim, true);
    } else {
        super::letter_face(ui, mute, "M", !on, brand::MUTE, hover);
    }
    x += bw + 3.0;
    let solo = Rect::new(x, by, bw, bh);
    let hover = ui.hit_in(heads, solo, Action::PlSolo(row), "Solo track (with Alt: the whole group)");
    super::letter_face(ui, solo, "S", pl::soloed(s, row), brand::SOLO, hover);
    x += bw + 3.0;
    if records {
        crate::attached_mixer::record_button(ui, s, row, Rect::new(x, by, bw, bh));
        x += bw + 3.0;
    }
    // Volume and pan.
    if let Some(level) = level.filter(|_| !low) {
        let knob = Rect::new(r.right() - 30.0, by + bh / 2.0 - 12.0, 24.0, 24.0);
        let slider = Rect::span(x + 6.0, knob.x - 7.0, by + bh / 2.0 - 8.0, by + bh / 2.0 + 8.0);
        if slider.w >= 30.0 {
            let value = level.volume(s);
            let hover = ui.hit_in(heads, slider, Action::PlLevel(level), crate::mixer::level_text("Volume", f64::from(value)));
            let mut loud = crate::meters::SILENT;
            for one in level.members(s) {
                if let Level::Insert(n) = one {
                    ui.live(crate::app::Live::Meter(n), slider.intersect(&heads));
                    loud = s.mixer.meters.get(usize::from(n)).map_or(loud, |m| loud.max(m.db[0]).max(m.db[1]));
                }
            }
            track::level(ui, slider, value, loud, hover);
        }
        let hover = ui.hit_in(heads, knob, Action::PlPan(level), s.knob_hint(level.pan(s)));
        track::pan(ui, knob.cx(), knob.cy(), 11.0, s.knob(level.pan(s)), hover);
    }
    // Tools, from the right edge: automation, then pitch and timing where there is audio.
    let size = if low { bh.min(14.0) } else { 16.0 };
    let tools_y = if low { by + (bh - size) / 2.0 } else { top + 1.0 };
    let mut edge = if low { mute.x - 4.0 } else { r.right() - 9.0 };
    let mut tool = |gap: f32| { edge -= size; let place = Rect::new(edge, tools_y, size, size); edge -= gap; place };
    let active = s.playlist.automation_views.get(&row);
    let auto = tool(4.0);
    let hint = active.map(|ch| format!("Automation: {} (click to select another)", pl::source_name(s, ClipSource::Channel(*ch)))).unwrap_or_else(|| "Track automation: choose a parameter".into());
    let hot = ui.hit_in(heads, auto, Action::PlAutomation(row), hint);
    clip_kind_icon(ui, PickKind::Automation, auto.inset(1.0), if active.is_some() { t.main() } else if hot { t.glyph } else { t.text_faint });
    if active.is_some() && !low {
        // The overlay's switch.
        let place = tool(4.0);
        let place = Rect::new(place.right() - 20.0, place.cy() - 6.0, 20.0, 12.0);
        let hover = ui.hit_in(heads, place.outset(2.0), Action::PlAutomationToggle(row), "Show / hide automation overlay");
        lk::switch(ui.c, t, place, true, hover);
        tool(0.0);
    }
    if holds_audio(s, row) {
        let place = tool(4.0);
        crate::warp::head(ui, s, row, place);
        let place = tool(4.0);
        crate::vocal::head(ui, s, row, place);
    }
    if instruments {
        let place = tool(4.0);
        let hot = ui.hit_in(heads, place, Action::Mix(crate::mixer::MHit::AttachedPiano(row)), "Piano Roll; right-click to insert an instrument on this channel");
        icons::draw(ui.c, Icon::PianoRoll, place, if hot { t.glyph } else { t.text_dim });
    }
    // Name, after a folder's disclosure arrow.
    let mut name_x = left;
    let (name_y, name_h) = if low { (r.y, r.h) } else { (top, 18.0) };
    if lead {
        let a = Rect::new(left - 2.0, name_y + (name_h - 14.0) / 2.0, 14.0, 14.0);
        let hover = ui.hit_in(heads, a, Action::PlGroupArrow(row), "Collapse / expand the group");
        let dir = if info.is_some_and(|i| i.collapsed) { os_ui::kit::Dir::Right } else { os_ui::kit::Dir::Down };
        os_ui::kit::chevron(ui.c, a.cx(), a.cy(), 4.0, dir, if hover { t.glyph } else { t.text_dim });
        name_x = a.right() + 4.0;
    }
    if !editing {
        let font = Font::new(if low { 12 } else { 14 }).bold();
        let y = name_y + (name_h - ui.c.line_height(font)) / 2.0;
        ui.c.text_clip(font, name_x, y.round(), (edge - name_x).max(0.0), text, &pl::track_name(s, row));
    }
}

/// The face behind a title-bar tool icon; returns the icon colour. Lemon: the active tool is a lit rounded square.
fn smooth_track_header(
    ui: &mut Ui,
    s: &State,
    g: &PGeom,
    row: u16,
    area: Rect,
    color: Option<Color>,
    on: bool,
    group: bool,
) {
    let t = ui.t;
    let height = g.rows.base_height(row).min(area.h);
    let mid = area.y + height / 2.;
    let channel = crate::playlist_tracks::header_instrument(s, row);
    let icon = if group {
        Icon::Folder
    } else if channel.is_some() {
        Icon::PianoRoll
    } else if crate::attached_mixer::owner(s, row).is_some_and(|n| s.mixer.recording.inputs.contains_key(&n))
    {
        Icon::Mic
    } else {
        Icon::Wave
    };
    let badge = Rect::new(area.x + 7., mid - 12., 25., 24.);
    let accent = color.unwrap_or(if channel.is_some() { Color::rgb(0x9acc82) } else { Color::rgb(0x8db6ce) });
    if group {
        ui.hit(badge, Action::PlGroupArrow(row), "Collapse / expand track group");
    } else if crate::playlist_tracks::buttons(s, row) {
        ui.hit(
            badge,
            Action::Mix(crate::mixer::MHit::AttachedPiano(row)),
            "Open Piano Roll; right-click to insert an instrument",
        );
    } else if !crate::attached_mixer::active(s) {
        ui.hit(badge, Action::PlTrackGrip(row), "Drag to reorder tracks");
    }
    ui.c.fill_rrect(badge, 4., t.sunken);
    icons::draw(ui.c, icon, badge.inset(4.), accent);
    let x = badge.right() + 6.;
    let compact = height < 32.;
    let editing =
        matches!(s.playlist.edit.as_ref().map(|e|e.target),Some(pl::EditTarget::TrackName(r)) if r==row);
    let controls = if compact { area.right() - 55. } else { x };
    if !editing {
        let w = if compact { controls - x - 4. } else { area.right() - x - 4. };
        ui.c.text_clip(
            Font::new(if compact { 11 } else { 13 }).bold(),
            x,
            if compact { mid - 8. } else { mid - 17. },
            w.max(2.),
            if on { t.text } else { t.text_dim },
            &pl::track_name(s, row),
        );
    }
    let y = if compact { mid - 7. } else { mid + 1. };
    let solo = s.playlist.solo.as_ref().is_some_and(|(lead, _)| *lead == row);
    for (i, (label, action, hint, lit, fill)) in [
        ("M", Action::PlLed(row), "Mute track", !on, 0x5388ad),
        ("S", Action::PlSoloSelection(row), "Solo track", solo, 0xa78435),
    ]
    .into_iter()
    .enumerate()
    {
        let b = Rect::new(controls + 19. * i as f32, y, 18., 14.);
        let hot = ui.hit(b, action, hint);
        ui.c.fill_rrect(
            b,
            2.,
            if lit {
                Color::rgb(fill)
            } else if hot {
                t.button_hi
            } else {
                t.button
            },
        );
        ui.c.text_center(Font::new(9).bold(), b, t.text, label);
    }
    if !compact {
        let rec = Rect::new(controls + 39., y, 23., 14.);
        crate::attached_mixer::record_button(ui, s, row, rec);
        let right = area.right() - 3.;
        crate::vocal::head(ui, s, row, Rect::new(right - 18., y, 17., 14.));
        crate::warp::head(ui, s, row, Rect::new(right - 37., y, 16., 14.));
        if right - 56. > rec.right() {
            let b = Rect::new(right - 57., y, 16., 14.);
            let hot = ui.hit(b, Action::PlAutomation(row), "Choose track automation");
            icons::draw(ui.c, Icon::Envelope, b, if hot { t.text } else { t.text_dim });
        }
        if right - 76. > rec.right() {
            let b = Rect::new(right - 76., y, 17., 14.);
            let lit = s.playlist.automation_views.contains_key(&row);
            let hot = ui.hit(b, Action::PlAutomationToggle(row), "Show / hide track automation");
            ui.c.fill_rrect(b, 2., if lit || hot { t.button_hi } else { t.button });
            ui.c.text_center(Font::new(9), b, t.text, "A");
        }
    }
    crate::vocal::keys(ui, s, g, row, area);
    ui.hit(
        Rect::new(area.x, area.bottom() - 3., area.w, 4.),
        Action::PlRowResize(row),
        "Drag to resize this track",
    );
}

fn labeled_tool(ui: &mut Ui, b: Rect, label: &str, icon: Icon, active: bool, hot: bool) {
    let ink = tool_face(ui, b, active, hot);
    ui.c.stroke_rrect(b, 3., 1., if active { ui.t.accent } else { ui.t.text_dim });
    let (text, font) = if ui.c.icon_pack() == 0 {
        (b, Font::new(11))
    } else {
        icons::draw(ui.c, icon, Rect::new(b.x + 3., b.y + 3., 12., 12.), ink);
        (Rect::new(b.x + 15., b.y, b.w - 15., b.h), Font::new(10))
    };
    let font = ui.c.fit_font(font, label, (text.w - 4.0).max(0.0));
    ui.c.push_clip(text);
    ui.c.text_center(font, text, ink, label);
    ui.c.pop_clip();
}

fn tool_face(ui: &mut Ui, b: Rect, on: bool, hov: bool) -> Color {
    let t = ui.t;
    let state = os_ui::kit::State::hover(hov).with_on(on);
    if t.style.neon_3036 {
        return os_ui::kit::neon_face(ui.c, t, b, 3.0, os_ui::kit::ink(t, state), state);
    }
    let active = Chrome::PlaylistActive.get(t);
    let normal = Chrome::PlaylistButton.get(t);
    let hovered = Chrome::PlaylistButtonHover.get(t);
    let face = if on {
        active.map(|color| if hov { color.shade(0.10) } else { color })
    } else if hov {
        hovered.or_else(|| normal.map(|color| color.shade(0.10)))
    } else {
        normal
    };
    let ink = |fallback| if on {
        Chrome::PlaylistActiveInk.or(t, fallback)
    } else {
        Chrome::PlaylistBarInk.or(t, fallback)
    };
    if let Some(face) = face {
        ui.c.fill_rrect(b, lk::r_btn(t), face);
        return os_ui::kit::button_ink_on(face, ink(lk::ink_on(face)));
    }
    if os_ui::kit::custom_button_in(ui.c, t, b, state, t.appearance.playlist_buttons) {
        let ink = ink(os_ui::kit::ink(t, state));
        return if on { os_ui::kit::button_ink_on(Chrome::ActiveButton.or(t, t.on_bottom), ink) } else { ink };
    }
    if super::lemon(ui) {
        if on {
            lk::lit_in(ui.c, ui.t, b.outset(1.0), lk::r_btn(t), hov);
        } else if hov {
            ui.c.fill_rrect(b.outset(1.0), lk::r_btn(t), t.button_hi);
        }
        return if on {
            let face = Chrome::ActiveButton.or(t, t.brand_lit(os_theme::design::lemon::MAIN));
            os_ui::kit::button_ink_on(face, ink(lk::ink_on_lit(t)))
        } else {
            ink(t.glyph)
        };
    }
    if on {
        ui.c.fill_rrect(b.outset(1.0), 3.0, t.glyph.with_alpha(40));
    }
    ink(if on { t.glyph } else if hov { t.text.shade(0.3) } else { t.text })
}

/// The open playlist popup menu and its submenu, and the inline text box (drawn above everything).
pub fn paint_overlays(ui: &mut Ui, s: &State) {
    if let Some(p) = &s.playlist.popup {
        // At the Pop-ups scaling (spec: ui/ui-scaling.md §1).
        ui.scaled(super::popup_scale(ui.c.scale), |ui, k| {
            let (w, h) = ui.c.size();
            // Main dropdowns and their children must leave the menu titles reachable.
            let top = if s.menu_open.is_some() && s.menu_sub.is_none() { p.y / k } else { 0. };
            let (rect, mut rows) = popup_list(ui,&p.items,p.x/k,p.y/k,(w,h),p.sub,0,p.scroll[0],&[],top);
            let mut occupied=vec![rect];
            let mut entries=&p.items;
            let mut selected=p.sub;
            let mut depth=1;
            while let Some(index)=selected {
                let (Some(item),Some(row))=(entries.get(index),rows.get(index)) else {break};
                if item.children.is_empty() || depth>240 {break;}
                entries=&item.children;
                let open=p.cascade.get(depth-1).map(|e|e.0);
                let scroll=if depth==1 {p.scroll[1]} else {p.cascade[depth-2].1};
                // Anchor to the column containing the selected item, not the far edge of a
                // multi-column menu (e.g. the rack's separate Cut/Copy/Fill column).
                if let Some(parent)=occupied.last_mut() {
                    let border=os_ui::kit::menu::metrics(ui.c.scale).border;
                    *parent=Rect::new(row.x-border,parent.y,row.w+2.0*border,parent.h);
                }
                let (rect,next_rows)=popup_list(ui,entries,row.right(),row.y-2.0,(w,h),open,depth,scroll,&occupied,top);
                occupied.push(rect);rows=next_rows;selected=open;depth+=1;
            }
        });
    }
    if let Some(e) = &s.playlist.edit
        && let pl::EditTarget::TypeIn(t, norm) = e.target
    {
        super::typein::paint(ui, s, e, t, norm);
    } else if let Some(e) = &s.playlist.edit {
        let t = ui.t;
<<<<<<< HEAD
        let width = if matches!(e.target, pl::EditTarget::VisualText(..)) { 240. } else { 150. };
        let r = Rect::new(e.at.0, e.at.1, width, 20.0);
        let hint = match e.target {
            pl::EditTarget::MixerInsert(_) => "How many mixer tracks to insert: type a number, Enter inserts, Esc cancels",
            pl::EditTarget::MixerGroup(_) => "Group name: type, Enter creates the group, Esc cancels",
            pl::EditTarget::MixerSubmix(_) => "Submix name: type, Enter names the routed tracks and this one, Esc keeps their names",
            pl::EditTarget::Chords => "Chords, one a bar (C G Am F, or I V vi IV; \"Am:\" first sets the key): Enter writes them into the piano roll, Esc cancels",
            _ => "Type, Enter accepts, Esc cancels",
        };
        ui.hit(r, Action::Swallow, hint);
||||||| 1e1823b5
        let width = if matches!(e.target, pl::EditTarget::VisualText(..)) { 240. } else { 150. };
        let r = Rect::new(e.at.0, e.at.1, width, 20.0);
        ui.hit(r, Action::Swallow, "Type, Enter accepts, Esc cancels");
=======
        let width = if matches!(e.target, pl::EditTarget::VisualText(..) | pl::EditTarget::Region(..)) { 240. } else { 150. };
        let (x, y) = if matches!(e.target, pl::EditTarget::SlotName(..) | pl::EditTarget::Grid(_) | pl::EditTarget::Region(..) | pl::EditTarget::RangeGain(..) | pl::EditTarget::ClipGain(_) | pl::EditTarget::ClipPitch(_) | pl::EditTarget::MidiOutMap(..) | pl::EditTarget::CompoundName(_)) {
            let (w, h) = ui.c.size();
            (e.at.0.clamp(0.0, (w - width).max(0.0)), e.at.1.clamp(0.0, (h - 20.0).max(0.0)))
        } else {
            e.at
        };
        let r = Rect::new(x, y, width, 20.0);
        let hint = if matches!(e.target, pl::EditTarget::MixerInputDelay(_)) {
            "Enter a delay in ms. Positive values move the next take earlier"
        } else {
            "Type, Enter accepts, Esc cancels"
        };
        ui.hit(r, Action::Swallow, hint);
>>>>>>> ml-new
        ui.c.fill_rect(r, ui.t.s(0x0e1214));
        ui.c.stroke_rrect(r, 0.0, 1.0, t.glyph);
        inline_text(ui,e,r,Font::new(14),t.text);
    }
}

fn desk_thumbnail(it: &pl::PItem) -> Option<usize> {
    if let pl::Cmd::Mixer(crate::mixer::MCmd::AnalogConsole(crate::analog_console::Command::Desk(Some(index)))) = it.cmd {
        Some(index)
    } else {
        None
    }
}

const DESK_PREVIEW_WIDTH: f32 = 58.0;

// Row heights follow the display scale like FL's popup menus (spec: ui/ui-scaling.md §2).
fn item_h(m: &os_ui::kit::menu::Metrics, it: &pl::PItem) -> f32 {
    if it.col { 0.0 } else if it.sep { m.sep } else if it.head { m.head }
    else if desk_thumbnail(it).is_some() { m.row.max(38.0) } else { m.row }
}

/// Column and y offset of each item: a new column starts at a column break or when the next item would pass
/// `max_h` (long menus such as the channel rack's options wrap, spec: ui/channel-rack.md §17-18).
fn popup_layout(m: &os_ui::kit::menu::Metrics, items: &[pl::PItem], max_h: f32) -> (Vec<(usize, f32)>, usize, f32) {
    let (mut col, mut y, mut h) = (0usize, 0.0f32, 0.0f32);
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let ih = item_h(m, it);
        if it.col || (y > 0.0 && y + ih > max_h) {
            col += 1;
            y = 0.0;
        }
        out.push((col, y));
        y += ih;
        h = h.max(y);
    }
    (out, col + 1, h)
}

/// Whether any entry of a submenu (or of its own submenus) does something.
fn any_enabled(items: &[pl::PItem]) -> bool {
    items.iter().any(|c| !c.head && !c.sep && !c.col && c.enabled && (c.children.is_empty() || any_enabled(&c.children)))
}

/// Draw a popup list at (x, y) kept on screen; returns its rect and each item's row rect. Columns wider than the
/// screen: the ones that fit from column `scroll` on, and a scroll bar under them (spec: ui/menus.md "Menus wider than
/// the window").
#[allow(clippy::too_many_arguments)]
fn popup_list(ui: &mut Ui, items: &[pl::PItem], x: f32, y: f32, screen: (f32, f32), open: Option<usize>, depth: usize, scroll: usize, occupied: &[Rect], top: f32) -> (Rect, Vec<Rect>) {
    let language=crate::prefs::language::Language::current();
    let t = ui.t;
    let font = os_ui::kit::menu::app_font(t, 12);
    let key_font = os_ui::kit::menu::app_shortcut_font(t, font);
    let mut lw: f32 = 80.0;
    let mut kw: f32 = 0.0;
    for it in items {
        let extra = if desk_thumbnail(it).is_some() { DESK_PREVIEW_WIDTH }
            else if it.instrument_icon.is_some() { 23.0 } else { 0.0 };
        lw = lw.max(ui.c.text_width(font, it.display_label(language)) + extra);
        if !it.key.is_empty() {
            kw = kw.max(ui.c.text_width(key_font, it.key));
        }
    }
    let cw = 20.0 + lw + if kw > 0.0 { kw + 24.0 } else { 12.0 } + 14.0;
    let m = os_ui::kit::menu::metrics(ui.c.scale);
    let max_h = (screen.1 - top - 8.0).max(m.row);
    let (mut layout, mut cols, mut body_h) = popup_layout(&m, items, max_h);
    // Wider than the screen: the columns wrap a scroll bar's height sooner, and as many as fit are shown.
    let room = screen.0 - 2.0;
    let bar_h = if cols > 1 && cw * cols as f32 > room { os_ui::kit::METRICS.scrollbar + 4.0 } else { 0.0 };
    if bar_h > 0.0 {
        (layout, cols, body_h) = popup_layout(&m, items, (max_h - bar_h).max(m.row));
    }
    let shown = if bar_h > 0.0 { ((room / cw) as usize).clamp(1, cols) } else { cols };
    let first = scroll.min(cols - shown);
    let (w, h) = (cw * shown as f32, body_h + 2.0 * m.border + bar_h);
    let x = if let Some(parent)=occupied.last() {
        let left=occupied.iter().map(|r|r.x).fold(parent.x,f32::min);
        let right=occupied.iter().map(|r|r.right()).fold(parent.right(),f32::max);
        [parent.right(),parent.x-w,right,left-w].into_iter().find(|&at|at>=0.0 && at+w<=screen.0-2.0 && occupied.iter().all(|r|at+w<=r.x+0.1 || at>=r.right()-0.1))
            .unwrap_or_else(||if parent.x>=w {parent.x-w} else {x.min(screen.0-w-2.0).max(0.0)})
    } else {x.min(screen.0-w-2.0).max(0.0)};
    let y = y.min(screen.1 - h - 2.0).max(top);
    let r = Rect::new(x, y, w, h);
    let menu = match depth {0=>crate::app::MENU_POPUP,1=>crate::app::MENU_SUB,d=>crate::app::MENU_DEEP+(d-2) as u8};
    let mut rows = Vec::with_capacity(items.len());
    let lemon = super::lemon(ui) || t.style.ml_smooth || t.style.ml_clear;
    let clean_note_colors = !t.style.ml_smooth && t.style.graphite && items.iter().any(|item| {
        matches!(item.cmd, pl::Cmd::Piano(crate::piano_tools::NCmd::NoteColor(_)))
    });
    if clean_note_colors {
        super::piano::preview_box(ui, r, t.menu_pop_border, t.menu_pop);
    } else if t.style.vintage_2005 {
        os_ui::kit::menu::vintage_frame(ui.c, t, r, &m);
    } else if lemon {
        os_ui::kit::popup(ui.c, t, r);
    } else {
        ui.c.fill_rect(r, t.menu_pop);
        ui.c.stroke_rrect(Rect::new(r.x + m.line, r.y + m.line, r.w - 2.0 * m.line, r.h - 2.0 * m.line), 0.0, m.border, t.menu_pop_border);
    }
    ui.hit(r, Action::Swallow, "");
    let keep_open_highlight = !r.contains(ui.mouse.0, ui.mouse.1);
    for (i, it) in items.iter().enumerate() {
        let (col, off) = layout[i];
        // A column out of view is placed beside the shown ones.
        let at = |col: usize| r.x + m.border + (col as f32 - first as f32) * cw;
        let rr = Rect::new(at(col), r.y + m.border + off, cw - 2.0 * m.border, item_h(&m, it));
        rows.push(rr);
        let action = match depth {0=>Action::PlPopup(i),1=>Action::PlPopupSub(i),d=>Action::PlPopupDeep(d,i)};
        if col < first || col >= first + shown {
            // The wheel still steps to its rows: where the scroll that shows the column puts them.
            if it.enabled && !it.head && !it.sep && !it.col {
                let reveal = if col < first { col } else { col + 1 - shown };
                ui.hidden_menu_row(Rect { x: at(col + first - reveal), ..rr }, action, menu, reveal);
            }
            continue;
        }
        if col > first && (i == 0 || layout[i - 1].0 != col) {
            ui.c.fill_rect(Rect::new(rr.x - m.border, r.y + m.border, 1.0, body_h), t.menu_pop_head);
        }
        if it.col {
            continue;
        }
        if it.sep {
            ui.c.fill_rect(Rect::new(rr.x, rr.y + m.sep_line, rr.w, m.line), t.menu_pop_head);
            continue;
        }
        if it.head {
            if lemon {
                ui.c.fill_rrect(Rect::new(rr.x + 3.0, rr.y + 1.0, rr.w - 6.0, rr.h - 2.0), 4.0f32.min(rr.h / 2.0 - 1.0).max(0.0), t.menu_pop_head);
            } else {
                ui.c.fill_rect(rr, t.menu_pop_head);
            }
            ui.c.text(os_ui::kit::menu::app_font(t, 10), rr.x + 4.0, rr.y + 1.0 + (rr.h - os_ui::kit::menu::HEAD) / 2.0, t.menu_pop_head_text, it.display_label(language));
            continue;
        }
        // Greyed out: a disabled entry, or a submenu with nothing available in it (it still opens, to show what is
        // planned). Disabled entries never light up.
        let live = it.enabled && (it.children.is_empty() || any_enabled(&it.children));
        if it.enabled {
            let lit = ui.hit(rr, action, it.display_label(language).to_string())
                || (keep_open_highlight && open == Some(i));
            ui.menu_row(menu);
            if lit && lemon {
                os_ui::kit::row_highlight(ui.c, t, rr);
            } else if lit {
                if t.style.vintage_2005 {
                    os_ui::kit::menu::vintage_highlight(ui.c, t, rr);
                } else {
                    ui.c.fill_rect(rr, t.menu_pop_hi);
                }
            }
        } else if matches!(it.cmd, pl::Cmd::NotYet(_)) {
            ui.hit(rr, action, crate::app::off_text(it.display_label(language)));
        } else {
            // Disabled here and now (nothing to merge, the last arrangement), not missing.
            ui.hit(rr, action, it.display_label(language).to_string());
        }
        // A working entry drawn dim: a Manage messages entry that is off (spec: ui/settings-choices.md "Hints and
        // warnings: Manage messages and Project data size warning (2026-10-16)").
        let color = if live && !it.dim { t.menu_pop_text } else { t.menu_pop_dim };
        let (mx, my) = (rr.x + 10.0, rr.cy());
        if let (true, pl::Cmd::Tool(tool)) = (ui.c.icon_pack() != 0, &it.cmd) {
            let glyph = Rect::new(mx-7.5, my-7.5, 15.0, 15.0);
            let selected = it.mark == Mark::Radio(true);
            if selected {
                ui.c.fill_rrect(glyph.outset(1.0), 2.0, t.accent.with_alpha(36));
            }
            icons::draw(ui.c, icons::playlist_tool(*tool), glyph, if selected { t.accent } else { color });
        } else { match it.mark {
            Mark::Check(true) => {
                ui.c.line(mx - 4.0, my, mx - 1.0, my + 3.0, 1.5, color);
                ui.c.line(mx - 1.0, my + 3.0, mx + 4.0, my - 3.0, 1.5, color);
            }
            // Unticked checks show a faint tick (FL browser options menu, spec ui/browser.md §4).
            Mark::Check(false) => {
                ui.c.line(mx - 4.0, my, mx - 1.0, my + 3.0, 1.5, t.menu_pop_dim.shade(-0.15));
                ui.c.line(mx - 1.0, my + 3.0, mx + 4.0, my - 3.0, 1.5, t.menu_pop_dim.shade(-0.15));
            }
            Mark::Radio(true) => ui.c.fill_circle(mx, my, 3.0, color),
            Mark::Radio(false) => ui.c.stroke_circle(mx, my, 3.5, 1.0, t.menu_pop_dim),
            _ => {}
        }
        }
        let color=if let pl::Cmd::Piano(crate::piano_tools::NCmd::NoteColor(n))=it.cmd{crate::piano_note_mode::color(t,n)}else{color};
        let mut label_offset = 0.0;
        if let Some(index) = desk_thumbnail(it) {
            let photo = Rect::new(rr.x + 20.0, my - 15.0, 49.0, 30.0);
            crate::analog_console::desk_thumbnail(ui, photo, index, it.mark == Mark::Radio(true));
            label_offset = DESK_PREVIEW_WIDTH;
        } else if let Some(id)=it.instrument_icon {
            crate::channel_icons::draw(ui.c,id,Rect::new(rr.x+21.,my-8.,16.,16.),color);
            label_offset=23.;
        }
        let label_y = os_ui::kit::menu::app_row_text_y(ui.c, t, rr, font, 2.0);
        ui.c.text_clip(font, rr.x + 20.0 + label_offset, label_y, lw + 4.0 - label_offset, color, it.display_label(language));
        let right = rr.right() - if it.children.is_empty() { 8.0 } else { 16.0 };
        if !it.key.is_empty() {
            let sc = if live { t.menu_pop_shortcut } else { t.menu_pop_dim.mix(t.menu_pop, 0.35) };
            let key_y = os_ui::kit::menu::app_row_text_y(ui.c, t, rr, key_font, 3.0);
            ui.c.text_right(key_font, right, key_y, sc, it.key);
        }
        if !it.children.is_empty() {
            let ax = rr.right() - 11.0;
            ui.c.line(ax, my - 3.5, ax + 3.5, my, 1.2, t.menu_pop_dim);
            ui.c.line(ax + 3.5, my, ax, my + 3.5, 1.2, t.menu_pop_dim);
        }
    }
    if bar_h > 0.0 {
        // In whole columns.
        let track = Rect::new(r.x + m.border + 2.0, r.bottom() - m.border - bar_h + 2.0, r.w - 2.0 * m.border - 4.0, bar_h - 4.0);
        let target = match depth {0=>crate::app::Scroll::Popup,1=>crate::app::Scroll::PopupSub,d=>crate::app::Scroll::PopupDeep(d)};
        super::scrollbar(ui, track, false, first as f32, shown as f32, cols as f32, target);
    }
    (r, rows)
}


pub(crate) fn inline_text(ui:&mut Ui,e:&pl::TextEdit,field:Rect,font:Font,color:Color) {
    let mut editor=e.editor.clone();
    if editor.text!=e.text {editor.set(&e.text);}
    if e.sel {editor.select_all();}
    let caret=ui.c.text_width(font,editor.before_caret());
    let left=field.x+4.-(caret-field.w+12.).max(0.);
    ui.c.push_clip(field.inset(2.));
    if let Some((a,b))=editor.selection(){
        let x=left+ui.c.text_width(font,&editor.text[..editor.at(a)]);
        let end=left+ui.c.text_width(font,&editor.text[..editor.at(b)]);
        ui.c.fill_rect(Rect::new(x,field.y+2.,end-x,field.h-4.),ui.t.s(0x315d8a));
    }
    ui.c.text(font,left,field.y+2.,color,&editor.text);
    ui.c.fill_rect(Rect::new(left+caret,field.y+2.,1.,field.h-4.),color);
    ui.c.pop_clip();
    for i in 0..=editor.len(){
        let at=left+ui.c.text_width(font,&editor.text[..editor.at(i)]);
        let before=if i==0 {field.x}else{(at+left+ui.c.text_width(font,&editor.text[..editor.at(i-1)]))/2.};
        let after=if i==editor.len(){field.right()}else{(at+left+ui.c.text_width(font,&editor.text[..editor.at(i+1)]))/2.};
        ui.hit(Rect::new(before,field.y,(after-before).max(0.),field.h).intersect(&field),Action::InlineText(i),"Drag to select text; Enter accepts; Esc cancels");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::App, mixer::MHit};

    #[test]
    fn fine_clip_body_edges_move_by_exact_device_pixels() {
        let app = App::new(None);
        let g = PGeom::new(&app.state, Rect::new(0., 0., 1200., 900.));
        let clip = Clip::new(0, 384, 0, ClipSource::Pattern(1));
        let style = Fine::load(&app.theme.colors).unwrap();
        let spacing = GridSpacing::new(&g, pl::grid_snap(&app.state));
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let layout = FineLayout { style, spacing, scale };
            let audio = Clip::new(0, 384, 0, ClipSource::Channel(0));
            let bounds = g.clip_rect(&audio);
            assert_eq!(bounds.bottom(), g.y_of(0) + g.rows.base_height(0));
            let face = layout.clip_rect(&g, &audio, bounds);
            let edge = style.track.span(g.y_of(1), scale).0;
            assert_eq!((face.bottom() * scale).round(), (edge * scale).round());
            let midi = layout.clip_rect(&g, &clip, g.clip_rect(&clip));
            assert_eq!((face.bottom() * scale).round(), (midi.bottom() * scale).round());
            assert_eq!((face.x, face.y, face.w), (bounds.x, bounds.y, bounds.w));
            // At 150%, moving the top from pixel 389 to 380 used to change
            // the 15 px title offset from 22.5 to 22.49997 device pixels.
            let dy = if scale == 1.5 { 6. } else { 4. };
            let offset = (dy * scale) as i32;
            let body = |pixel: i32| {
                let bounds = Rect::new(0., (pixel - 1) as f32 / scale, 120., 46.);
                let r = layout.clip_rect(&g, &clip, bounds);
                assert_eq!((r.y * scale).round() as i32, pixel);
                os_ui::snap_span(r.y + TITLE_H, 4., scale)
            };
            for pixel in 365..405 {
                let (top, bottom) = body(pixel);
                assert_eq!(body(pixel + offset), (top + offset, bottom + offset));
            }
        }
    }

    #[test]
    fn playlist_time_signature_aligns_ruler_grid_snap_and_reopens() {
        use crate::timesig::{self, SongSig};
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.project.bar = Some((4, 4));
        timesig::set_song(&mut app.state, SongSig::At(384), 3, 4);
        timesig::set_song(&mut app.state, SongSig::At(672), 5, 8);
        app.state.playlist.snap = crate::snap::EditorSnap::Grid(pl::Snap::Bar);
        let grid = Rect::new(100.0, 50.0, 1024.0, 600.0);
        let g = PGeom::new(&app.state, grid);
        let first = metered_lines(&g, grid.x, grid.right(), 24.0);
        assert_eq!(first.iter().take(5).map(|row| row.0).collect::<Vec<_>>(), [0, 384, 672, 912, 1152]);
        assert_eq!(g.bar_index(912), 3);
        assert_eq!(pl::snap_place(&app.state, &g, 955.0, false), 912);
        assert_eq!(pl::snap_round(&app.state, &g, 630.0, false), 672);
        let saved = os_flp::project::create(&app.state.project).unwrap();
        app.state.project = os_flp::project::load(&saved).unwrap();
        let reopened = PGeom::new(&app.state, grid);
        assert_eq!(metered_lines(&reopened, grid.x, grid.right(), 24.0), first);
    }

    #[test]
    fn playlist_track_names_clear_header_icons() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![Win::Playlist];
        app.state.show_browser = false;
        app.state.wins[Win::Playlist.slot().unwrap()].maxed = true;
        crate::settings_file::set_flag(crate::playlist_tracks::VISIBILITY, true);
        let row = 1;
        let name = "gyjpQ gyjpQ gyjpQ gyjpQ gyjpQ gyjpQ";

        for scale in [1.0, 1.25, 2.0] {
            for height in [16.0, 26.0, 36.0, 38.0, 40.0, 48.0, 72.0] {
                app.state.playlist.row_h = height;
                let mut blank = os_ui::Canvas::new(1200, 850, scale).unwrap();
                let mut named = os_ui::Canvas::new(1200, 850, scale).unwrap();
                pl::arr_mut(&mut app.state).tracks[row as usize].name = Some(String::new());
                app.invalidate();
                app.paint(&mut blank, None);
                pl::arr_mut(&mut app.state).tracks[row as usize].name = Some(name.into());
                app.invalidate();
                app.paint(&mut named, None);

                let rect = |action| app.hits.iter().find(|h| h.action == action).unwrap().rect;
                let header = rect(Action::PlHeader(row));
                let edges = |r: Rect| [r.x, r.y, r.right(), r.bottom()].map(|v| (v * scale).round() as u32);
                let check = |r: Rect| {
                    let [x0, y0, x1, y1] = edges(r.intersect(&header));
                    for y in y0..y1 {
                        for x in x0..x1 {
                            assert_eq!(blank.pixmap.pixel(x, y), named.pixmap.pixel(x, y),
                                "track name touches icon at ({x}, {y}), row height {height}, scale {scale}");
                        }
                    }
                };
                for control in [
                    Action::Vocal(crate::vocal::Command::Toggle(row)),
                    Action::Warp(crate::warp::Command::Toggle(row)),
                    Action::PlLed(row),
                    Action::Mix(MHit::AttachedPiano(row)),
                    Action::Mix(MHit::AttachedRecord(row)),
                ] {
                    check(rect(control).outset(1.0));
                }
                if height >= 36.0 {
                    if app.state.fl_aero && height>=48. {
                        for h in &app.hits {
                            if h.action==Action::PlLed(row) || h.action==Action::PlSoloSelection(row) {
                                check(h.rect.outset(1.));
                            }
                        }
                    }
                    check(rect(Action::PlAutomationToggle(row)));
                    check(rect(Action::PlAutomation(row)));
                    let timing = rect(Action::Warp(crate::warp::Command::Toggle(row)));
                    let record = rect(Action::Mix(MHit::AttachedRecord(row)));
                    assert!(timing.intersect(&record).is_empty(), "audio timing overlaps record");
                    let bottom = timing.y;
                    check(Rect::new(header.x, bottom - 1.0, header.w, header.bottom() - bottom + 1.0));
                }
                let [x0, y0, x1, y1] = edges(header);
                assert!((y0..y1).any(|y| (x0..x1).any(|x| blank.pixmap.pixel(x, y) != named.pixmap.pixel(x, y))),
                    "track name is missing at row height {height}, scale {scale}");
            }
        }
    }
}
