// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Text: the bundled Cuprum face (SIL OFL 1.1, see `fonts/Cuprum/OFL.txt`).
//!
//! On Windows, text goes through GDI with ClearType: the destination pixels are copied into a DIB,
//! GDI draws the string over them (so ClearType blends against the real background), and the
//! result is copied back. On Linux and macOS, text is drawn from outlines in the Barlow family (`text_sw.rs`;
//! `OPENSTUDIO_TEXT=cuprum` for the portable engine). Elsewhere (and on Windows with `OPENSTUDIO_TEXT=portable`) the portable
//! engine draws grayscale text with fontdue on GDI's metrics model: the same cell height and
//! baseline, condensed widths by squeezing glyphs, synthetic bold and italic.
//!
//! A character the UI face does not have (Chinese, Japanese, Korean, Greek, ...) is drawn in a face of the system that
//! has it, on the same baseline: GDI tries Windows' own UI faces; the outline engine tries Cuprum, the bundled symbols,
//! and the system's fonts (`fallback.rs`). A string the UI face covers is drawn exactly as before.
// spec: ui/main-window.md §10 (typography)

use std::sync::atomic::{AtomicUsize, Ordering};

use os_theme::Color;
use tiny_skia::Pixmap;

/// Font objects the text engines hold (GDI fonts, loaded faces): the CPU panel's Misc reading.
static FONTS: AtomicUsize = AtomicUsize::new(0);

/// How many font objects the text engines hold now (spec: ui/main-window.md §13, Misc).
pub fn font_count() -> usize {
    FONTS.load(Ordering::Relaxed)
}

/// The UI face, embedded so every machine renders the same glyphs.
pub static CUPRUM: &[u8] = include_bytes!("../fonts/Cuprum/Cuprum.ttf");

/// Internal bundled face for the Graphite appearance, separate from user font choices.
pub const GRAPHITE_FONT: u8 = 5;
const INTER: &[u8] = include_bytes!("../../../plugins/ml-plasma/vendor/gridline/assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../plugins/ml-plasma/vendor/gridline/assets/fonts/Inter-SemiBold.ttf");

/// Which typeface a `Font` uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// Cuprum (bundled): all UI labels.
    Ui,
    /// The system's light UI face (Segoe UI Light on Windows): the song position display.
    Light,
    /// Windows-era lettering from the vintage skin configuration (Arial on Windows).
    Vintage,
}

impl Face {
    #[cfg(windows)]
    fn gdi_name(self) -> &'static str {
        match self {
            Face::Ui => "Cuprum",
            Face::Light => "Segoe UI",
            Face::Vintage => "Arial",
        }
    }
}

/// A font request, in logical pixels (GDI `LOGFONT` terms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Font {
    pub face: Face,
    /// Em height (GDI: negative `lfHeight`).
    pub size: u16,
    /// Average character width (GDI `lfWidth`); 0 = the face's natural proportions.
    pub width: u16,
    pub bold: bool,
    pub italic: bool,
    /// ClearType "natural" advances; `false` = GDI-compatible (hinted, whole-pixel) advances.
    pub natural: bool,
}

impl Font {
    /// Cuprum at `size` px with natural ClearType advances.
    pub const fn new(size: u16) -> Font {
        Font { face: Face::Ui, size, width: 0, bold: false, italic: false, natural: true }
    }
    pub const fn vintage(size: u16) -> Font {
        Font { face: Face::Vintage, size, width: 0, bold: false, italic: false, natural: false }
    }
    /// Horizontally condensed: `width` is the average character width in px.
    pub const fn condensed(size: u16, width: u16) -> Font {
        Font { face: Face::Ui, size, width, bold: false, italic: false, natural: false }
    }
    /// The light display face (song position digits).
    pub const fn light(size: u16, width: u16) -> Font {
        Font { face: Face::Light, size, width, bold: false, italic: false, natural: false }
    }
    pub const fn natural(self) -> Font {
        Font { natural: true, ..self }
    }
    pub const fn bold(self) -> Font {
        Font { bold: true, ..self }
    }
    pub const fn italic(self) -> Font {
        Font { italic: true, ..self }
    }
    /// GDI-compatible advances.
    pub const fn compat(self) -> Font {
        Font { natural: false, ..self }
    }
}

/// Device-pixel clip: (x0, y0, x1, y1), end-exclusive.
pub type ClipPx = (i32, i32, i32, i32);

pub struct TextEngine {
    theme_font: Option<portable::Fd>,
    theme_bold: Option<portable::Fd>,
    mute_theme: bool,
    pub(crate) labels: os_theme::custom::Labels,
    clean_typography: bool,
    theme_font_id: u8,
    theme_font_data: Option<std::sync::Arc<[u8]>>,
    /// GDI (Windows), unless the portable engine was asked for.
    #[cfg(windows)]
    gdi: Option<gdi::Gdi>,
    portable: portable::Fd,
    /// Linux and macOS: the outline engine with the Barlow family (`text_sw.rs`), unless Cuprum was asked for.
    #[cfg(unix)]
    sw: Option<sw::Sw>,
    /// macOS' own face (`SYSTEM_FONT`), read the first time a frame asks for it.
    #[cfg(target_os = "macos")]
    system: Option<sw::Sw>,
    #[cfg(target_os = "macos")]
    system_read: bool,
}

/// `TextEngine::set_theme_font`: the system's own interface face on macOS, Studio's bundled family elsewhere.
pub const SYSTEM_FONT: u8 = 5;

impl TextEngine {
    pub fn new() -> Result<TextEngine, String> {
        #[cfg(windows)]
        let gdi = match std::env::var("OPENSTUDIO_TEXT").as_deref() {
            Ok("portable") => None,
            _ => Some(gdi::Gdi::new()?),
        };
        Ok(TextEngine {
            theme_font: None,
            theme_bold: None,
            mute_theme: false,
            labels: Default::default(),
            clean_typography: false,
            theme_font_id: 0,
            theme_font_data: None,
            #[cfg(windows)]
            gdi,
            portable: portable::Fd::new()?,
            #[cfg(unix)]
            sw: match std::env::var("OPENSTUDIO_TEXT").as_deref() {
                Ok("cuprum") => None,
                _ => Some(sw::Sw::new()?),
            },
            #[cfg(target_os = "macos")]
            system: None,
            #[cfg(target_os = "macos")]
            system_read: false,
        })
    }

    #[cfg(windows)]
    pub(crate) fn set_grayscale(&mut self, enabled: bool) {
        if let Some(gdi) = &mut self.gdi {
            gdi.set_grayscale(enabled);
        }
    }

    pub fn mute_theme_font(&mut self, muted: bool) { self.mute_theme = muted; }

    pub(crate) fn set_clean_typography(&mut self, enabled: bool) -> bool {
        std::mem::replace(&mut self.clean_typography, enabled)
    }

    pub fn valid_theme_font(bytes: &[u8]) -> bool { portable::Fd::from_bytes(bytes).is_ok() }

