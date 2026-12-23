// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Original themed artwork for Lemon Studio's controls.

use os_ui::{Canvas, Color, Glyph, Rect};

#[path = "icons_art.rs"]
mod art;
#[path = "icons_default.rs"]
mod original;
pub(crate) use original::default_shape;
pub(crate) use art::{Art, Gesture, artwork, gesture};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Minimize,
    Restore,
    Close,
    Play,
    Pause,
    Stop,
    Record,
    Metronome,
    WaitInput,
    Countdown,
    Blend,
    LoopRecord,
    Undo,
    /// `Undo` mirrored: an undone step of the undo history (the browser's History).
    Redo,
    Cut,
    Mic,
    Help,
    Save,
    SaveRender,
    Download,
    Exchange,
    Vote,
    Info,
    TypingKeyboard,
    AutoScroll,
    StepEdit,
    Slide,
    Link,
    MidiControl,
    Magnet,
    Playlist,
    PianoRoll,
    ChannelRack,
    Mixer,
    Browser,
    Project,
    Plug,
    Kick,
    Lock,
    Touch,
    ArrowRight,
    ArrowLeft,
    ArrowUp,
    ArrowDown,
    Back,
    Wave,
    Page,
    Star,
    Folder,
    Search,
    Pencil,
    Brush,
    Delete,
    Mute,
    Slip,
    StretchBand,
    Slice,
    Select,
    Zoom,
    Speaker,
    Plus,
    Note,
    FolderOpen,
    FolderPlus,
    FileAudio,
    FileProject,
    FileText,
    FilePreset,
    FileZip,
    FileBlank,
    Gear,
    Wrench,
    User,
    Drive,
    Envelope,
    Repeat,
    Tick,
    Power,
    Score,
}

