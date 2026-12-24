// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Compact ML Clean tool and gesture cursors. Geometry and hotspots use the same 24-unit artwork grid.
use super::{COPYING, Cursor, GAIN, GRAB, GRABBING, RESIZE, cursor_role};
use crate::{playlist::PlTool, vocal};
use os_theme::appearance::Appearance;
use os_ui::{Canvas, Color, Rect, tabler::TablerIcon};
use winit::window::CustomCursorSource;

pub(crate) fn inherited(clean: bool, appearance: &Appearance, cursor: Cursor) -> bool {
    if !clean || appearance.cursor_family.is_some() || appearance.icon_pack != 0 {
        return false;
    }
    let role = cursor_role(cursor);
    appearance.cursor_variants[role / 16][role % 16] == 0
}

struct Art {
    shape: TablerIcon,
    anchor: (f32, f32),
    hot: (f32, f32),
}

/// The visual tip and the click coordinate move together through the tool-change animation.
/// Shared silhouettes for the editing toolbar and native pointer. Anchors are in artwork units.
pub(crate) fn smooth_tool(icon: crate::icons::Icon) -> Option<(TablerIcon, (f32, f32))> {
    use crate::icons::Icon::*;
    let (d, filled, anchor) = match icon {
        Pencil => ("M 2 2 L 8.7 4.1 L 21.3 16.7 Q 22.4 17.8 21.4 18.9 L 18.9 21.4 Q 17.8 22.4 16.7 21.3 L 4.1 8.7 Z M 4.1 8.7 L 8.7 4.1 M 15.4 19.7 L 19.7 15.4", false, (2., 2.)),
        Brush => ("M 2 2 Q 3 5.2 2.8 7.7 Q 3 11 7.2 11 Q 11.6 10.1 10.3 6 Q 8.7 3.2 2 2 Z M 10 8 L 21 18 Q 23 20 20 22 L 8 11", false, (2., 2.)),
        // Adapted from tabler::CUT (MIT). Larger bows stay open behind the native cursor outline at 1x.
        Slice | Cut => (concat!(
            "M 4 2 L 15.2 15.1 M 20 2 L 8.8 15.1 ",
            "M 6 14 C 8.35 14 10.25 15.9 10.25 18.25 C 10.25 20.6 8.35 22.5 6 22.5 ",
            "C 3.65 22.5 1.75 20.6 1.75 18.25 C 1.75 15.9 3.65 14 6 14 Z ",
            "M 18 14 C 20.35 14 22.25 15.9 22.25 18.25 C 22.25 20.6 20.35 22.5 18 22.5 ",
            "C 15.65 22.5 13.75 20.6 13.75 18.25 C 13.75 15.9 15.65 14 18 14 Z"
        ), false, (4., 2.)),
        Delete => ("M 3 6 L 8 2 L 21 14 L 14 21 L 3 11 Z M 7.5 15 L 14 8.5 M 14 21 L 22 21", false, (3., 6.)),
        Select => ("M 3 3 L 9 3 M 3 3 L 3 9 M 14 3 L 21 3 L 21 9 M 21 14 L 21 21 L 15 21 M 9 21 L 3 21 L 3 15", false, (3., 3.)),
        Zoom => ("M 16 15 L 22 21 L 20.8 22 L 15 16 M 17 9.5 C 17 19.1 2 19.1 2 9.5 C 2 0 17 0 17 9.5 Z M 6 9.5 L 13 9.5 M 9.5 6 L 9.5 13", false, (9.5, 9.5)),
        Slip => ("M 3 5 L 3 19 M 21 5 L 21 19 M 5 12 L 10 7.4 L 10 10.5 L 14 10.5 L 14 7.4 L 19 12 L 14 16.6 L 14 13.5 L 10 13.5 L 10 16.6 Z", false, (12., 12.)),
        Mute => ("M 3 9 L 7 9 L 12 4.5 L 12 19.5 L 7 15 L 3 15 Z M 16 9 L 22 15 M 22 9 L 16 15", false, (7., 12.)),
        Speaker => ("M 3 9 L 7 9 L 12 4.5 L 12 19.5 L 7 15 L 3 15 Z M 15 8.5 Q 19 12 15 15.5 M 18 5 Q 25 12 18 19", false, (7., 12.)),
        Blend => ("M 2 5 L 8 5 L 15.5 18 L 22 18 M 2 18 L 8 18 L 15.5 5 L 22 5", false, (12., 12.)),
        _ => return None,
    };
    Some((TablerIcon { filled, d }, anchor))
}