    pub fn set_theme_font(&mut self, id: u8, data: Option<std::sync::Arc<[u8]>>) {
        let id = if id == SYSTEM_FONT { self.system_font() } else { id };
        let same_data = match (&self.theme_font_data, &data) {
            (None, None) => true,
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a,b),
            _ => false,
        };
        if id == self.theme_font_id && same_data { return; }
        self.theme_font_id = id;
        self.theme_font_data = data;
        let bytes: Option<&[u8]> = match id {
            1 => Some(CUPRUM),
            2 => Some(include_bytes!("../fonts/Barlow/BarlowSemiCondensed-Regular.ttf")),
            3 => Some(include_bytes!("../fonts/Barlow/BarlowCondensed-Medium.ttf")),
            4 => self.theme_font_data.as_deref(),
            GRAPHITE_FONT | 6 => Some(INTER),
            7 => Some(include_bytes!("../../../plugins/ml-plasma/vendor/gridline/assets/fonts/JetBrainsMono-Regular.ttf")),
            8 => Some(INTER_SEMIBOLD),
            _ => None,
        };
        self.theme_font = bytes.and_then(|bytes| portable::Fd::from_bytes(bytes).ok());
        // Studio's bundled family has a real semibold face. Pixel dilation closes
        // the counters of small labels and adds an artificial pixel to every advance.
        self.theme_bold = if id == 7 {
            portable::Fd::from_bytes(include_bytes!("../../../plugins/ml-plasma/vendor/gridline/assets/fonts/JetBrainsMono-Bold.ttf")).ok()
        } else if id == 8 {
            portable::Fd::from_bytes(include_bytes!("../../../plugins/ml-plasma/vendor/gridline/assets/fonts/Inter-Bold.ttf")).ok()
        } else if id == GRAPHITE_FONT || id == 6 {
            portable::Fd::from_bytes(INTER_SEMIBOLD).ok()
        } else if id == 2 {
            portable::Fd::from_bytes(include_bytes!("../fonts/Barlow/BarlowSemiCondensed-SemiBold.ttf")).ok()
        } else { None };
    }

    /// `SYSTEM_FONT` where the system's face can be read, else Studio's bundled family.
    fn system_font(&mut self) -> u8 {
        const STUDIO: u8 = 2;
        #[cfg(target_os = "macos")]
        {
            // Not where the portable engine was asked for (`OPENSTUDIO_TEXT`).
            if !std::mem::replace(&mut self.system_read, true) && self.sw.is_some() {
                self.system = sw::Sw::system();
            }
            if self.system.is_some() { return SYSTEM_FONT; }
        }
        STUDIO
    }

    /// The system's face, while it is the one in use.
    #[cfg(target_os = "macos")]
    fn system_face(&mut self) -> Option<&mut sw::Sw> {
        if self.theme_font_id != SYSTEM_FONT || self.mute_theme { return None; }
        self.system.as_mut()
    }

    pub(crate) fn custom_labels(&self) -> bool {
        !self.mute_theme && (self.labels != Default::default() || matches!(self.theme_font_id, 6..=8))
    }

    // One transformation for advance, baseline and rasterization. Keep the
    // fixed transport display, tiny scale marks and large display faces intact.
    fn label(&self, mut f: Font) -> Font {
        if f.face == Face::Light && f.width == 0 && self.custom_labels() && (9..=18).contains(&f.size) {
            f.face = Face::Ui;
        }
        if !self.mute_theme && f.face == Face::Ui && (9..=18).contains(&f.size) {
            f.size = f.size.saturating_add_signed(self.labels.delta as i16).clamp(8, 20);
            f.bold |= self.labels.bold;
            f.italic |= self.labels.italic;
        }
        f
    }

    fn theme_face(&mut self, f: Font) -> Option<(&mut portable::Fd, Font)> {
        if self.mute_theme { return None; }
        let f = if self.theme_font_id == GRAPHITE_FONT {
            // The older toolbar requests narrow average widths. Measure and draw Inter at
            // the same natural proportions for horizontal labels and rotated strip names.
            let size = if self.clean_typography {
                match f.size {
                    9..=10 => 10,
                    11..=13 => 12,
                    14..=16 => 14,
                    17..=19 => 18,
                    size => size,
                }
            } else {
                f.size
            };
            let size = if f.width == 0 { size } else { size.min(f.width.saturating_mul(2).saturating_add(3)) };
            Font { face: Face::Ui, width: 0, natural: true, size, ..f }
        } else if f.face == Face::Ui { f } else { return None };
        if f.bold && let Some(font) = &mut self.theme_bold {
            return Some((font, Font { bold: false, ..f }));
        }
        self.theme_font.as_mut().map(|font| (font, f))
    }

    /// (width, cell height) of `s` in device pixels.
    pub fn extent(&mut self, f: Font, scale: f32, s: &str) -> (i32, i32) {
        #[cfg(target_os = "macos")]
        if let Some(e) = self.system_face() { return e.extent(f, scale, s); }
        let f = self.label(f);
        if let Some((font, f)) = self.theme_face(f) { return font.extent(f, scale, s); }
        #[cfg(windows)]
        if self.portable.needs_fallback(s) { return self.portable.extent(f, scale, s); }
        #[cfg(windows)]
        if let Some(g) = &mut self.gdi {
            return g.extent(f, scale, s);
        }
        #[cfg(unix)]
        if let Some(e) = &mut self.sw {
            return e.extent(f, scale, s);
        }
        self.portable.extent(f, scale, s)
    }

    /// Cell height and ascent (device pixels).
    pub fn metrics(&mut self, f: Font, scale: f32) -> (i32, i32) {
        #[cfg(target_os = "macos")]
        if let Some(e) = self.system_face() { return e.metrics(f, scale); }
        let f = self.label(f);
        if let Some((font, f)) = self.theme_face(f) { return font.metrics(f, scale); }
        #[cfg(windows)]
        if let Some(g) = &mut self.gdi {
            return g.metrics(f, scale);
        }
        #[cfg(unix)]
        if let Some(e) = &mut self.sw {
            return e.metrics(f, scale);
        }
        self.portable.metrics(f, scale)
    }

    /// Draw `s` with its cell's top-left at device (x, y). `vertical` rotates it 90° counter-clockwise
    /// about that point (the string then reads upward from y, glyph tops facing left at x).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, pix: &mut Pixmap, clip: ClipPx, f: Font, scale: f32, x: i32, y: i32, c: Color, s: &str, vertical: bool) {
        if s.is_empty() || c.a == 0 {
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(e) = self.system_face() { return e.draw(pix, clip, f, scale, x, y, c, s, vertical); }
        let f = self.label(f);
        if let Some((font, f)) = self.theme_face(f) {
            return font.draw(pix, clip, f, scale, x, y, c, s, vertical);
        }
        #[cfg(windows)]
        if self.portable.needs_fallback(s) { return self.portable.draw(pix, clip, f, scale, x, y, c, s, vertical); }
        #[cfg(windows)]
        if let Some(g) = &mut self.gdi {
            return g.draw(pix, clip, f, scale, x, y, c, s, vertical);
        }
        #[cfg(unix)]
        if let Some(e) = &mut self.sw {
            return e.draw(pix, clip, f, scale, x, y, c, s, vertical);
        }
        self.portable.draw(pix, clip, f, scale, x, y, c, s, vertical);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_typography_uses_the_same_metrics_for_each_size_group() {
        let mut engine = TextEngine::new().unwrap();
        engine.set_theme_font(GRAPHITE_FONT, None);
        let label = "Arrangement";
        for scale in [1.0, 1.5] {
            engine.set_clean_typography(false);
            let normal_display = engine.extent(Font::new(24), scale, label);
            assert_ne!(engine.extent(Font::new(11), scale, label), engine.extent(Font::new(13), scale, label));

            engine.set_clean_typography(true);
            for (requested, standard) in [(9, 10), (11, 12), (13, 12), (16, 14), (19, 18)] {
                let (requested, standard) = (Font::new(requested), Font::new(standard));
                assert_eq!(engine.extent(requested, scale, label), engine.extent(standard, scale, label));
                assert_eq!(engine.metrics(requested, scale), engine.metrics(standard, scale));
            }
            assert_eq!(engine.extent(Font::new(24), scale, label), normal_display);
        }
    }
}