pub const CHOICES: &[(Icon, &str, &str)] = &[
    (Icon::Minimize, "Minimize", "MLStudioStyle.icon-0-color"),
    (Icon::Restore, "Restore", "MLStudioStyle.icon-1-color"),
    (Icon::Close, "Close", "MLStudioStyle.icon-2-color"),
    (Icon::Play, "Play", "MLStudioStyle.icon-3-color"),
    (Icon::Pause, "Pause", "MLStudioStyle.icon-4-color"),
    (Icon::Stop, "Stop", "MLStudioStyle.icon-5-color"),
    (Icon::Record, "Record", "MLStudioStyle.icon-6-color"),
    (Icon::Metronome, "Metronome", "MLStudioStyle.icon-7-color"),
    (Icon::WaitInput, "Start on input", "MLStudioStyle.icon-8-color"),
    (Icon::Countdown, "Recording lead-in", "MLStudioStyle.icon-9-color"),
    (Icon::Blend, "Blend", "MLStudioStyle.icon-10-color"),
    (Icon::LoopRecord, "Loop Record", "MLStudioStyle.icon-11-color"),
    (Icon::Undo, "Undo", "MLStudioStyle.icon-12-color"),
    (Icon::Redo, "Redo", "MLStudioStyle.icon-13-color"),
    (Icon::Cut, "Cut", "MLStudioStyle.icon-14-color"),
    (Icon::Mic, "Mic", "MLStudioStyle.icon-15-color"),
    (Icon::Help, "Help", "MLStudioStyle.icon-16-color"),
    (Icon::Save, "Save", "MLStudioStyle.icon-17-color"),
    (Icon::SaveRender, "Save Render", "MLStudioStyle.icon-18-color"),
    (Icon::Download, "Download", "MLStudioStyle.icon-19-color"),
    (Icon::Exchange, "Exchange", "MLStudioStyle.icon-20-color"),
    (Icon::Vote, "Vote", "MLStudioStyle.icon-21-color"),
    (Icon::Info, "Info", "MLStudioStyle.icon-22-color"),
    (Icon::TypingKeyboard, "Typing Keyboard", "MLStudioStyle.icon-23-color"),
    (Icon::AutoScroll, "Auto Scroll", "MLStudioStyle.icon-24-color"),
    (Icon::StepEdit, "Step Edit", "MLStudioStyle.icon-25-color"),
    (Icon::Slide, "Slide", "MLStudioStyle.icon-26-color"),
    (Icon::Link, "Link", "MLStudioStyle.icon-27-color"),
    (Icon::MidiControl, "Midi Control", "MLStudioStyle.icon-28-color"),
    (Icon::Magnet, "Snap", "MLStudioStyle.icon-29-color"),
    (Icon::Playlist, "Playlist", "MLStudioStyle.icon-30-color"),
    (Icon::PianoRoll, "Piano Roll", "MLStudioStyle.icon-31-color"),
    (Icon::ChannelRack, "Channel Rack", "MLStudioStyle.icon-32-color"),
    (Icon::Mixer, "Mixer", "MLStudioStyle.icon-33-color"),
    (Icon::Browser, "Browser", "MLStudioStyle.icon-34-color"),
    (Icon::Project, "Project", "MLStudioStyle.icon-35-color"),
    (Icon::Plug, "Plug", "MLStudioStyle.icon-36-color"),
    (Icon::Kick, "Kick", "MLStudioStyle.icon-37-color"),
    (Icon::Touch, "Touch", "MLStudioStyle.icon-38-color"),
    (Icon::ArrowRight, "Arrow Right", "MLStudioStyle.icon-39-color"),
    (Icon::ArrowLeft, "Arrow Left", "MLStudioStyle.icon-40-color"),
    (Icon::ArrowUp, "Arrow Up", "MLStudioStyle.icon-41-color"),
    (Icon::ArrowDown, "Arrow Down", "MLStudioStyle.icon-42-color"),
    (Icon::Back, "Back", "MLStudioStyle.icon-43-color"),
    (Icon::Wave, "Wave", "MLStudioStyle.icon-44-color"),
    (Icon::Page, "Page", "MLStudioStyle.icon-45-color"),
    (Icon::Star, "Star", "MLStudioStyle.icon-46-color"),
    (Icon::Folder, "Folder", "MLStudioStyle.icon-47-color"),
    (Icon::Search, "Search", "MLStudioStyle.icon-48-color"),
    (Icon::Pencil, "Pencil", "MLStudioStyle.icon-49-color"),
    (Icon::Brush, "Brush", "MLStudioStyle.icon-50-color"),
    (Icon::Delete, "Eraser / delete", "MLStudioStyle.icon-51-color"),
    (Icon::Mute, "Mute", "MLStudioStyle.icon-52-color"),
    (Icon::Slip, "Slip", "MLStudioStyle.icon-53-color"),
    (Icon::StretchBand, "Stretch", "MLStudioStyle.icon-54-color"),
    (Icon::Slice, "Slice", "MLStudioStyle.icon-55-color"),
    (Icon::Select, "Select", "MLStudioStyle.icon-56-color"),
    (Icon::Zoom, "Zoom", "MLStudioStyle.icon-57-color"),
    (Icon::Speaker, "Audition / playback", "MLStudioStyle.icon-58-color"),
    (Icon::Plus, "Plus", "MLStudioStyle.icon-59-color"),
    (Icon::Note, "Note", "MLStudioStyle.icon-60-color"),
    (Icon::FolderOpen, "Folder Open", "MLStudioStyle.icon-61-color"),
    (Icon::FolderPlus, "Folder Plus", "MLStudioStyle.icon-62-color"),
    (Icon::FileAudio, "File Audio", "MLStudioStyle.icon-63-color"),
    (Icon::FileProject, "File Project", "MLStudioStyle.icon-64-color"),
    (Icon::FileText, "File Text", "MLStudioStyle.icon-65-color"),
    (Icon::FilePreset, "File Preset", "MLStudioStyle.icon-66-color"),
    (Icon::FileZip, "File Zip", "MLStudioStyle.icon-67-color"),
    (Icon::FileBlank, "File Blank", "MLStudioStyle.icon-68-color"),
    (Icon::Gear, "Gear", "MLStudioStyle.icon-69-color"),
    (Icon::Wrench, "Wrench", "MLStudioStyle.icon-70-color"),
    (Icon::User, "User", "MLStudioStyle.icon-71-color"),
    (Icon::Drive, "Drive", "MLStudioStyle.icon-72-color"),
    (Icon::Envelope, "Envelope", "MLStudioStyle.icon-73-color"),
    (Icon::Repeat, "Repeat", "MLStudioStyle.icon-74-color"),
    (Icon::Tick, "Tick", "MLStudioStyle.icon-75-color"),
    (Icon::Power, "Power", "MLStudioStyle.icon-76-color"),
    (Icon::Score, "Score Editor", "MLStudioStyle.icon-77-color"),
];