pub(crate) fn clear_tool(icon: crate::icons::Icon) -> Option<(TablerIcon,(f32,f32))> {
    use crate::icons::Icon::*;
    let (d,filled,tip)=match icon {
        Pencil => ("M 2 2 L 8 3 L 22 17 L 17 22 L 3 8 Z M 4 8 L 8 4 M 14 19 L 19 14", false,(2.,2.)),
        Brush => ("M 2 2 L 9 3 L 12 6 L 6 12 L 3 9 Z M 9 10 L 20 21 L 22 19 L 11 8 Z",true,(2.,2.)),
        Slice | Cut => ("M 3 2 L 13 2 L 20 9 L 10 19 L 3 12 Z M 3 2 L 10 9 M 7 16 L 17 6 M 2 22 L 22 22",false,(3.,2.)),
        Delete => ("M 2 7 L 7 2 L 22 17 L 17 22 L 2 7 Z M 8 13 L 13 8 M 3 22 L 16 22",false,(2.,7.)),
        Select => ("M 3 3 L 21 3 L 21 21 L 3 21 Z M 7 12 L 17 12 M 12 7 L 12 17",false,(3.,3.)),
        Slip => ("M 1 12 L 7 6 L 7 10 L 17 10 L 17 6 L 23 12 L 17 18 L 17 14 L 7 14 L 7 18 Z",true,(12.,12.)),
        Zoom | Search => ("M 15 15 L 22 22 M 17 10 C 17 19.3 3 19.3 3 10 C 3 0.7 17 0.7 17 10 Z",false,(10.,10.)),
        _ => return smooth_tool(icon),
    };
    Some((TablerIcon {d,filled},tip))
}

fn edit_art(tool: PlTool, smooth: bool) -> Art {
    let (path, anchor) = match tool {
        PlTool::Draw => (
            "M 2 2 L 8 4 L 21 17 Q 22 18 21 19 L 19 21 Q 18 22 17 21 L 4 8 Z M 4 8 L 8 4 M 15 19 L 19 15",
            (2., 2.),
        ),
        PlTool::Paint => (
            "M 2 2 Q 3 6 3.5 8 Q 5 12 9 10 L 11 8 Q 13 4 8 4 Q 5 4 2 2 Z M 9 10 L 18 21 Q 20 23 22 20 L 11 8",
            (2., 2.),
        ),
        PlTool::Slice => (
            "M 2 2 L 12 5 L 20 13 L 16 17 L 6 9 Z M 12 5 L 8 10 M 16 17 L 19 20 L 22 17 L 20 15",
            (2., 2.),
        ),
        PlTool::Delete => (
            "M 3 5 L 10 3 L 21 14 L 14 21 L 3 10 Z M 8 15 L 15 8",
            (3., 5.),
        ),
        PlTool::Select => (
            "M 3 9 L 3 3 L 9 3 M 15 3 L 21 3 L 21 9 M 21 15 L 21 21 L 15 21 M 9 21 L 3 21 L 3 15",
            (3., 3.),
        ),
        PlTool::Zoom => (
            "M 15.5 15.5 L 22 22 M 17 10 C 17 19.3 3 19.3 3 10 C 3 .7 17 .7 17 10 Z M 7 10 L 13 10 M 10 7 L 10 13",
            (10., 10.),
        ),
        PlTool::Mute => (
            "M 3 9 L 7 9 L 12 5 L 12 19 L 7 15 L 3 15 Z M 16 9 L 22 15 M 22 9 L 16 15",
            (8., 12.),
        ),
        PlTool::Playback => (
            "M 3 9 L 7 9 L 12 5 L 12 19 L 7 15 L 3 15 Z M 16 8 Q 21 12 16 16 M 19 5 Q 26 12 19 19",
            (8., 12.),
        ),
        PlTool::Slip => (
            "M 3 5 L 3 19 M 21 5 L 21 19 M 6 12 L 18 12 M 9 9 L 6 12 L 9 15 M 15 9 L 18 12 L 15 15",
            (12., 12.),
        ),
        PlTool::Comp => (
            "M 3 4 L 11 4 L 11 9 L 21 9 M 3 15 L 11 15 L 11 20 L 21 20 M 8 12 L 14 12",
            (11., 12.),
        ),
    };
    let hot = match tool {
        PlTool::Draw | PlTool::Paint | PlTool::Slice | PlTool::Delete | PlTool::Select => {
            super::TOOL_TIP
        }
        _ => (16., 16.),
    };
    if smooth && let Some((shape, anchor)) = smooth_tool(crate::icons::playlist_tool(tool)) {
        return Art { shape, anchor, hot };
    }
    Art {
        shape: TablerIcon {
            filled: false,
            d: path,
        },
        anchor,
        hot,
    }
}