#[cfg(windows)]
mod gdi {
    use std::collections::HashMap;
    use std::hash::{BuildHasherDefault, Hash, Hasher};
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Graphics::Gdi::*;

    use super::{ClipPx, Face, Font, CUPRUM};
    use crate::cache::{Fx, Id, Lru};
    use os_theme::Color;
    use tiny_skia::Pixmap;

    /// A drawn string: the pixels it produced over the pixels it was drawn on. ClearType blends each pixel with the
    /// destination pixel under it, so the same string, font, colour and offset over the same background pixels gives
    /// the same result; a hit is checked field by field and pixel by pixel, so it is exact.
    struct Drawn {
        s: Box<str>,
        f: Font,
        scale: u32,
        vertical: bool,
        c: Color,
        /// Text origin relative to the region, and the region size (device px).
        at: (i32, i32, i32, i32),
        bg: Vec<u8>,
        out: Vec<u8>,
    }

    /// Register the embedded face once per process (private to the process).
    fn register_face() -> bool {
        static DONE: OnceLock<bool> = OnceLock::new();
        *DONE.get_or_init(|| {
            let mut n = 0u32;
            // SAFETY: CUPRUM is 'static; GDI copies the font data.
            let h = unsafe { AddFontMemResourceEx(CUPRUM.as_ptr().cast(), CUPRUM.len() as u32, std::ptr::null(), &mut n) };
            !h.is_null() && n > 0
        })
    }

    /// Windows' faces a character the UI face lacks is drawn in, the first that has it: the UI face (Latin, Greek,
    /// Cyrillic, Arabic, Hebrew, ...), then Chinese, Japanese, Korean, traditional Chinese, Indic, Thai and Lao, African
    /// scripts, Cherokee and Canadian syllabics, historic scripts, symbols.
    const FALLBACK: [&str; 11] = [
        "Segoe UI",
        "Microsoft YaHei UI",
        "Yu Gothic UI",
        "Malgun Gothic",
        "Microsoft JhengHei UI",
        "Nirmala UI",
        "Leelawadee UI",
        "Ebrima",
        "Gadugi",
        "Segoe UI Historic",
        "Segoe UI Symbol",
    ];
    /// Characters past the Basic Multilingual Plane (emoji, rare CJK) can't be looked up glyph by glyph here: the emoji
    /// face draws them.
    const ASTRAL: &str = "Segoe UI Emoji";
    const REQUESTED_FACES: [Face; 3] = [Face::Ui, Face::Light, Face::Vintage];

    /// Which face draws a character: 0 the requested face, `1 + i` the fallback face `i` (`FALLBACK`, then `ASTRAL`).
    type Fb = u8;

    pub struct Gdi {
        dc: HDC,
        dib: HBITMAP,
        old_bmp: HGDIOBJ,
        bits: *mut u8,
        cap: (i32, i32),
<<<<<<< HEAD
        fonts: HashMap<(Font, u32, bool, Fb), HFONT>,
        /// The faces' names: the requested faces, then `FALLBACK` and `ASTRAL`.
        names: Vec<Vec<u16>>,
        /// The face that draws a character of a requested face (`Fb`), found once.
        faces: HashMap<(Face, char), Fb>,
        /// A face's average character width at a size, for condensing a fallback face as much as the face it stands in for.
        avg: HashMap<(Font, u32, Fb), i32>,
||||||| 1e1823b5
        fonts: HashMap<(Font, u32, bool), HFONT>,
        names: [Vec<u16>; 3],
=======
        fonts: HashMap<(Font, u32, bool), HFONT>,
        grayscale: bool,
        names: [Vec<u16>; 3],
>>>>>>> ml-new
        metrics: HashMap<(Font, u32), (i32, i32)>,
        /// Text extents by (font, scale, string) hash: views measure the same labels every frame.
        extents: HashMap<u64, (i32, i32), BuildHasherDefault<Id>>,
        drawn: Lru<Drawn>,
        /// Background pixels of the region being drawn (reused buffer).
        bg: Vec<u8>,
    }

    impl Gdi {
        pub fn new() -> Result<Gdi, String> {
            if !register_face() {
                return Err("could not register the UI font".into());
            }
            // SAFETY: plain GDI object creation; failures are checked.
            let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
            if dc.is_null() {
                return Err("CreateCompatibleDC failed".into());
            }
            unsafe {
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextAlign(dc, TA_TOP | TA_LEFT);
            }
            let mut g = Gdi {
                dc,
                dib: std::ptr::null_mut(),
                old_bmp: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
                cap: (0, 0),
                fonts: HashMap::new(),
                grayscale: false,
                names: REQUESTED_FACES
                    .into_iter()
                    .map(Face::gdi_name)
                    .chain(FALLBACK)
                    .chain(Some(ASTRAL))
                    .map(|n| n.encode_utf16().chain(Some(0)).collect())
                    .collect(),
                faces: HashMap::new(),
                avg: HashMap::new(),
                metrics: HashMap::new(),
                extents: HashMap::default(),
                drawn: Lru::new(32 << 20),
                bg: Vec::new(),
            };
            g.ensure(256, 64)?;
            Ok(g)
        }

        fn ensure(&mut self, w: i32, h: i32) -> Result<(), String> {
            if w <= self.cap.0 && h <= self.cap.1 {
                return Ok(());
            }
            let (w, h) = (w.max(self.cap.0).max(64), h.max(self.cap.1).max(32));
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            // SAFETY: bmi is a valid header; `bits` receives the DIB memory owned by the bitmap.
            let dib = unsafe { CreateDIBSection(self.dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0) };
            if dib.is_null() || bits.is_null() {
                return Err("CreateDIBSection failed".into());
            }
            unsafe {
                let old = SelectObject(self.dc, dib);
                if self.dib.is_null() {
                    self.old_bmp = old;
                } else {
                    DeleteObject(self.dib);
                }
            }
            self.dib = dib;
            self.bits = bits.cast();
            self.cap = (w, h);
            Ok(())
        }