pub fn playlist_tool(tool: crate::playlist::PlTool) -> Icon {
    use crate::playlist::PlTool;
    match tool {
        PlTool::Draw => Icon::Pencil,
        PlTool::Paint => Icon::Brush,
        PlTool::Slice => Icon::Slice,
        PlTool::Select => Icon::Select,
        PlTool::Comp => Icon::Blend,
        PlTool::Delete => Icon::Delete,
        PlTool::Mute => Icon::Mute,
        PlTool::Zoom => Icon::Zoom,
        PlTool::Slip => Icon::Slip,
        PlTool::Playback => Icon::Speaker,
    }
}

pub fn chrome(cv: &mut Canvas, icon: os_ui::ChromeIcon, r: Rect, color: Color) -> bool {
    let key = match icon {
        os_ui::ChromeIcon::Left => Icon::ArrowLeft,
        os_ui::ChromeIcon::Right => Icon::ArrowRight,
        os_ui::ChromeIcon::Up => Icon::ArrowUp,
        os_ui::ChromeIcon::Down => Icon::ArrowDown,
        os_ui::ChromeIcon::Check => Icon::Tick,
        os_ui::ChromeIcon::Close => Icon::Close,
    };
    let (choice, ink) = cv.icon_override(key as usize);
    if cv.icon_pack() == 0 && choice == 0 && ink.is_none() { return false; }
    draw(cv, key, r, color);
    true
}

/// Draw a family-specific icon at the normal control bounds.
pub fn draw(cv: &mut Canvas, icon: Icon, r: Rect, c: Color) {
    draw_with_default(cv, icon, default_shape(icon), r, c);
}