fn artwork(cursor: Cursor, smooth: bool) -> Option<Art> {
    let center = (12., 12.);
    let palm = (16., 16.);
    let (path, filled, anchor, hot) = match cursor {
        Cursor::Default if smooth => (
            "M 3 2 L 3.7 21 L 8.5 16 L 12.1 23 L 15.1 21.4 L 11.6 14.7 L 19.2 14 Z",
            true, (3., 2.), (4., 4.),
        ),
        Cursor::Default => (
            "M 3 2 L 18 12 L 11 13 L 15 20 L 12 22 L 8 15 L 4 20 Z",
            true,
            (3., 2.),
            (4., 4.),
        ),
        Cursor::Playlist(_, GAIN) => (
            "M 8 13 L 8 3 Q 9 0 11 3 L 12 10 Q 17 10 20 13 L 19 18 L 16 22 L 10 22 L 4 15 Q 2 11 5 11 Z",
            true,
            (9.5, 2.),
            (15., 5.),
        ),
        Cursor::Playlist(_, GRAB) => (
            // One perimeter: the side thumb, four splayed fingers and the wrist.
            concat!(
                "M 6.5 14 L 3 11.5 Q 0.5 10 1.5 13 L 5.5 19 ",
                "Q 7 22 10 22 L 15.5 22 Q 18 22 19.5 18 L 23 8.5 Q 24 5.5 21.5 6.5 L 18 13 ",
                "L 19.5 5 Q 19.5 2 17 4 L 14.5 11 L 14 2 Q 13 0 11.5 2 L 11 10.5 ",
                "L 8 4 Q 6 2 5.5 4.5 Z"
            ),
            true,
            center,
            palm,
        ),
        Cursor::Playlist(_, GRABBING | COPYING) => (
            "M 6 13 L 4 11 Q 1 10 2.5 14 L 6 19 L 10 22 L 16 22 Q 20 21 21 17 L 21 11 Q 21 7 18 9 L 17 10 Q 16 5 13 8 Q 11 4 9 8 Q 6 5 5.5 9 Z",
            true,
            center,
            palm,
        ),
        Cursor::EwResize | Cursor::Playlist(_, RESIZE) => (
            "M 2 12 L 22 12 M 6 8.5 L 2 12 L 6 15.5 M 18 8.5 L 22 12 L 18 15.5",
            false,
            center,
            palm,
        ),
        Cursor::NsResize => (
            "M 12 2 L 12 22 M 8.5 6 L 12 2 L 15.5 6 M 8.5 18 L 12 22 L 15.5 18",
            false,
            center,
            palm,
        ),
        Cursor::NwseResize => (
            "M 4.5 4.5 L 19.5 19.5 M 4.5 10 L 4.5 4.5 L 10 4.5 M 14 19.5 L 19.5 19.5 L 19.5 14",
            false,
            center,
            palm,
        ),
        Cursor::NeswResize => (
            "M 4.5 19.5 L 19.5 4.5 M 4.5 14 L 4.5 19.5 L 10 19.5 M 14 4.5 L 19.5 4.5 L 19.5 10",
            false,
            center,
            palm,
        ),
        Cursor::Text => (
            "M 9 3 L 15 3 M 12 3 L 12 21 M 9 21 L 15 21",
            false,
            center,
            palm,
        ),
        Cursor::Playlist(_, super::STRETCH) => (
            "M 2 6 L 2 18 M 22 6 L 22 18 M 5 12 L 19 12 M 5 12 L 8 9 M 5 12 L 8 15 M 19 12 L 16 9 M 19 12 L 16 15 M 12 7 L 12 17",
            false,
            center,
            palm,
        ),
        Cursor::Playlist(_, phase @ 11..) => {
            use vocal::Tool::*;
            let tool = *vocal::TOOLS.get(usize::from(phase - 11))?;
            match tool {
                Main => return artwork(Cursor::Default, smooth),
                Hand => return artwork(Cursor::Playlist(PlTool::Draw, GRAB), smooth),
                Split => return Some(edit_art(PlTool::Slice, smooth)),
                Draw => return Some(edit_art(PlTool::Draw, smooth)),
                Zoom => return Some(edit_art(PlTool::Zoom, smooth)),
                Time => return artwork(Cursor::Playlist(PlTool::Slip, RESIZE), smooth),
                Attack => (
                    "M 2 18 Q 6 18 9 7 Q 10 4 12 8 Q 15 18 22 18 M 9 3 L 9 6",
                    false,
                    center,
                    palm,
                ),
                Select => (
                    "M 3 12 L 12 12 M 6 15 L 9 12 L 6 9 M 17 3 L 17 21 M 14 6 L 17 3 L 20 6",
                    false,
                    center,
                    palm,
                ),
                Modulation => (
                    "M 2 12 Q 5 0 9 12 Q 13 24 17 12 Q 20 3 22 12",
                    false,
                    center,
                    palm,
                ),
                Drift => ("M 2 18 Q 7 18 10 12 Q 14 5 22 6", false, center, palm),
                Transition => (
                    "M 2 17 L 8 17 Q 11 17 12 12 Q 13 7 16 7 L 22 7",
                    false,
                    center,
                    palm,
                ),
                Formant => (
                    "M 2 18 L 6 10 L 10 18 M 8 18 L 14 4 L 20 18 M 17 18 L 20 12 L 23 18",
                    false,
                    center,
                    palm,
                ),
                Amplitude => (
                    "M 4 15 L 4 9 L 8 9 L 13 5 L 13 19 L 8 15 Z M 17 9 Q 21 12 17 15",
                    false,
                    center,
                    palm,
                ),
            }
        }
        Cursor::Playlist(tool, _) => return Some(edit_art(tool, smooth)),
    };
    Some(Art {
        shape: TablerIcon { filled, d: path },
        anchor,
        hot,
    })
}