        pub(super) fn set_grayscale(&mut self, enabled: bool) {
            if self.grayscale != enabled {
                self.grayscale = enabled;
                self.drawn.clear();
            }
        }

        fn font(&mut self, f: Font, scale: f32, vertical: bool) -> HFONT {
            self.font_in(0, f, scale, vertical)
        }

        /// The font for request `f` in face `fb` (0: the requested face itself).
        fn font_in(&mut self, fb: Fb, f: Font, scale: f32, vertical: bool) -> HFONT {
            let key = (f, scale.to_bits(), vertical, fb);
            if let Some(h) = self.fonts.get(&key) {
                return *h;
            }
            let px = |v: u16| (f32::from(v) * scale).round() as i32;
            // A condensed request condenses a fallback face by the same factor: GDI's width is an average character
            // width, which differs from face to face.
            let width = if fb != 0 && f.width != 0 {
                let natural = Font { width: 0, ..f };
                let (own, theirs) = (self.avg_width(0, natural, scale), self.avg_width(fb, natural, scale));
                if own > 0 { (px(f.width) * theirs + own / 2) / own } else { px(f.width) }
            } else {
                px(f.width)
            };
            let name = if fb == 0 { f.face as usize } else { REQUESTED_FACES.len() - 1 + usize::from(fb) };
            let esc = if vertical { 900 } else { 0 };
            let quality = if f.face == Face::Vintage { u32::from(ANTIALIASED_QUALITY) } else if f.natural { CLEARTYPE_NATURAL_QUALITY } else { u32::from(CLEARTYPE_QUALITY) };
            // SAFETY: the face name is NUL-terminated UTF-16.
            let h = unsafe {
                CreateFontW(
                    -px(f.size),
                    width,
                    esc,
                    esc,
                    match (f.face, f.bold) {
                        (_, true) => 700,
                        (Face::Light, false) => 300,
                        (Face::Ui | Face::Vintage, false) => 400,
                    },
                    u32::from(f.italic),
                    0,
                    0,
                    u32::from(DEFAULT_CHARSET),
                    u32::from(OUT_DEFAULT_PRECIS),
                    u32::from(CLIP_DEFAULT_PRECIS),
                    quality,
                    u32::from(DEFAULT_PITCH),
                    self.names[name].as_ptr(),
                )
            };
            if !h.is_null() {
                super::FONTS.fetch_add(1, super::Ordering::Relaxed);
            }
            self.fonts.insert(key, h);
            h
        }

        /// Face `fb`'s average character width (px) at request `f`'s size, natural width.
        fn avg_width(&mut self, fb: Fb, f: Font, scale: f32) -> i32 {
            let key = (f, scale.to_bits(), fb);
            if let Some(a) = self.avg.get(&key) {
                return *a;
            }
            let font = self.font_in(fb, f, scale, false);
            let mut tm: TEXTMETRICW = unsafe { std::mem::zeroed() };
            // SAFETY: dc and font are valid; tm is a valid out-pointer.
            unsafe {
                SelectObject(self.dc, font);
                GetTextMetricsW(self.dc, &mut tm);
            }
            self.avg.insert(key, tm.tmAveCharWidth);
            tm.tmAveCharWidth
        }

        /// The face that draws `c` for a request in `face`: the requested face when it has the character (or no face
        /// does), else the first fallback face that has it.
        fn face_of(&mut self, face: Face, c: char) -> Fb {
            if c.is_control() || c.is_whitespace() {
                return 0;
            }
            if u32::from(c) > 0xFFFF {
                return FALLBACK.len() as Fb + 1;
            }
            if let Some(fb) = self.faces.get(&(face, c)) {
                return *fb;
            }
            let probe = Font { face, size: 16, width: 0, bold: false, italic: false, natural: true };
            let unit = [c as u16];
            let fb = (0..=FALLBACK.len() as Fb)
                .find(|&fb| {
                    let font = self.font_in(fb, probe, 1.0, false);
                    let mut glyph = 0u16;
                    // SAFETY: valid dc and font; one UTF-16 unit in, one glyph index out.
                    let n = unsafe {
                        SelectObject(self.dc, font);
                        GetGlyphIndicesW(self.dc, unit.as_ptr(), 1, &mut glyph, GGI_MARK_NONEXISTING_GLYPHS)
                    };
                    n == 1 && glyph != 0xFFFF
                })
                .unwrap_or(0);
            self.faces.insert((face, c), fb);
            fb
        }

        /// `s` split into runs of one face each, as (face, byte range); `None` when the requested face draws all of it.
        /// Combining marks stay in the run before them.
        fn runs(&mut self, face: Face, s: &str) -> Option<Vec<(Fb, std::ops::Range<usize>)>> {
            if s.is_ascii() {
                return None;
            }
            let mut runs: Vec<(Fb, std::ops::Range<usize>)> = Vec::new();
            for (i, c) in s.char_indices() {
                let end = i + c.len_utf8();
                let fb = match runs.last() {
                    Some(&(prev, _)) if super::joins(c) => prev,
                    _ => self.face_of(face, c),
                };
                match runs.last_mut() {
                    Some((prev, r)) if *prev == fb => r.end = end,
                    _ => runs.push((fb, i..end)),
                }
            }
            (runs.len() > 1 || runs.first().is_some_and(|r| r.0 != 0)).then_some(runs)
        }

        /// Horizontal width (px) of `s` in face `fb`.
        fn width_in(&mut self, fb: Fb, f: Font, scale: f32, s: &str) -> i32 {
            let font = self.font_in(fb, f, scale, false);
            let w: Vec<u16> = s.encode_utf16().collect();
            let mut sz = SIZE { cx: 0, cy: 0 };
            // SAFETY: valid dc, font and buffer.
            unsafe {
                SelectObject(self.dc, font);
                GetTextExtentPoint32W(self.dc, w.as_ptr(), w.len() as i32, &mut sz);
            }
            sz.cx
        }

        pub fn metrics(&mut self, f: Font, scale: f32) -> (i32, i32) {
            let key = (f, scale.to_bits());
            if let Some(m) = self.metrics.get(&key) {
                return *m;
            }
            let font = self.font(f, scale, false);
            let mut tm: TEXTMETRICW = unsafe { std::mem::zeroed() };
            // SAFETY: dc and font are valid; tm is a valid out-pointer.
            unsafe {
                SelectObject(self.dc, font);
                GetTextMetricsW(self.dc, &mut tm);
            }
            let m = (tm.tmHeight, tm.tmAscent);
            self.metrics.insert(key, m);
            m
        }