/// Keep the original artwork at sites that used a separate symbol for the same action.
pub(crate) fn clear_icon(icon: Icon) -> Option<os_ui::tabler::TablerIcon> {
    use Icon::*;
    let (d, filled) = match icon {
        Play => ("M 5 2 L 22 12 L 5 22 Z", true),
        Stop => ("M 4 4 L 20 4 L 20 20 L 4 20 Z", true),
        Pause => ("M 5 4 L 10 4 L 10 20 L 5 20 Z M 14 4 L 19 4 L 19 20 L 14 20 Z",true),
        Record => ("M 12 3 C 24 3 24 21 12 21 C 0 21 0 3 12 3 Z",true),
        Playlist => ("M 2 4 L 22 4 L 22 7 L 2 7 Z M 2 10 L 22 10 L 22 13 L 2 13 Z M 2 16 L 22 16 L 22 19 L 2 19 Z", true),
        Mixer => ("M 4 3 L 4 21 M 12 3 L 12 21 M 20 3 L 20 21 M 1 9 L 7 9 M 9 16 L 15 16 M 17 6 L 23 6",false),
        ChannelRack => ("M 4 3 L 7 3 L 7 21 L 4 21 Z M 10 3 L 13 3 L 13 21 L 10 21 Z M 16 3 L 19 3 L 19 21 L 16 21 Z",true),
        PianoRoll => ("M 2 15 L 10 15 L 10 19 L 2 19 Z M 10 10 L 22 10 L 22 14 L 10 14 Z M 6 5 L 14 5 L 14 9 L 6 9 Z",true),
        Browser => ("M 2 4 L 22 4 L 22 20 L 2 20 Z M 8 4 L 8 20 M 11 8 L 19 8 M 11 12 L 17 12",false),
        Metronome => ("M 7 7 C 13.6 7 13.6 17 7 17 C 0.4 17 0.4 7 7 7 Z M 17 7 C 23.6 7 23.6 17 17 17 C 10.4 17 10.4 7 17 7 Z",false),
        Repeat => ("M 3 7 L 21 7 L 21 17 L 3 17 Z M 7 7 L 7 17 M 17 7 L 17 17",false),
        Magnet => ("M 4 3 L 4 21 M 12 3 L 12 21 M 20 3 L 20 21 M 2 8 L 22 8 M 2 16 L 22 16",false),
        Minimize => ("M 4 17 L 20 17", false),
        Restore => ("M 5 5 L 19 5 L 19 19 L 5 19 Z",false),
        Close => ("M 5 5 L 19 19 M 19 5 L 5 19",false),
        ArrowDown => ("M 3 7 L 21 7 L 12 17 Z",true),
        ArrowRight => ("M 7 3 L 17 12 L 7 21 Z",true),
        ArrowLeft => ("M 17 3 L 7 12 L 17 21 Z",true),
        ArrowUp => ("M 3 17 L 21 17 L 12 7 Z",true),
        Folder => ("M 2 6 L 9 6 L 11 8 L 22 8 L 22 19 L 2 19 Z",false),
        Wave => ("M 2 11 L 2 13 M 6 6 L 6 18 M 10 2 L 10 22 M 14 8 L 14 16 M 18 5 L 18 19 M 22 10 L 22 14",false),
        _ => return crate::playlist_tools::clean_cursor::clear_tool(icon).map(|p| p.0),
    };
    Some(os_ui::tabler::TablerIcon { d, filled })
}

pub fn draw_with_default(
    cv: &mut Canvas, icon: Icon, original: &os_ui::tabler::TablerIcon, r: Rect, c: Color,
) {
    let (choice, color) = cv.icon_override(icon as usize);
    if cv.icon_pack() == 0 && choice == 0 && color.is_none() {
        if cv.fl_aero && cv.icon_color().is_none() {
            let ink = match icon {
                Icon::Folder | Icon::FolderOpen | Icon::Browser | Icon::Pencil => Color::rgb(0xd18100),
                Icon::Cut | Icon::Playlist | Icon::Mixer | Icon::Brush => Color::rgb(0x015da4),
                Icon::Magnet | Icon::Record => Color::rgb(0xc52233),
                _ => c,
            }.with_alpha(c.a);
            let stroke=(r.w.min(r.h)*0.094).clamp(1.,1.95);
            cv.icon_stroke(original,Rect {y:r.y+0.9,..r},os_ui::aero::WHITE.with_alpha(c.a/2),stroke+0.4);
            cv.icon_stroke(original,r,ink,stroke);
        } else if cv.ml_clear {
            let shape = clear_icon(icon);
            cv.icon_stroke(shape.as_ref().unwrap_or(original),r,c,(r.w.min(r.h)*0.088).clamp(1.,1.8));
        } else if cv.ml_smooth && let Some((shape, _)) = crate::playlist_tools::clean_cursor::smooth_tool(icon) {
            cv.icon_stroke(&shape, r, c, 1.55 * r.w.min(r.h) / 17.);
        } else {
            cv.icon(original, r, c);
        }
    } else {
        let family = cv.icon_pack();
        let selected = choice.checked_sub(1).unwrap_or(family);
        if selected==os_theme::appearance::VINTAGE_ICON_PACK && color.is_none() && cv.icon_color().is_none()
            && crate::vintage_skin::icon(cv,icon,r) {return;}
        cv.set_icon_pack(selected, false);
        let ink = color.map(|ink| ink.with_alpha(c.a)).unwrap_or(c);
        if selected == 0 {
            cv.icon(original, r, ink);
        } else {
            let global = cv.icon_color();
            if color.is_some() { cv.set_icon_color(color); }
            cv.art_icon(&artwork(icon, selected).shape, r, ink);
            cv.set_icon_color(global);
        }
        cv.set_icon_pack(family, false);
    }
}