fn themed(cursor: Cursor, smooth: bool, clear: bool) -> Option<Art> {
    let mut art = artwork(cursor, smooth)?;
    if clear {
        match cursor {
            Cursor::Default => {
                art.shape=TablerIcon {filled:true,d:"M 3 2 L 3 21 L 8 16 L 11 23 L 14 22 L 11 15 L 19 15 Z"};
            }
            Cursor::Playlist(tool,0..=4) => {
                if let Some((shape,anchor))=clear_tool(crate::icons::playlist_tool(tool)) {
                    art.shape=shape;
                    art.anchor=anchor;
                }
            }
            _ => {}
        }
    }
    Some(art)
}

fn draw(canvas: &mut Canvas, art: &Art, cursor: Cursor, rect: Rect, color: Color) {
    canvas.icon_stroke(&art.shape, rect, color, if canvas.ml_clear { 1.45 * rect.w / 17. } else if canvas.ml_smooth { 1.65 * rect.w / 17. } else { 1.15 * rect.w / 17. });
    if matches!(cursor, Cursor::Playlist(_, 4 | COPYING)) {
        let d = rect.w / 17.;
        let (x, y) = (rect.right() + d, rect.bottom() - d);
        canvas.line(x - 2.5 * d, y, x + 2.5 * d, y, d, color);
        canvas.line(x, y - 2.5 * d, x, y + 2.5 * d, d, color);
    }
}

pub(super) fn sample(canvas: &mut Canvas, cursor: Cursor, rect: Rect, color: Color) -> bool {
    let Some(art) = themed(cursor, canvas.ml_smooth, canvas.ml_clear) else {
        return false;
    };
    let side = rect.w.min(rect.h) * 0.72;
    draw(
        canvas,
        &art,
        cursor,
        Rect::new(rect.cx() - side * 0.5, rect.cy() - side * 0.5, side, side),
        color,
    );
    true
}