        pub fn extent(&mut self, f: Font, scale: f32, s: &str) -> (i32, i32) {
            let mut h = Fx::default();
            f.hash(&mut h);
            h.write_u32(scale.to_bits());
            h.write(s.as_bytes());
            let key = h.finish();
            if let Some(e) = self.extents.get(&key) {
                return *e;
            }
            let sz = match self.runs(f.face, s) {
                Some(runs) => {
                    let cx = runs.into_iter().map(|(fb, r)| self.width_in(fb, f, scale, &s[r])).sum();
                    SIZE { cx, cy: self.metrics(f, scale).0 }
                }
                None => {
                    let font = self.font(f, scale, false);
                    let w: Vec<u16> = s.encode_utf16().collect();
                    let mut sz = SIZE { cx: 0, cy: 0 };
                    // SAFETY: valid dc, font and buffer.
                    unsafe {
                        SelectObject(self.dc, font);
                        GetTextExtentPoint32W(self.dc, w.as_ptr(), w.len() as i32, &mut sz);
                    }
                    sz
                }
            };
            if self.extents.len() > 100_000 {
                self.extents.clear();
            }
            self.extents.insert(key, (sz.cx, sz.cy));
            (sz.cx, sz.cy)
        }

        #[allow(clippy::too_many_arguments)]
        pub fn draw(&mut self, pix: &mut Pixmap, clip: ClipPx, f: Font, scale: f32, x: i32, y: i32, c: Color, s: &str, vertical: bool) {
            let (tw, th) = self.extent(f, scale, s);
            // Glyphs may overhang their cell (italics, 'j', ClearType fringes).
            let pad = (f32::from(f.size) * scale * 0.35).ceil() as i32 + 2;
            let (rx0, ry0, rx1, ry1) =
                if vertical { (x - pad, y - tw - pad, x + th + pad, y + pad) } else { (x - pad, y - pad, x + tw + pad, y + th + pad) };
            let (pw, ph) = (pix.width() as i32, pix.height() as i32);
            let (x0, y0) = (rx0.max(clip.0).max(0), ry0.max(clip.1).max(0));
            let (x1, y1) = (rx1.min(clip.2).min(pw), ry1.min(clip.3).min(ph));
            if x0 >= x1 || y0 >= y1 {
                return;
            }
            let (w, h) = (x1 - x0, y1 - y0);
            let data = pix.data_mut();
            let pstride = pw as usize * 4;
            let row_bytes = w as usize * 4;
            // The pixels under the region, then a lookup of the same string drawn over the same pixels.
            let mut bg = std::mem::take(&mut self.bg);
            bg.clear();
            for row in 0..h as usize {
                bg.extend_from_slice(&data[(y0 as usize + row) * pstride + x0 as usize * 4..][..row_bytes]);
            }
            let at = (x - x0, y - y0, w, h);
            let mut hs = Fx::default();
            f.hash(&mut hs);
            hs.write_u32(scale.to_bits());
            hs.write_u8(u8::from(vertical));
            hs.write_u32(u32::from_le_bytes([c.r, c.g, c.b, c.a]));
            for v in [at.0, at.1, at.2, at.3] {
                hs.write_i32(v);
            }
            hs.write(s.as_bytes());
            hs.write(&bg);
            let key = hs.finish();
            if let Some(d) = self.drawn.get(key)
                && d.at == at
                && d.f == f
                && d.scale == scale.to_bits()
                && d.vertical == vertical
                && d.c == c
                && *d.s == *s
                && d.bg == bg
            {
                for row in 0..h as usize {
                    data[(y0 as usize + row) * pstride + x0 as usize * 4..][..row_bytes].copy_from_slice(&d.out[row * row_bytes..][..row_bytes]);
                }
                self.bg = bg;
                return;
            }
            if self.ensure(w, h).is_err() {
                self.bg = bg;
                return;
            }
            let stride = self.cap.0 as usize * 4;
            // SAFETY: the DIB holds cap.0 × cap.1 BGRA pixels and w ≤ cap.0, h ≤ cap.1.
            let dib = unsafe { std::slice::from_raw_parts_mut(self.bits, stride * self.cap.1 as usize) };
            for row in 0..h as usize {
                let src = &data[(y0 as usize + row) * pstride + x0 as usize * 4..][..w as usize * 4];
                let dst = &mut dib[row * stride..][..w as usize * 4];
                if self.grayscale {
                    dst.fill(0);
                    continue;
                }
                for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 0;
                }
            }
<<<<<<< HEAD
            // SAFETY: valid dc.
            unsafe { SetTextColor(self.dc, u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16)) };
            match self.runs(f.face, s) {
                None => {
                    let font = self.font(f, scale, vertical);
                    let ws: Vec<u16> = s.encode_utf16().collect();
                    // SAFETY: valid dc/font; the string buffer outlives the call.
                    unsafe {
                        SelectObject(self.dc, font);
                        ExtTextOutW(self.dc, x - x0, y - y0, 0, std::ptr::null(), ws.as_ptr(), ws.len() as u32, std::ptr::null());
                    }
                }
                // Each run in its face, on the requested face's baseline.
                Some(runs) => {
                    let asc = self.metrics(f, scale).1;
                    let mut pen = 0;
                    // SAFETY: valid dc.
                    unsafe { SetTextAlign(self.dc, TA_BASELINE | TA_LEFT) };
                    for (fb, r) in runs {
                        let run = &s[r];
                        let advance = self.width_in(fb, f, scale, run);
                        let font = self.font_in(fb, f, scale, vertical);
                        let ws: Vec<u16> = run.encode_utf16().collect();
                        let (ox, oy) = if vertical { (x - x0 + asc, y - y0 - pen) } else { (x - x0 + pen, y - y0 + asc) };
                        // SAFETY: valid dc/font; the string buffer outlives the call.
                        unsafe {
                            SelectObject(self.dc, font);
                            ExtTextOutW(self.dc, ox, oy, 0, std::ptr::null(), ws.as_ptr(), ws.len() as u32, std::ptr::null());
                        }
                        pen += advance;
                    }
                    // SAFETY: valid dc.
                    unsafe { SetTextAlign(self.dc, TA_TOP | TA_LEFT) };
                }
||||||| 1e1823b5
            let font = self.font(f, scale, vertical);
            let ws: Vec<u16> = s.encode_utf16().collect();
            // SAFETY: valid dc/font; the string buffer outlives the call.
            unsafe {
                SelectObject(self.dc, font);
                SetTextColor(self.dc, u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16));
                ExtTextOutW(self.dc, x - x0, y - y0, 0, std::ptr::null(), ws.as_ptr(), ws.len() as u32, std::ptr::null());
                GdiFlush();
=======
            let font = self.font(f, scale, vertical);
            let ws: Vec<u16> = s.encode_utf16().collect();
            // SAFETY: valid dc/font; the string buffer outlives the call.
            unsafe {
                SelectObject(self.dc, font);
                let ink = if self.grayscale { 0xffffff } else { u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16) };
                SetTextColor(self.dc, ink);
                ExtTextOutW(self.dc, x - x0, y - y0, 0, std::ptr::null(), ws.as_ptr(), ws.len() as u32, std::ptr::null());
                GdiFlush();
>>>>>>> ml-new
            }
            // SAFETY: plain flush.
            unsafe { GdiFlush() };
            let a = u32::from(c.a);
            for row in 0..h as usize {
                let dst = &mut data[(y0 as usize + row) * pstride + x0 as usize * 4..][..w as usize * 4];
                let src = &dib[row * stride..][..w as usize * 4];
                for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                    if self.grayscale {
                        // Collapse the hinted white-on-black glyph to one coverage value.
                        // GDI's grayscale font quality can drop antialiasing at small sizes.
                        let coverage = (u32::from(s[2]) + 2 * u32::from(s[1]) + u32::from(s[0]) + 2) / 4;
                        let opacity = (coverage * a + 127) / 255;
                        for (dst, ink) in d[..3].iter_mut().zip([c.r, c.g, c.b]) {
                            *dst = ((u32::from(ink) * opacity + u32::from(*dst) * (255 - opacity) + 127) / 255) as u8;
                        }
                    } else if a == 255 {
                        d[0] = s[2];
                        d[1] = s[1];
                        d[2] = s[0];
                    } else {
                        let mix = |n: u8, o: u8| ((u32::from(n) * a + u32::from(o) * (255 - a)) / 255) as u8;
                        d[0] = mix(s[2], d[0]);
                        d[1] = mix(s[1], d[1]);
                        d[2] = mix(s[0], d[2]);
                    }
                    d[3] = 255;
                }
            }
            let mut out = Vec::with_capacity(bg.len());
            for row in 0..h as usize {
                out.extend_from_slice(&data[(y0 as usize + row) * pstride + x0 as usize * 4..][..row_bytes]);
            }
            let bytes = bg.len() * 2 + s.len() + 96;
            let d = Drawn { s: s.into(), f, scale: scale.to_bits(), vertical, c, at, bg: bg.clone(), out };
            self.drawn.insert(key, d, bytes);
            self.bg = bg;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Pixels of `s` drawn white on black: how many differ from the background.
        fn inked(g: &mut Gdi, f: Font, s: &str) -> usize {
            let mut pix = Pixmap::new(400, 60).unwrap();
            pix.fill(tiny_skia::Color::BLACK);
            g.draw(&mut pix, (0, 0, 400, 60), f, 1.0, 4, 10, Color::rgb(0xffffff), s, false);
            pix.pixels().iter().filter(|p| p.red() > 40 || p.green() > 40 || p.blue() > 40).count()
        }

        #[test]
        fn latin_and_cyrillic_stay_in_the_ui_face_and_cjk_falls_back() {
            let Ok(mut g) = Gdi::new() else { return };
            assert!(g.runs(Face::Ui, "Pattern 1").is_none());
            assert!(g.runs(Face::Ui, "Червона Рута.mid").is_none(), "Cuprum has Cyrillic");
            let runs = g.runs(Face::Ui, "Червона 三角符文 ok").expect("CJK needs another face");
            assert_eq!(runs.len(), 3);
            assert_eq!(runs[0].0, 0);
            assert_ne!(runs[1].0, 0);
            assert_eq!(&"Червона 三角符文 ok"[runs[1].1.clone()], "三角符文", "spaces are the UI face's");
            assert_eq!(runs[2].0, 0);
            // A combining accent stays with its letter.
            assert!(g.runs(Face::Ui, "e\u{301}").is_none());
        }

        #[test]
        fn fallback_text_has_width_and_ink() {
            let Ok(mut g) = Gdi::new() else { return };
            let f = Font::new(16);
            let cjk = g.extent(f, 1.0, "三角符文第四章");
            assert!(cjk.0 > 7 * 8, "seven ideographs about an em each: {cjk:?}");
            assert_eq!(cjk.1, g.metrics(f, 1.0).0, "the cell stays the UI face's");
            // Distinct ideographs draw distinct shapes, unlike seven identical missing-glyph boxes.
            let (a, b) = (inked(&mut g, f, "三"), inked(&mut g, f, "符"));
            assert!(a > 0 && b > a, "{a} {b}");
            // Condensed requests condense the fallback face too.
            assert!(g.extent(Font::condensed(16, 5), 1.0, "三角符文").0 < g.extent(f, 1.0, "三角符文").0);
            // Mixed strings measure as the sum of their runs.
            let mixed = g.extent(f, 1.0, "ab三角").0;
            assert_eq!(mixed, g.extent(f, 1.0, "ab").0 + g.extent(f, 1.0, "三角").0);
            // Vertical text and emoji draw without panicking.
            let mut pix = Pixmap::new(60, 200).unwrap();
            g.draw(&mut pix, (0, 0, 60, 200), f, 1.0, 2, 190, Color::rgb(0xffffff), "Рута 三角 🎵", true);
        }
    }

    impl Drop for Gdi {
        fn drop(&mut self) {
            // SAFETY: objects were created by this struct and are no longer selected when deleted.
            unsafe {
                if !self.old_bmp.is_null() {
                    SelectObject(self.dc, self.old_bmp);
                }
                for h in self.fonts.values() {
                    DeleteObject(*h);
                }
                let n = self.fonts.values().filter(|h| !h.is_null()).count();
                super::FONTS.fetch_sub(n, super::Ordering::Relaxed);
                if !self.dib.is_null() {
                    DeleteObject(self.dib);
                }
                DeleteDC(self.dc);
            }
        }
    }
}