/// The ML emblem in a single tint for toolbar and workspace chrome.
pub fn logo(cv: &mut Canvas, cx: f32, cy: f32, r: f32, c: Color) {
    if cv.fl_aero {
        let (x,y,k)=(cx-r,cy-r,r/12.);
        let mut leaf=Glyph::new();
        leaf.commands("M 7 19 C 2 7 15 7 24 1 C 20 9 23 22 7 19 Z",x,y,k,None);
        cv.glyph(Color::rgb(0x218319),&leaf);
        let mut inner=Glyph::new();
        inner.commands("M 8 18 C 5 8 16 8 23 2 C 18 10 21 21 8 18 Z",x,y,k,None);
        cv.glyph(os_ui::aero::LIME,&inner);
        cv.line(x+7.*k,y+18.*k,x+20.*k,y+6.*k,1.3*k,Color::rgb(0x5ca012));
        cv.line(x+7.*k,y+17.*k,x+20.*k,y+5.*k,k,os_ui::aero::WHITE);
        cv.fill_polygon(&[(x,y+18.*k),(x+3.5*k,y+10.*k),(x+7.*k,y+18.*k)],os_ui::aero::BLUE);
        os_ui::aero::orb(cv,x+3.5*k,y+18.*k,3.55*k,Color::rgb(0x00caff));
        return;
    }
    let mut g = Glyph::new();
    let scale = 2.0 * r / 880.0;
    let (x, y) = (cx - r, cy - r);
    g.commands("M 0 438 L 153 288 L 254 393 L 428 201 L 428 650 L 668 650 L 439 878 L 209 650 L 350 650 L 350 408 L 254 523 L 153 408 L 153 591 Z", x, y, scale, None);
    g.commands("M 180 262 L 442 0 L 878 438 L 823 495 L 542 202 L 542 505 L 813 505 L 715 603 L 464 603 L 464 139 L 447 123 L 251 329 Z", x, y, scale, None);
    cv.glyph(c, &g);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playlist::PlTool;

    #[test]
    fn default_icons_use_the_original_rendering() {
        let rect = Rect::new(4.0, 4.0, 18.0, 18.0);
        let ink = Color::rgb(0xece8dd);
        let mut actual = Canvas::new(26, 26, 1.0).unwrap();
        let mut expected = Canvas::new(26, 26, 1.0).unwrap();
        actual.set_chrome_art(chrome);
        assert!(!actual.chrome_icon(os_ui::ChromeIcon::Right, rect, ink));
        assert!(crate::playlist_tools::window_cursor_source(crate::app::Cursor::Default, 1.0, 0, false).is_none());

        for icon in [Icon::Metronome, Icon::ChannelRack, Icon::StretchBand, Icon::Delete, Icon::Vote] {
            actual.clear(Color::rgb(0));
            expected.clear(Color::rgb(0));
            draw(&mut actual, icon, rect, ink);
            expected.icon(default_shape(icon), rect, ink);
            assert_eq!(actual.pixmap.data(), expected.pixmap.data(), "{icon:?}");
        }
    }

    #[test]
    fn individual_icons_mix_on_the_default_base() {
        let mut a = os_theme::appearance::Appearance::default();
        let role = Icon::Pencil as usize;
        a.icon_variants[role / 16][role % 16] = 23;
        let mut actual = Canvas::new(28, 28, 1.0).unwrap();
        let mut expected = Canvas::new(28, 28, 1.0).unwrap();
        let r = Rect::new(3.0, 3.0, 22.0, 22.0);
        let ink = Color::rgb(0xffffff);
        actual.set_icon_overrides(a);
        assert_eq!(actual.icon_override(role), (0, None), "legacy Default themes keep original artwork");
        a.icon_mixing = true;
        actual.set_icon_overrides(a);
        draw(&mut actual, Icon::Pencil, r, ink);
        expected.set_icon_pack(22, false);
        expected.art_icon(&artwork(Icon::Pencil, 22).shape, r, ink);
        assert_eq!(actual.pixmap.data(), expected.pixmap.data());
        assert_eq!(actual.icon_pack(), 0);
        actual.set_chrome_art(chrome);
        assert!(!actual.chrome_icon(os_ui::ChromeIcon::Close, r, ink));
        let role = Icon::Close as usize;
        a.icon_variants[role / 16][role % 16] = 24;
        actual.set_icon_overrides(a);
        assert!(actual.chrome_icon(os_ui::ChromeIcon::Close, r, ink));
    }

    #[test]
    fn authored_icon_atlas_covers_all_families_and_tools() {
        let all = [
            Icon::Minimize,
            Icon::Restore,
            Icon::Close,
            Icon::Play,
            Icon::Pause,
            Icon::Stop,
            Icon::Record,
            Icon::Metronome,
            Icon::WaitInput,
            Icon::Countdown,
            Icon::Blend,
            Icon::LoopRecord,
            Icon::Undo,
            Icon::Redo,
            Icon::Cut,
            Icon::Mic,
            Icon::Help,
            Icon::Save,
            Icon::SaveRender,
            Icon::Download,
            Icon::Exchange,
            Icon::Vote,
            Icon::Info,
            Icon::TypingKeyboard,
            Icon::AutoScroll,
            Icon::StepEdit,
            Icon::Slide,
            Icon::Link,
            Icon::MidiControl,
            Icon::Magnet,
            Icon::Playlist,
            Icon::PianoRoll,
            Icon::ChannelRack,
            Icon::Mixer,
            Icon::Browser,
            Icon::Project,
            Icon::Plug,
            Icon::Kick,
            Icon::Touch,
            Icon::ArrowRight,
            Icon::ArrowLeft,
            Icon::ArrowUp,
            Icon::ArrowDown,
            Icon::Back,
            Icon::Wave,
            Icon::Page,
            Icon::Star,
            Icon::Folder,
            Icon::Search,
            Icon::Pencil,
            Icon::Brush,
            Icon::Delete,
            Icon::Mute,
            Icon::Slip,
            Icon::StretchBand,
            Icon::Slice,
            Icon::Select,
            Icon::Zoom,
            Icon::Speaker,
            Icon::Plus,
            Icon::Note,
            Icon::FolderOpen,
            Icon::FolderPlus,
            Icon::FileAudio,
            Icon::FileProject,
            Icon::FileText,
            Icon::FilePreset,
            Icon::FileZip,
            Icon::FileBlank,
            Icon::Gear,
            Icon::Wrench,
            Icon::User,
            Icon::Drive,
            Icon::Envelope,
            Icon::Repeat,
            Icon::Tick,
            Icon::Power,
        ];
        let mut c = Canvas::new(24, 24, 1.0).unwrap();
        for icon in all {
            for family in 1..os_ui::icon_packs::PACKS.len() as u8 {
                let art = artwork(icon, family);
                // Universal controls may share geometry: ornament is not a
                // substitute for a readable action at toolbar size.
                assert!(!art.shape.d.is_empty(), "{icon:?}, family {family}");
                c.set_icon_pack(family, false);
                c.begin_frame(None);
                c.clear(Color::rgb(0));
                draw(
                    &mut c,
                    icon,
                    Rect::new(3.0, 3.0, 18.0, 18.0),
                    Color::rgb(0xffffff),
                );
                assert!(
                    c.pixmap.pixels().iter().filter(|p| p.red() > 25).count() >= 9,
                    "{icon:?}, family {family}: readable mark at toolbar size"
                );
            }
        }

        let tools = [
            PlTool::Draw,
            PlTool::Paint,
            PlTool::Slice,
            PlTool::Delete,
            PlTool::Select,
            PlTool::Mute,
            PlTool::Playback,
            PlTool::Zoom,
            PlTool::Slip,
            PlTool::Comp,
        ];
        for family in 1..os_ui::icon_packs::PACKS.len() as u8 {
            let eraser = crate::playlist_tools::packed_cursor_canvas(PlTool::Delete, 3, 1.0, family).unwrap();
            assert!(
                eraser.pixmap.pixels().chunks_exact(32).skip(18).take(10)
                    .any(|row| row[18..29].iter().any(|pixel| pixel.alpha() > 128)),
                "eraser badge must stay inside the cursor, family {family}"
            );
            for tool in tools {
                for phase in [
                    3,
                    crate::playlist_tools::STRETCH,
                    crate::playlist_tools::GAIN,
                    crate::playlist_tools::GRAB,
                    crate::playlist_tools::COPYING,
                    crate::playlist_tools::RESIZE,
                ] {
                    assert!(
                        crate::playlist_tools::packed_cursor_source(tool, phase, 1.5, family)
                            .is_some()
                    );
                }
            }
            for cursor in [
                crate::app::Cursor::Default,
                crate::app::Cursor::EwResize,
                crate::app::Cursor::NsResize,
                crate::app::Cursor::NwseResize,
                crate::app::Cursor::NeswResize,
            ] {
                assert!(crate::playlist_tools::window_cursor_source(cursor, 1.5, family, false).is_some());
            }
        }

        if let Ok(path) = std::env::var("LEMON_ICON_ATLAS_PATH") {
            let mut sheet = Canvas::new(916, 16 + 48 * os_ui::icon_packs::PACKS.len() as u32, 1.0).unwrap();
            sheet.clear(Color::rgb(0x202326));
            let icons = [
                Icon::Metronome,
                Icon::WaitInput,
                Icon::Countdown,
                Icon::LoopRecord,
                Icon::PianoRoll,
                Icon::ChannelRack,
                Icon::Mixer,
                Icon::Playlist,
                Icon::Magnet,
                Icon::Cut,
                Icon::Pencil,
                Icon::Brush,
                Icon::Slice,
                Icon::Delete,
                Icon::StretchBand,
                Icon::Select,
                Icon::Mute,
                Icon::Speaker,
                Icon::Zoom,
            ];
            for family in 0..os_ui::icon_packs::PACKS.len() as u8 {
                sheet.set_icon_pack(family, false);
                let y = 11.0 + f32::from(family) * 48.0;
                sheet.fill_rrect(Rect::new(8.0, y, 898.0, 42.0), 4.0, Color::rgb(0x2c3032));
                sheet.text(
                    os_ui::Font::new(14),
                    17.0,
                    y + 13.0,
                    Color::rgb(0xdbe1df),
                    os_ui::icon_packs::get(family).name,
                );
                for (i, icon) in icons.into_iter().enumerate() {
                    draw(
                        &mut sheet,
                        icon,
                        Rect::new(92.0 + i as f32 * 36.0, y + 12.0, 18.0, 18.0),
                        Color::rgb(0xe9ebe7),
                    );
                }
                for (i, tool) in [PlTool::Draw, PlTool::Delete, PlTool::Select]
                    .into_iter()
                    .enumerate()
                {
                    let cursor =
                        crate::playlist_tools::packed_cursor_canvas(tool, 3, 1.0, family).unwrap();
                    let px: Vec<u8> = cursor
                        .pixmap
                        .pixels()
                        .iter()
                        .flat_map(|p| {
                            let p = p.demultiply();
                            [p.red(), p.green(), p.blue(), p.alpha()]
                        })
                        .collect();
                    sheet.image_rgba(
                        Rect::new(785.0 + i as f32 * 38.0, y + 4.0, 32.0, 32.0),
                        32,
                        32,
                        &px,
                    );
                }
            }
            sheet.pixmap.save_png(path).unwrap();
        }
    }
}