#[cfg(test)]
fn mask(cursor: Cursor, scale: f32, smooth: bool) -> Option<(Canvas, u16, u16)> {
    themed_mask(cursor,scale,smooth,false)
}

fn themed_mask(cursor: Cursor, scale: f32, smooth: bool, clear: bool) -> Option<(Canvas, u16, u16)> {
    let art = themed(cursor, smooth, clear)?;
    let px = (32. * scale).ceil() as u32;
    let mut mask = Canvas::new(px, px, scale).ok()?;
    mask.ml_smooth = smooth;
    mask.ml_clear = clear;
    mask.set_icon_pack(0, true);
    mask.clear(Color::rgb(0));
    let size = match cursor {
        Cursor::Playlist(_, phase @ 0..=2) => [15.5, 18., 17.5][usize::from(phase)],
        _ => 17.,
    };
    let rect = super::align_tip(size, art.anchor, art.hot);
    draw(&mut mask, &art, cursor, rect, Color::rgb(0xffffff));
    Some((
        mask,
        (art.hot.0 * scale).round() as u16,
        (art.hot.1 * scale).round() as u16,
    ))
}

const INK: Color = Color::rgb(0xf1f2f3);

pub(crate) fn aero_source(cursor: Cursor, scale: f32) -> Option<CustomCursorSource> {
    let (mask,x,y) = themed_mask(cursor,super::native_cursor_scale(scale),false,true)?;
    let mut image=super::cursor_rgba_outlined(mask,0,Some(Color::rgb(0xffffff)),Some(Color::rgb(0x032852)))?;
    let width=image.pixmap.width() as usize;
    for (i,p) in image.pixmap.data_mut().chunks_exact_mut(4).enumerate() {
        // Tint the white face only, preserving antialias coverage and the navy outline.
        if p[0] > 28 {
            let v=(((i%width+i/width) as f32/width as f32)-0.25).clamp(0.,0.65);
            p[0]=(p[0] as f32*(1.-v)) as u8;
            p[1]=(p[1] as f32*(1.-v*0.33)) as u8;
        }
    }
    super::cursor_source_from_image(image,x,y)
}

pub(crate) fn clear_source(cursor: Cursor, scale: f32) -> Option<CustomCursorSource> {
    let (mask,x,y) = themed_mask(cursor,super::native_cursor_scale(scale),false,true)?;
    let image=super::cursor_rgba_outlined(mask,0,Some(Color::rgb(0x17181a)),Some(Color::rgb(0xfafaf8)))?;
    super::cursor_source_from_image(image,x,y)
}