/// Whether `c` stays in the face of the character before it: combining marks (accents written after their letter),
/// variation selectors and joiners, so a mark is drawn by the face that draws its letter.
#[cfg(windows)]
fn joins(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x200C | 0x200D
    )
}

// The outline engine also builds on Windows for its tests.
#[cfg(any(unix, test))]
#[path = "text_sw.rs"]
mod sw;

#[cfg(any(unix, test))]
#[path = "fallback.rs"]
mod fallback;

mod portable {
    use std::collections::HashMap;

    use super::{ClipPx, Face, Font, CUPRUM};
    use os_theme::Color;
    use tiny_skia::Pixmap;

    // Shared once, rather than reparsed for every theme/font instance. SIL OFL 1.1;
    // the unmodified fonts and attribution are in fonts/NotoSymbols.
    fn symbols() -> &'static [fontdue::Font; 2] {
        static FONTS: std::sync::OnceLock<[fontdue::Font; 2]> = std::sync::OnceLock::new();
        FONTS.get_or_init(|| [
            fontdue::Font::from_bytes(include_bytes!("../fonts/NotoSymbols/NotoSansSymbols.ttf") as &[u8], fontdue::FontSettings::default()).expect("bundled symbol font"),
            fontdue::Font::from_bytes(include_bytes!("../fonts/NotoSymbols/NotoSansSymbols2-Regular.ttf") as &[u8], fontdue::FontSettings::default()).expect("bundled symbol font"),
        ])
    }

    fn fallback_font(ch: char) -> Option<&'static fontdue::Font> {
        if let Some(font) = symbols().iter().find(|font| font.lookup_glyph_index(ch) != 0) {
            return Some(font);
        }
        // Keep the larger CJK face lazy so ordinary labels and symbols do not load it.
        if !matches!(ch, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{9fff}' |
            '\u{a960}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' |
            '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3134f}') {
            return None;
        }
        static CJK: std::sync::OnceLock<fontdue::Font> = std::sync::OnceLock::new();
        let font = CJK.get_or_init(|| fontdue::Font::from_bytes(
            include_bytes!("../fonts/NotoCJK/NotoSansCJKjp-Regular.otf") as &[u8],
            fontdue::FontSettings::default()).expect("bundled CJK font"));
        (font.lookup_glyph_index(ch) != 0).then_some(font)
    }

    /// Vertical metrics in em: (ascent, descent) as GDI takes them (the OS/2 table's win ascent / descent).
    type Vm = (f32, f32);

    /// The light face is Segoe UI Light on Windows; here Cuprum stands in for it, on Segoe UI's baseline (win ascent
    /// 2210, descent 514 of 2048 units) so the layouts measured against it line up.
    const SEGOE_UI: Vm = (2210.0 / 2048.0, 514.0 / 2048.0);

    /// Synthetic italic slant (horizontal shift per pixel of height), about GDI's 12 degrees.
    const SLANT: f32 = 0.21;

    /// A rasterized glyph: coverage rows, its box relative to the pen on the baseline, and the advance.
    struct Glyph {
        cov: Vec<u8>,
        w: usize,
        h: usize,
        xmin: i32,
        ymin: i32,
        advance: f32,
    }

    pub struct Fd {
        font: fontdue::Font,
        /// Cuprum's win ascent / descent (em).
        ui: Vm,
        /// Cuprum's average character width (em), the reference for `Font::width`.
        avg: f32,
        cache: HashMap<(char, u32, u32, bool, bool), Glyph>,
    }

    /// (win ascent, win descent, average char width) in em from a TrueType font's OS/2 table.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(super) fn os2(data: &[u8]) -> Option<(f32, f32, f32)> {
        let u16_at = |o: usize| data.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
        let u32_at = |o: usize| data.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
        let table = |tag: &[u8; 4]| {
            (0..usize::from(u16_at(4)?)).map(|i| 12 + 16 * i).find(|&r| data.get(r..r + 4) == Some(tag)).and_then(|r| u32_at(r + 8)).map(|o| o as usize)
        };
        let upem = f32::from(u16_at(table(b"head")? + 18)?);
        let o = table(b"OS/2")?;
        let em = |v: u16| f32::from(v) / upem;
        Some((em(u16_at(o + 74)?), em(u16_at(o + 76)?), em(u16_at(o + 2)?)))
    }

    impl Drop for Fd {
        fn drop(&mut self) {
            super::FONTS.fetch_sub(1, super::Ordering::Relaxed);
        }
    }

    impl Fd {
        #[cfg(any(windows, test))]
        pub fn needs_fallback(&self, text: &str) -> bool {
            text.chars().any(|c| !c.is_ascii() && self.font.lookup_glyph_index(c) == 0
                && fallback_font(c).is_some())
        }
        pub fn new() -> Result<Fd, String> {
            Self::from_bytes(CUPRUM)
        }

        pub fn from_bytes(bytes: &[u8]) -> Result<Fd, String> {
            let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).map_err(|e| e.to_string())?;
            let (asc, desc, avg) = os2(bytes).ok_or("The font has no OS/2 metrics")?;
            if ![asc, desc, avg].into_iter().all(|v| v.is_finite() && (0.0..=3.0).contains(&v)) {
                return Err("The font has unusable UI metrics".into());
            }
            super::FONTS.fetch_add(1, super::Ordering::Relaxed);
            Ok(Fd { font, ui: (asc, desc), avg, cache: HashMap::new() })
        }

        /// The em height in device pixels (GDI rounds the requested height).
        fn px(f: Font, scale: f32) -> f32 {
            (f32::from(f.size) * scale).round().max(1.0)
        }

        fn vm(&self, f: Font) -> Vm {
            match f.face {
                Face::Ui => self.ui,
                Face::Light | Face::Vintage => SEGOE_UI,
            }
        }

        /// Horizontal squeeze for a requested average character width (GDI's `lfWidth`).
        fn squeeze(&self, f: Font, scale: f32) -> f32 {
            if f.width == 0 {
                return 1.0;
            }
            let want = (f32::from(f.width) * scale).round().max(1.0);
            (want / (self.avg * Self::px(f, scale))).clamp(0.3, 2.0)
        }

        /// Synthetic bold: glyphs widen by this many pixels (and advance as much further).
        fn embolden(px: f32) -> usize {
            (px / 24.0).round().max(1.0) as usize
        }

        fn glyph(&mut self, c: char, f: Font, scale: f32) -> &Glyph {
            let (px, k) = (Self::px(f, scale), self.squeeze(f, scale));
            let key = (c, px.to_bits(), k.to_bits(), f.bold, f.italic);
            let font = if self.font.lookup_glyph_index(c) != 0 || c.is_ascii() { &self.font }
                else { fallback_font(c).unwrap_or(&self.font) };
            self.cache.entry(key).or_insert_with(|| {
                let (m, cov) = font.rasterize(c, px);
                // Condense.
                let (mut w, h) = (m.width, m.height);
                let mut cov = cov;
                let mut xmin = m.xmin;
                if (k - 1.0).abs() > 1e-3 && w > 0 {
                    let nw = ((w as f32 * k).round() as usize).max(1);
                    let mut out = vec![0u8; nw * h];
                    for y in 0..h {
                        for x in 0..nw {
                            let sx = (((x as f32 + 0.5) / k) as usize).min(w - 1);
                            out[y * nw + x] = cov[y * w + sx];
                        }
                    }
                    xmin = (xmin as f32 * k).round() as i32;
                    (cov, w) = (out, nw);
                }
                let mut advance = m.advance_width * k;
                // Bold: each pixel spreads `b` to the right.
                if f.bold && w > 0 {
                    let b = Self::embolden(px);
                    let nw = w + b;
                    let mut out = vec![0u8; nw * h];
                    for y in 0..h {
                        for x in 0..nw {
                            let lo = x.saturating_sub(b);
                            out[y * nw + x] = (lo..=x.min(w - 1)).map(|sx| cov[y * w + sx]).max().unwrap_or(0);
                        }
                    }
                    (cov, w) = (out, nw);
                    advance += b as f32;
                }
                // Italic: rows above the baseline shift right in proportion to their height.
                if f.italic && w > 0 {
                    let top = m.ymin + h as i32;
                    let shift = |y: usize| ((top - y as i32) as f32 * SLANT).round().max(0.0) as usize;
                    let extra = shift(0).max(shift(h.saturating_sub(1)));
                    let nw = w + extra;
                    let mut out = vec![0u8; nw * h];
                    for y in 0..h {
                        let s = shift(y);
                        out[y * nw + s..y * nw + s + w].copy_from_slice(&cov[y * w..(y + 1) * w]);
                    }
                    (cov, w) = (out, nw);
                }
                Glyph { cov, w, h, xmin, ymin: m.ymin, advance }
            })
        }

        pub fn metrics(&mut self, f: Font, scale: f32) -> (i32, i32) {
            let px = Self::px(f, scale);
            let (a, d) = self.vm(f);
            let (asc, desc) = ((a * px).round() as i32, (d * px).round() as i32);
            (asc + desc, asc)
        }

        pub fn extent(&mut self, f: Font, scale: f32, s: &str) -> (i32, i32) {
            let w: f32 = s.chars().map(|c| self.glyph(c, f, scale).advance).sum();
            (w.round() as i32, self.metrics(f, scale).0)
        }

        #[allow(clippy::too_many_arguments)]
        pub fn draw(&mut self, pix: &mut Pixmap, clip: ClipPx, f: Font, scale: f32, x: i32, y: i32, c: Color, s: &str, vertical: bool) {
            let asc = self.metrics(f, scale).1;
            let pw = pix.width() as i32;
            let mut pen = 0.0f32;
            for ch in s.chars() {
                let g = self.glyph(ch, f, scale);
                // Glyph box relative to the cell's top-left (whole pixels).
                let gx0 = pen.round() as i32 + g.xmin;
                let gy0 = asc - g.ymin - g.h as i32;
                let data = pix.data_mut();
                for j in 0..g.h {
                    for i in 0..g.w {
                        let a = u32::from(g.cov[j * g.w + i]) * u32::from(c.a) / 255;
                        if a == 0 {
                            continue;
                        }
                        let (lx, ly) = (gx0 + i as i32, gy0 + j as i32);
                        let (dx, dy) = if vertical { (x + ly, y - lx) } else { (x + lx, y + ly) };
                        if dx < clip.0 || dy < clip.1 || dx >= clip.2 || dy >= clip.3 {
                            continue;
                        }
                        let kk = ((dy * pw + dx) * 4) as usize;
                        for (n, v) in [c.r, c.g, c.b].into_iter().enumerate() {
                            let d = u32::from(data[kk + n]);
                            data[kk + n] = ((u32::from(v) * a + d * (255 - a)) / 255) as u8;
                        }
                    }
                }
                pen += g.advance;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn studio_bold_uses_the_bundled_face_for_metrics_and_pixels() {
            let mut engine = super::super::TextEngine::new().unwrap();
            engine.set_theme_font(2, None);
            let mut real = Fd::from_bytes(include_bytes!("../fonts/Barlow/BarlowSemiCondensed-SemiBold.ttf")).unwrap();
            let mut synthetic = Fd::from_bytes(include_bytes!("../fonts/Barlow/BarlowSemiCondensed-Regular.ttf")).unwrap();
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let font = Font::new(13);
                let text = "SONG WAV FLAC MP3";
                assert_eq!(engine.extent(font.bold(), scale, text), real.extent(font, scale, text));
                assert_eq!(engine.metrics(font.bold(), scale), real.metrics(font, scale));
                let mut actual = Pixmap::new(320, 48).unwrap();
                let mut expected = actual.clone();
                let mut dilated = actual.clone();
                engine.draw(&mut actual, (0,0,320,48), font.bold(), scale, 2, 2, Color::rgb(0xffffff), text, false);
                real.draw(&mut expected, (0,0,320,48), font, scale, 2, 2, Color::rgb(0xffffff), text, false);
                synthetic.draw(&mut dilated, (0,0,320,48), font.bold(), scale, 2, 2, Color::rgb(0xffffff), text, false);
                assert_eq!(actual.data(), expected.data());
                assert_ne!(actual.data(), dilated.data());
            }
            engine.set_theme_font(3, None);
            assert!(engine.theme_bold.is_none(), "switching families drops the old face");
        }

        #[test]
        fn cell_and_baseline_follow_the_win_metrics() {
            let mut fd = Fd::new().unwrap();
            // Cuprum: win ascent 910, descent 210 of 1000 units.
            assert_eq!(fd.metrics(Font::new(20), 1.0), (22, 18));
            assert_eq!(fd.metrics(Font::new(20), 1.5), (33, 27));
            // The light face sits on Segoe UI's baseline.
            assert_eq!(fd.metrics(Font::light(32, 13), 1.0).1, 35);
        }

        #[test]
        fn missing_ui_symbols_have_cached_fallback_glyphs() {
            let mut fd=Fd::from_bytes(include_bytes!("../fonts/Barlow/BarlowSemiCondensed-Regular.ttf")).unwrap();
            for ch in "↑↓←→★☆✓✕♭♯⚙▶▸".chars() {
                assert!(fd.font.lookup_glyph_index(ch)!=0 || symbols().iter().any(|f|f.lookup_glyph_index(ch)!=0),"{ch} must not render .notdef");
                for scale in [1.,1.25,1.5,2.] {
                    let g=fd.glyph(ch,Font::new(14),scale);
                    assert!(g.w>0 && g.h>0 && g.cov.iter().any(|&v|v>0));
                }
            }
            assert!(!fd.needs_fallback("File?"));
        }

        #[test]
        fn cjk_filenames_have_distinct_cached_glyphs_in_bundled_ui_fonts() {
            for bytes in [CUPRUM, super::super::INTER,
                include_bytes!("../fonts/Barlow/BarlowSemiCondensed-Regular.ttf") as &[u8]] {
                let mut fd = Fd::from_bytes(bytes).unwrap();
                let mut shapes = std::collections::HashSet::new();
                for ch in "日本語あア漢한".chars() {
                    assert!(fd.font.lookup_glyph_index(ch) != 0
                        || fallback_font(ch).is_some(),
                        "{ch} must have a real glyph");
                    for scale in [1., 1.25, 1.5, 2.] {
                        let glyph = fd.glyph(ch, Font::new(16), scale);
                        assert!(glyph.w > 0 && glyph.h > 0 && glyph.cov.iter().any(|&v| v > 0));
                        if scale == 1. { shapes.insert(glyph.cov.clone()); }
                    }
                }
                assert_eq!(shapes.len(), 7, "names must not collapse to repeated missing-glyph boxes");
                assert!(fd.needs_fallback("日本語のドラム.wav"));
            }
        }

        #[test]
        fn bold_italic_and_condensed_widths() {
            let mut fd = Fd::new().unwrap();
            let f = Font::new(20);
            let plain = fd.extent(f, 1.0, "Pattern").0;
            assert!(fd.extent(f.bold(), 1.0, "Pattern").0 > plain);
            assert_eq!(fd.extent(f.italic(), 1.0, "Pattern").0, plain, "italic keeps the advances");
            assert!(fd.extent(Font::condensed(20, 6), 1.0, "Pattern").0 < plain);
            // Drawing stays inside the pixmap whatever the style.
            let mut pix = Pixmap::new(64, 32).unwrap();
            for f in [f, f.bold(), f.italic(), f.bold().italic()] {
                fd.draw(&mut pix, (0, 0, 64, 32), f, 1.0, 60, 20, Color::rgb(0xffffff), "Wg", false);
                fd.draw(&mut pix, (0, 0, 64, 32), f, 1.0, 2, 30, Color::rgb(0xffffff), "Wg", true);
            }
        }
    }
}