pub(crate) fn source(
    cursor: Cursor,
    scale: f32,
    tint: Option<Color>,
    smooth: bool,
) -> Option<CustomCursorSource> {
    let (mask, x, y) = themed_mask(cursor, super::native_cursor_scale(scale), smooth, false)?;
    let fill = tint.unwrap_or(if smooth { Color::rgb(0x1c1c1e) } else { INK });
    let edge = smooth.then_some(Color::rgb(0xfafafa));
    let image = super::cursor_rgba_outlined(mask, 0, Some(fill), edge)?;
    super::cursor_source_from_image(image, x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playlist::PlTool;

    #[test]
    fn aero_cursors_follow_tool_and_scale() {
        for scale in [0.75,1.,1.25,1.5,2.,4.] {
            assert!(aero_source(Cursor::Default,scale).is_some());
            for phase in 0..=2 {
                assert!(aero_source(Cursor::Playlist(PlTool::Draw,phase),scale).is_some());
            }
        }
    }

    #[test]
    fn clear_pointers_keep_the_native_hotspot() {
        for &(_, cursor) in super::super::CURSOR_CHOICES.iter().chain(&[("Text", Cursor::Text)]) {
            for scale in [1., 1.25, 1.5, 2.] {
                let (_, x, y) = mask(cursor, scale, false).unwrap();
                let (new, cx, cy) = themed_mask(cursor, scale, false, true).unwrap();
                assert_eq!((cx, cy), (x, y));
                assert!(new.pixmap.data().chunks_exact(4).any(|p| p[0] > 0));
                assert!(clear_source(cursor,scale).is_some());
            }
        }
    }

    #[test]
    fn clean_editing_cursors_render_every_role_and_keep_the_tool_tip_fixed() {
        use super::super::{CURSOR_CHOICES, TOOL_TIP, cursor_rgba};
        let appearance = os_theme::design::graphite().appearance;
        let proofs =
            std::env::var_os("ML_STUDIO_EDITOR_CURSOR_PROOFS").map(std::path::PathBuf::from);
        for (i, &(label, cursor)) in CURSOR_CHOICES
            .iter()
            .chain(&[("Text", Cursor::Text)])
            .enumerate()
        {
            assert!(inherited(true, &appearance, cursor), "{label}");
            for scale in [0.75, 1., 1.25, 2., 4.] {
                let (mask, x, y) = mask(cursor, scale, false).unwrap();
                assert!(x < mask.pixmap.width() as u16 && y < mask.pixmap.height() as u16);
                let image = cursor_rgba(mask, 0, Some(INK)).unwrap();
                assert!(
                    image.pixmap.pixels().iter().any(|p| p.alpha() > 127),
                    "{label}"
                );
                assert_eq!(image.pixmap.pixel(0, 0).unwrap().alpha(), 0, "{label}");
                assert!(source(cursor, scale, None, false).is_some(), "{label}");
                if let Some(dir) = &proofs {
                    if scale == 2. {
                        image
                            .pixmap
                            .save_png(dir.join(format!("{i:02}.png")))
                            .unwrap();
                    }
                }
            }
        }
        let mut shapes = std::collections::HashSet::new();
        for tool in [PlTool::Draw, PlTool::Paint, PlTool::Slice] {
            for phase in 0..=4 {
                let (mask, x, y) = mask(Cursor::Playlist(tool, phase), 2., false).unwrap();
                assert_eq!((x, y), ((TOOL_TIP.0 * 2.) as u16, (TOOL_TIP.1 * 2.) as u16));
                let (x, y) = (u32::from(x), u32::from(y));
                let tip = (y - 1..=y + 1).any(|py| {
                    (x - 1..=x + 1).any(|px| mask.pixmap.pixel(px, py).unwrap().green() > 90)
                });
                assert!(tip, "{tool:?} phase {phase}");
                if phase >= 3 {
                    assert!(
                        shapes.insert(mask.pixmap.data().to_vec()),
                        "{tool:?} phase {phase}"
                    );
                }
            }
        }
    }

    #[test]
    fn smooth_scissors_keep_both_handles_open_and_anchor_the_blade() {
        use crate::icons::{self, Icon};

        for scale in [1., 1.5, 2.] {
            let mut bar = Canvas::new((24. * scale) as u32, (24. * scale) as u32, scale).unwrap();
            bar.ml_smooth = true;
            let r = Rect::new(0., 0., 24., 24.);
            icons::draw(&mut bar, Icon::Slice, r, Color::rgb(0xffffff));
            for cx in [6., 18.] {
                let ink = |y: f32| bar.pixmap.pixel((cx * scale) as u32, (y * scale) as u32).unwrap().red();
                assert!(ink(18.25) < 40 && ink(14.) > 120 && ink(22.5) > 120);
            }
            for phase in 0..=3 {
                let (mask, x, y) = mask(Cursor::Playlist(PlTool::Slice, phase), scale, true).unwrap();
                let side = [15.5, 18., 17.5, 17.][phase as usize];
                let r = super::super::align_tip(side, (4., 2.), super::super::TOOL_TIP);
                let tip = (i32::from(y)-1..=i32::from(y)).any(|py|
                    (i32::from(x)-1..=i32::from(x)).any(|px| mask.pixmap.pixel(px as u32, py as u32).unwrap().red() > 100));
                assert!(tip, "blade misses cut at scale {scale}, phase {phase}");
                let rgba = super::super::cursor_rgba_outlined(mask, 0, Some(Color::rgb(0x1c1c1e)), Some(Color::rgb(0xfafafa))).unwrap();
                for cx in [6., 18.] {
                    let x = ((r.x + r.w * cx / 24.) * scale).floor() as i32;
                    let y = ((r.y + r.h * 18.25 / 24.) * scale).floor() as i32;
                    assert!((y-1..=y+1).any(|py| (x-1..=x+1).any(|px|
                        rgba.pixmap.pixel(px as u32, py as u32).unwrap().alpha() < 150)),
                        "filled handle at scale {scale}, phase {phase}, handle {cx}");
                }
            }
        }
    }

    #[test]
    fn smooth_cursors_have_native_sources_and_stable_hotspots_at_each_scale() {
        for &(_, cursor) in super::super::CURSOR_CHOICES.iter().chain(&[("Text", Cursor::Text)]) {
            for scale in [0.75, 1., 1.25, 2.] {
                let (mask, x, y) = mask(cursor, scale, true).unwrap();
                assert!(x < mask.pixmap.width() as u16 && y < mask.pixmap.height() as u16);
                assert!(mask.pixmap.pixels().iter().any(|pixel| pixel.red() > 160));
                assert!(source(cursor, scale, None, true).is_some());
            }
        }
        let (original, ..) = mask(Cursor::Default, 2., false).unwrap();
        let (smooth, ..) = mask(Cursor::Default, 2., true).unwrap();
        assert_ne!(original.pixmap.data(), smooth.pixmap.data());
    }

    #[test]
    fn clean_cursor_gestures_keep_their_hotspots_and_compact_bounds() {
        let base = os_theme::design::graphite().appearance;
        let hand = Cursor::Playlist(PlTool::Draw, GRAB);
        assert!(inherited(true, &base, hand));
        assert!(!inherited(false, &base, hand));
        let mut custom = base;
        let role = cursor_role(hand);
        custom.cursor_variants[role / 16][role % 16] = 1;
        assert!(!inherited(true, &custom, hand));
        for scale in [0.75, 1., 1.25, 1.5, 2., 4.] {
            for (cursor, hx, hy) in [
                (Cursor::Default, 4., 4.),
                (Cursor::Playlist(PlTool::Draw, GAIN), 15., 5.),
                (hand, 16., 16.),
                (Cursor::Playlist(PlTool::Draw, GRABBING), 16., 16.),
                (Cursor::Playlist(PlTool::Draw, COPYING), 16., 16.),
                (Cursor::EwResize, 16., 16.),
                (Cursor::NsResize, 16., 16.),
                (Cursor::NwseResize, 16., 16.),
                (Cursor::NeswResize, 16., 16.),
            ] {
                let (mask, x, y) = mask(cursor, scale, false).unwrap();
                assert_eq!(
                    (x, y),
                    ((hx * scale).round() as u16, (hy * scale).round() as u16)
                );
                let rendered = crate::playlist_tools::cursor_rgba(mask, 0, Some(INK)).unwrap();
                if cursor == hand && scale == 1. {
                    let p = rendered
                        .pixmap
                        .pixel(x.into(), y.into())
                        .unwrap()
                        .demultiply();
                    assert_eq!((p.red(), p.green(), p.blue()), (INK.r, INK.g, INK.b));
                    if let Some(path) = std::env::var_os("ML_STUDIO_GRAB_CURSOR_PREVIEW") {
                        rendered.pixmap.save_png(path).unwrap();
                    }
                }
                let mut bounds = (u32::MAX, u32::MAX, 0u32, 0u32);
                for (i, p) in rendered
                    .pixmap
                    .pixels()
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.alpha() > 32)
                {
                    let x = i as u32 % rendered.pixmap.width();
                    let y = i as u32 / rendered.pixmap.width();
                    bounds = (
                        bounds.0.min(x),
                        bounds.1.min(y),
                        bounds.2.max(x),
                        bounds.3.max(y),
                    );
                    assert!(p.red() <= p.alpha());
                }
                assert!(bounds.0 <= bounds.2 && bounds.1 <= bounds.3);
                let limit = (22. * scale).ceil() as u32 + 1;
                assert!(bounds.2 - bounds.0 < limit && bounds.3 - bounds.1 < limit);
                assert!(source(cursor, scale, None, false).is_some());
            }
        }

        // At the fingertip row, each of the four fingers is separated by daylight.
        // The side thumb begins below that row, separately from the index finger.
        let (open, _, _) = mask(hand, 4., false).unwrap();
        let runs = |y| {
            let mut last = false;
            (0..open.pixmap.width())
                .filter(|&x| {
                    let filled = open.pixmap.pixel(x, y).unwrap().green() > 127;
                    let start = filled && !last;
                    last = filled;
                    start
                })
                .count()
        };
        assert_eq!(runs(55), 4);
        assert!(open.pixmap.pixel(39, 67).unwrap().green() > 127);
    }
}
