// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::time_view::SIZE;
use lemon_small_fx::view::Target as HostTarget;
use os_ui::{Color, Font};

const BACK: Color = Color::rgb(0x151923);
const PANEL: Color = Color::rgb(0x1d2431);
const WELL: Color = Color::rgb(0x101721);
const EDGE: Color = Color::rgb(0x344256);
const TEXT: Color = Color::rgb(0xe9f1f9);
const DIM: Color = Color::rgb(0xa6b5c8);
const TEAL: Color = Color::rgb(0x64dec5);
const PINK: Color = Color::rgb(0xf6aa96);
const GOLD: Color = Color::rgb(0xf4cb74);
const BLUE: Color = Color::rgb(0x98bcff);
const ACTION_COLORS: [Color; 4] = [TEAL, BLUE, PINK, GOLD];
const BAND_COLORS: [Color; 3] = [GOLD, TEAL, BLUE];
const FONT: Font = Font::new(11);
const LABEL: Font = Font::new(11).bold();
const SUBTITLE: Font = Font::new(12).bold();

pub(crate) const OPEN: Rect = Rect::new(192., 39., 106., 22.);
pub(crate) const CLASSIC: Rect = Rect::new(704., 49., 115., 26.);
pub(super) const MIX: Rect = Rect::new(600., 11., 102., 29.);
const OUTPUT: Rect = Rect::new(708., 11., 111., 29.);
pub(super) const LENGTH: Rect = Rect::new(161., 329., 458., 10.);
pub(super) const CHAOS_SCOPE: Rect = Rect::new(642., 49., 54., 26.);
const PLAY: Rect = Rect::new(16., 389., 132., 28.);

pub(crate) fn background(c: &mut Canvas) {
    c.fill_rect(Rect::new(0., 0., SIZE.0 as f32, SIZE.1 as f32), BACK);
}
pub(crate) fn open(c: &mut Canvas, view: &ViewState) {
    let mut draw = Draw {
        c,
        pointer: view.mouse,
        regions: Vec::new(),
    };
    draw.button(OPEN, "Open Rhythm", false, Command::Page(Page::Pattern));
}

pub(super) fn render(
    c: &mut Canvas,
    model: &dyn Model,
    state: &ViewState,
    local: &mut Local,
    mut patch: Patch,
    phase: usize,
    meters: [f32; BANDS],
    wave: Option<&[f32; SCOPE_POINTS]>,
) -> Vec<Hit> {
    let mut ui = Draw {
        c,
        pointer: state.mouse,
        regions: Vec::with_capacity(80),
    };
    background(ui.c);
    ui.c.text(Font::new(23).bold(), 17., 12., TEXT, "ML Time Shaper");
    let playing = (model.plain("rhythm_lane").round() as usize).min(LANES - 1);
    let mut hits = vec![
        parameter(ui.c, model, MIX, "mix", "Mix"),
        parameter(ui.c, model, OUTPUT, "output", "Output"),
    ];
    for (i, (page, name)) in [
        (Page::Pattern, "Pattern"),
        (Page::Modulation, "Modulation"),
        (Page::Effects, "Effects"),
    ]
    .into_iter()
    .enumerate()
    {
        ui.button(
            Rect::new(16. + i as f32 * 104., 49., 97., 26.),
            name,
            local.page == page,
            Command::Page(page),
        );
    }
    ui.button(
        Rect::new(339., 49., 50., 26.),
        "Undo",
        !local.history.is_empty(),
        Command::Undo,
    );
    ui.button(
        Rect::new(395., 49., 50., 26.),
        "Redo",
        !local.redo.is_empty(),
        Command::Redo,
    );
    ui.button(
        Rect::new(455., 49., 67., 26.),
        "Randomize",
        false,
        Command::Vary(false),
    );
    ui.field(
        local,
        &mut patch,
        Rect::new(530., 49., 106., 26.),
        "Chaos",
        Field::Chaos,
    );
    ui.button(
        CHAOS_SCOPE,
        "Scope",
        patch.chaos_amount > 0,
        Command::ChaosMenu,
    );
    ui.button(
        CLASSIC,
        "Classic editor",
        false,
        Command::Page(Page::Pattern),
    );
    ui.c.line(16., 85., 820., 85., 1., EDGE);
    match local.page {
        Page::Pattern => {
            pattern(&mut ui, local, &mut patch, phase, playing, meters, wave);
            if !patch.multiband {
                hits.push(Hit {
                    r: PLAY,
                    t: HostTarget::Choice("rhythm_lane".into(), local.lane as i32),
                });
            }
        }
        Page::Modulation => modulation(&mut ui, local, &mut patch),
        Page::Effects => effects(&mut ui, local, &mut patch),
    }
    if let Some((Drag::Route { lane, x, y }, _)) = local.drag {
        let start = lane_rect(lane);
        ui.c.line(start.right() - 13., start.cy(), x, y, 1.5, TEAL);
        ui.c.fill_circle(x, y, 4., TEAL);
    }
    if let Some(menu) = local.menu {
        ui.menu(local, &mut patch, menu);
    }
    local.regions = ui.regions;
    hits
}

fn parameter(c: &mut Canvas, model: &dyn Model, rect: Rect, id: &str, label: &str) -> Hit {
    c.fill_rrect(rect, 4., PANEL);
    c.text(LABEL, rect.x + 7., rect.y + 6., DIM, label);
    c.text_right(FONT, rect.right() - 7., rect.y + 6., TEXT, &model.text(id));
    c.fill_rect(
        Rect::new(
            rect.x + 6.,
            rect.bottom() - 5.,
            (rect.w - 12.) * model.norm(id).clamp(0., 1.),
            2.,
        ),
        TEAL,
    );
    Hit {
        r: rect,
        t: HostTarget::Knob(id.into()),
    }
}

struct Draw<'a> {
    c: &'a mut Canvas,
    pointer: Option<(f32, f32)>,
    regions: Vec<Region>,
}
impl Draw<'_> {
    fn label(&mut self, x: f32, y: f32, text: &str) {
        self.c.text(SUBTITLE, x, y, TEXT, text);
    }
    fn hover(&self, r: Rect) -> bool {
        self.pointer.is_some_and(|(x, y)| r.contains(x, y))
    }
    fn button(&mut self, r: Rect, label: &str, on: bool, action: Command) {
        let fill = if on {
            Color::rgb(0x1e443e)
        } else if self.hover(r) {
            EDGE
        } else {
            PANEL
        };
        self.c.fill_rrect(r, 4., fill);
        self.c
            .stroke_rrect(r, 4., 1., if on { TEAL.with_alpha(150) } else { EDGE });
        self.c
            .text_center(LABEL, r, if on { TEAL } else { TEXT }, label);
        self.regions.push(Region(r, action));
    }
    fn field(&mut self, local: &Local, patch: &mut Patch, r: Rect, label: &str, field: Field) {
        let value = field.bind(patch, local);
        let (low, high) = value.bounds();
        let choice = value.options().is_some();
        self.c.fill_rrect(
            r,
            4.,
            if self.hover(r) {
                Color::rgb(0x273647)
            } else {
                WELL
            },
        );
        self.c.stroke_rrect(r, 4., 1., EDGE);
        self.c.text(FONT, r.x + 7., r.y + 6., DIM, label);
        self.c.text_right(
            LABEL,
            r.right() - if choice { 17. } else { 7. },
            r.y + 6.,
            TEXT,
            &value.label(),
        );
        if choice {
            self.c.line(
                r.right() - 12.,
                r.cy() - 2.,
                r.right() - 9.,
                r.cy() + 1.,
                1.,
                TEAL,
            );
            self.c.line(
                r.right() - 9.,
                r.cy() + 1.,
                r.right() - 6.,
                r.cy() - 2.,
                1.,
                TEAL,
            );
        } else {
            let unit = (value.get() - low) as f32 / (high - low).max(1) as f32;
            self.c.fill_rect(
                Rect::new(r.x + 6., r.bottom() - 4., (r.w - 12.) * unit, 1.5),
                TEAL.with_alpha(165),
            );
        }
        if let Some(target) = field.modulation() {
            let amount = local.mod_preview[target as usize].clamp(-1., 1.);
            if amount.abs() >= 0.005 {
                let origin = r.cx();
                self.c.line(
                    origin,
                    r.bottom() - 3.,
                    origin + amount * (r.w - 14.) * 0.5,
                    r.bottom() - 3.,
                    2.,
                    GOLD,
                );
            }
        }
        self.regions.push(Region(r, Command::Field(field)));
    }
    fn menu(&mut self, local: &Local, patch: &mut Patch, menu: Menu) {
        let (anchor, labels, field, selected) = match menu {
            Menu::Field(field, r) => {
                let v = field.bind(patch, local);
                (
                    r,
                    v.options().unwrap_or(&[]),
                    Some(field),
                    Some(v.get() as usize),
                )
            }
            Menu::Preset(r) => (r, &PRESET_NAMES[..], None, None),
            Menu::Chaos(r) => (r, CHAOS_SCOPES, None, None),
            Menu::Export(r) => (
                r,
                if local.capture_ready {
                    &[
                        "Save MIDI + CC1",
                        "Save CC1 only",
                        "Save captured WAV",
                        "Render imported WAV",
                    ][..]
                } else {
                    &["Save MIDI + CC1", "Save CC1 only", "Render imported WAV"][..]
                },
                None,
                None,
            ),
        };
        let rows = labels.len().clamp(1, 12);
        let cols = labels.len().div_ceil(rows).max(1);
        let height = 14. + rows as f32 * 23.;
        let r = Rect::new(
            anchor.x.min(818. - 171. * cols as f32),
            (anchor.bottom() + 4.).min(499. - height),
            171. * cols as f32,
            height,
        );
        self.c.fill_rrect(
            Rect::new(r.x + 3., r.y + 4., r.w, r.h),
            6.,
            Color::rgb(0x080c12),
        );
        self.c.fill_rrect(r, 5., Color::rgb(0x202c3c));
        self.c.stroke_rrect(r, 5., 1., EDGE);
        for (index, label) in labels.iter().enumerate() {
            let item = Rect::new(
                r.x + 6. + (index / rows) as f32 * 171.,
                r.y + 7. + (index % rows) as f32 * 23.,
                159.,
                22.,
            );
            let is_chaos = matches!(menu, Menu::Chaos(_));
            let enabled = is_chaos && patch.chaos_scope & (1 << index) != 0;
            if self.hover(item) || selected == Some(index) || enabled {
                self.c.fill_rrect(item, 3., EDGE);
            }
            self.c.text(LABEL, item.x + 9., item.y + 4., TEXT, label);
            self.regions.push(Region(
                item,
                if is_chaos {
                    Command::ChaosScope(index)
                } else if matches!(menu, Menu::Export(_)) {
                    match index {
                        0 => Command::Midi(true),
                        1 => Command::Midi(false),
                        2 if local.capture_ready => Command::CaptureWave,
                        _ => Command::Bounce,
                    }
                } else {
                    field.map_or(Command::Preset(index), |field| {
                        Command::Pick(field, index as i32)
                    })
                },
            ));
        }
    }
}

pub(super) fn lane_rect(i: usize) -> Rect {
    Rect::new(16., 120. + i as f32 * 32.7, 132., 29.)
}
pub(super) fn step_rect(i: usize) -> Rect {
    Rect::new(
        161. + (i % 8) as f32 * 57.5,
        146. + (i / 8) as f32 * 78.,
        53.5,
        73.,
    )
}

fn plot(c: &mut Canvas, rect: Rect, color: Color, value: impl Fn(f32) -> f32) {
    let points: [(f32, f32); 27] = std::array::from_fn(|index| {
        let phase = index as f32 / 26.;
        (
            rect.x + phase * rect.w,
            rect.bottom() - value(phase).clamp(0., 1.) * rect.h,
        )
    });
    c.polyline(&points, 1.6, color);
}

fn pattern(
    ui: &mut Draw,
    local: &Local,
    patch: &mut Patch,
    phase: usize,
    playing: usize,
    meters: [f32; BANDS],
    scope: Option<&[f32; SCOPE_POINTS]>,
) {
    let lane = patch.lanes[local.lane];
    let step = lane.steps[local.step];
    ui.label(18., 96., "Rhythm lanes");
    for index in 0..LANES {
        let r = lane_rect(index);
        let on = local.lane == index;
        ui.c.fill_rrect(
            r,
            4.,
            if on {
                Color::rgb(0x243d44)
            } else if ui.hover(r) {
                EDGE
            } else {
                PANEL
            },
        );
        ui.c.text(
            LABEL,
            r.x + 9.,
            r.y + 7.,
            if on { TEAL } else { TEXT },
            &format!("Lane {}", index + 1),
        );
        let bars = &patch.lanes[index].steps;
        for (i, step) in bars[..8].iter().enumerate() {
            let h = 2. + 12. * step.envelope(0.65);
            ui.c.fill_rect(
                Rect::new(r.x + 52. + i as f32 * 6.1, r.cy() - h * 0.5, 3., h),
                TEAL.with_alpha(130),
            );
        }
        if !patch.multiband && playing == index {
            ui.c.fill_circle(r.x + 4., r.cy(), 2., TEAL);
        }
        let (x, y) = (r.right() - 13., r.cy());
        ui.c.line(x - 4., y + 4., x + 4., y - 4., 1.1, DIM);
        ui.c.line(x - 1., y - 4., x + 4., y - 4., 1.1, DIM);
        ui.c.line(x + 4., y - 4., x + 4., y + 1., 1.1, DIM);
        ui.regions.push(Region(r, Command::Lane(index)));
        ui.regions.push(Region(
            Rect::new(r.right() - 23., r.y, 23., r.h),
            Command::RouteHandle(index),
        ));
    }
    if patch.multiband {
        ui.c.text(FONT, 18., 398., DIM, "Assign lanes per band");
    } else {
        let active = local.lane == playing;
        ui.c.fill_rrect(PLAY, 4., if active { Color::rgb(0x1e443e) } else { PANEL });
        ui.c.stroke_rrect(PLAY, 4., 1., if active { TEAL } else { EDGE });
        ui.c.text_center(
            LABEL,
            PLAY,
            if active { TEAL } else { TEXT },
            if active {
                "Playing selected lane"
            } else {
                "Play selected lane"
            },
        );
    }
    ui.button(Rect::new(16., 424., 63., 25.), "Copy", false, Command::Copy);
    ui.button(
        Rect::new(84., 424., 64., 25.),
        "Paste",
        false,
        Command::Paste,
    );

    ui.label(162., 96., &format!("Lane {} pattern", local.lane + 1));
    if os_plugkit::visibility::time_shaper_library() {
        ui.button(
            Rect::new(530., 94., 89., 23.),
            "Presets",
            false,
            Command::PresetMenu,
        );
    }
    let wave = Rect::new(161., 119., 458., 22.);
    ui.c.fill_rrect(wave, 4., WELL);
    let peaks = scope.and_then(|peaks| {
        local
            .imported
            .as_ref()
            .map(|sample| &sample.waveform)
            .or_else(|| peaks.iter().any(|peak| *peak > 0.001).then_some(peaks))
    });
    if let Some(peaks) = peaks {
        for (i, peak) in peaks.iter().enumerate() {
            let x = wave.x + 3. + i as f32 * (wave.w - 7.) / (files::POINTS - 1) as f32;
            let h = 8. * peak.clamp(0., 1.);
            ui.c.line(
                x,
                wave.cy() - h,
                x,
                wave.cy() + h,
                1.3,
                TEAL.with_alpha(150),
            );
        }
    } else {
        ui.c.text(
            FONT,
            wave.x + 7.,
            wave.y + 4.,
            DIM,
            "Import an audio loop to extract its rhythm",
        );
    }

    for (i, item) in lane.steps.iter().enumerate() {
        let r = step_rect(i);
        let tint = ACTION_COLORS[item.action as usize];
        let audible = item.on && i < usize::from(lane.length);
        let color = if audible { tint } else { DIM.with_alpha(130) };
        ui.c.fill_rrect(
            r,
            5.,
            if i == local.step {
                Color::rgb(0x253343)
            } else {
                WELL
            },
        );
        let border = if i == phase {
            TEXT
        } else if i == local.step {
            tint
        } else {
            EDGE
        };
        ui.c.stroke_rrect(r, 5., if i == phase { 2. } else { 1. }, border);
        ui.c.text(LABEL, r.x + 5., r.y + 5., color, &format!("{:02}", i + 1));
        let dot = Rect::new(r.right() - 20., r.y + 3., 17., 18.);
        ui.c.stroke_rrect(Rect::new(dot.x + 4., dot.y + 3., 10., 10.), 2., 1., color);
        if item.on {
            ui.c.fill_rrect(Rect::new(dot.x + 6., dot.y + 5., 6., 6.), 1., color);
        }
        let graph = Rect::new(r.x + 6., r.y + 25., r.w - 12., 28.);
        ui.c.line(
            graph.x,
            graph.bottom(),
            graph.right(),
            graph.bottom(),
            1.,
            EDGE,
        );
        plot(ui.c, graph, color, |x| {
            item.envelope((x.min(0.99999) * f32::from(item.ratchets)).fract())
        });
        let footer = if item.ratchets == 1 {
            item.action.name().into()
        } else {
            format!("{} ×{}", item.action.name(), item.ratchets)
        };
        ui.c.text_center(
            Font::new(10),
            Rect::new(r.x, r.bottom() - 17., r.w, 14.),
            color,
            &footer,
        );
        ui.regions.push(Region(r, Command::Step(i)));
        ui.regions.push(Region(dot, Command::Toggle(i)));
        ui.regions.push(Region(
            Rect::new(r.x + 2., r.bottom() - 19., r.w - 4., 17.),
            Command::Repeat(i),
        ));
        if let Some((
            Drag::Step {
                mode: StepGesture::Copy,
                hover,
                index,
                ..
            },
            _,
        )) = local.drag
            && hover == i
            && hover != index
        {
            ui.c.stroke_rrect(r, 5., 2., GOLD);
        }
        if item.offset != 0 {
            let center = r.cx() + f32::from(item.offset) * 0.4;
            ui.c.fill_circle(center, graph.y - 3., 1.8, color);
        }
    }
    for (i, (label, field)) in [
        ("Steps", Field::Length),
        ("Rate", Field::Rate),
        ("Feel", Field::Clock),
        ("Swing", Field::Swing),
    ]
    .into_iter()
    .enumerate()
    {
        ui.field(
            local,
            patch,
            Rect::new(161. + i as f32 * 115., 303., 113., 26.),
            label,
            field,
        );
    }
    ui.label(635., 96., &format!("Step {:02}", local.step + 1));
    ui.button(
        Rect::new(749., 93., 69., 24.),
        if step.on { "Enabled" } else { "Muted" },
        step.on,
        Command::Toggle(local.step),
    );
    for (i, (name, field)) in [
        ("Action", Field::Action),
        ("Shape", Field::Shape),
        ("Morph", Field::Morph),
        ("Level", Field::Level),
        ("Ratchets", Field::Ratchets),
        ("Timing", Field::Offset),
    ]
    .into_iter()
    .enumerate()
    {
        ui.field(
            local,
            patch,
            Rect::new(633., 122. + i as f32 * 34.4, 185., 29.),
            name,
            field,
        );
    }

    let wrap = LENGTH.x + LENGTH.w * f32::from(lane.length) / STEPS as f32;
    ui.c.line(LENGTH.x, LENGTH.cy(), LENGTH.right(), LENGTH.cy(), 1., EDGE);
    ui.c.line(LENGTH.x, LENGTH.cy(), wrap, LENGTH.cy(), 1., TEAL);
    ui.c.line(wrap - 4., LENGTH.y, wrap, LENGTH.cy(), 1.6, TEAL);
    ui.c.line(wrap + 4., LENGTH.y, wrap, LENGTH.cy(), 1.6, TEAL);
    ui.c.line(158., 339., 819., 339., 1., EDGE);
    ui.label(162., 346., "Band setup");
    let count = patch.band_count();
    for (i, text) in ["1", "2", "3"].into_iter().enumerate() {
        ui.button(
            Rect::new(246. + i as f32 * 29., 342., 26., 24.),
            text,
            count == i + 1,
            Command::Split(i + 1),
        );
    }
    ui.button(
        Rect::new(338., 341., 102., 25.),
        "Global filter",
        patch.global_filter,
        Command::GlobalFilter,
    );
    if patch.multiband {
        ui.field(
            local,
            patch,
            Rect::new(447., 341., 115., 25.),
            "Low split",
            Field::Crossover(0),
        );
        if count == 3 {
            ui.field(
                local,
                patch,
                Rect::new(567., 341., 124., 25.),
                "High split",
                Field::Crossover(1),
            );
        }
        ui.field(
            local,
            patch,
            Rect::new(696., 341., 122., 25.),
            "Source",
            Field::BandLane,
        );
    }
    for (index, (tint, meter)) in BAND_COLORS.into_iter().zip(meters).take(count).enumerate() {
        let width = if count == 1 { 171. } else { 119. };
        let rect = Rect::new(161. + (width + 5.) * index as f32, 372., width, 25.);
        ui.button(
            rect,
            if count == 1 {
                "Full range"
            } else {
                if count == 2 {
                    ["Low", "High"][index]
                } else {
                    ["Low", "Mid", "High"][index]
                }
            },
            local.band == index,
            Command::Band(index),
        );
        ui.c.fill_rect(
            Rect::new(
                rect.x + 5.,
                rect.bottom() - 4.,
                (rect.w - 10.) * meter.clamp(0., 1.),
                2.,
            ),
            tint,
        );
    }
    let band = patch.bands[local.band];
    ui.button(
        Rect::new(550., 372., 139., 25.),
        if local.sound_controls {
            "Grain & stereo"
        } else {
            "Filter & gate"
        },
        local.sound_controls,
        Command::BandControls,
    );
    ui.button(
        Rect::new(697., 372., 67., 25.),
        "Bypass",
        band.bypass,
        Command::Bypass,
    );
    ui.button(
        Rect::new(769., 372., 49., 25.),
        "Solo",
        band.solo,
        Command::Solo,
    );
    let controls: &[(&str, Field)] = if local.sound_controls {
        &[
            ("Pan", Field::Pan),
            ("Gain", Field::Gain),
            ("Grain size", Field::Size),
            ("Pitch", Field::Pitch),
            ("Scatter", Field::Scatter),
            ("Level mix", Field::BandMix),
        ]
    } else {
        &[
            ("Cutoff", Field::Cutoff),
            ("Resonance", Field::Resonance),
            ("Filter", Field::Filter),
            ("Grit", Field::Grit),
            ("Depth", Field::GateDepth),
            ("Mix", Field::BandMix),
            ("Edge", Field::Edge),
        ]
    };
    for (index, (name, field)) in controls.iter().copied().enumerate() {
        ui.field(
            local,
            patch,
            Rect::new(
                161. + (index % 4) as f32 * 165.2,
                403. + (index / 4) as f32 * 28.,
                161.5,
                25.,
            ),
            name,
            field,
        );
    }
    ui.button(
        Rect::new(16., 467., 99., 26.),
        "Import audio",
        false,
        Command::Import,
    );
    ui.button(
        Rect::new(121., 467., 111., 26.),
        if local.capture_armed {
            "Stop capture"
        } else {
            "Capture output"
        },
        local.capture_armed,
        Command::Capture,
    );
    ui.button(
        Rect::new(238., 467., 158., 26.),
        "Export",
        local.capture_ready,
        Command::ExportMenu,
    );
    #[cfg(windows)]
    if local.saved_capture.is_some() {
        ui.button(
            Rect::new(409., 467., 83., 26.),
            "Drag WAV",
            true,
            Command::DragWave,
        );
    }
    let hover = ui.pointer.and_then(|(x, y)| {
        ui.regions
            .iter()
            .rev()
            .find(|r| r.0.contains(x, y))
            .map(|r| r.1)
    });
    let hint = match hover {
        Some(Command::Repeat(_)) => "Click to cycle Gate, Repeat, Reverse, and Grain",
        Some(Command::Step(_) | Command::Toggle(_)) => {
            "↑↓ Morph · ←→ Ratchets · Shift timing · Alt copy"
        }
        Some(Command::RouteHandle(_)) => "Drag to a control · hover Effects to switch pages",
        Some(Command::Vary(_)) => "Randomize this page · Shift-click randomizes all pages",
        Some(Command::Lane(_)) => "Edit this lane · Alt-click copies the selected lane here",
        Some(Command::Split(_)) => "Split the input into one, two, or three bands",
        Some(Command::Capture) => "Arm capture for the most recent processed audio",
        Some(Command::ExportMenu) => {
            if cfg!(windows) {
                "Click an export entry to save · drag either MIDI entry to your DAW"
            } else {
                "Export MIDI, modulation, or a WAV file"
            }
        }
        _ if ui.hover(LENGTH) => "Drag the marker to set where the pattern wraps",
        _ if !local.status.is_empty() => &local.status,
        _ => "Edit the grid directly or use the selected step’s controls",
    };
    let hint_x = if cfg!(windows) {
        #[cfg(windows)]
        {
            if local.saved_capture.is_some() {
                503.
            } else {
                410.
            }
        }
        #[cfg(not(windows))]
        {
            410.
        }
    } else {
        410.
    };
    let hint: String = hint
        .chars()
        .take(if hint_x > 420. { 54 } else { 73 })
        .collect();
    ui.c.text(FONT, hint_x, 473., DIM, &hint);
}

fn modulation(ui: &mut Draw, local: &Local, patch: &mut Patch) {
    ui.label(17., 96., "Tempo-synced LFOs");
    for (i, lfo) in patch.lfos.into_iter().enumerate() {
        let r = Rect::new(
            16. + (i % 2) as f32 * 405.,
            120. + (i / 2) as f32 * 111.,
            397.,
            103.,
        );
        ui.c.fill_rrect(
            r,
            6.,
            if local.lfo == i {
                Color::rgb(0x243d44)
            } else {
                PANEL
            },
        );
        ui.c.stroke_rrect(r, 6., 1., if local.lfo == i { TEAL } else { EDGE });
        ui.c.text(
            SUBTITLE,
            r.x + 11.,
            r.y + 8.,
            TEXT,
            &format!(
                "LFO {}  ·  {}  ·  {}",
                i + 1,
                lfo.shape.name(),
                lfo.route.target.name()
            ),
        );
        let graph = Rect::new(r.x + 11., r.y + 36., r.w - 22., 54.);
        ui.c.fill_rrect(graph, 3., WELL);
        ui.c.line(graph.x, graph.cy(), graph.right(), graph.cy(), 1., EDGE);
        plot(
            ui.c,
            Rect::new(graph.x + 5., graph.y + 5., graph.w - 10., graph.h - 10.),
            TEAL,
            |phase| {
                lfo.shape
                    .at((phase.min(0.999999) + f32::from(lfo.phase) * 0.01).fract())
            },
        );
        ui.regions.push(Region(r, Command::Lfo(i)));
    }
    ui.label(18., 340., &format!("LFO {} routing", local.lfo + 1));
    for (i, (name, field)) in [
        ("Shape", Field::LfoShape),
        ("Rate", Field::LfoRate),
        ("Phase", Field::LfoPhase),
        ("Target", Field::Route(true)),
        ("Depth", Field::Depth(true)),
    ]
    .into_iter()
    .enumerate()
    {
        ui.field(
            local,
            patch,
            Rect::new(16. + i as f32 * 133., 362., 127., 28.),
            name,
            field,
        );
    }
    let bipolar = patch.route(LANES + local.lfo, local.route_slot).bipolar;
    ui.button(
        Rect::new(686., 362., 132., 28.),
        if bipolar { "Bipolar" } else { "Unipolar" },
        bipolar,
        Command::Bipolar(true),
    );
    ui.c.line(16., 402., 818., 402., 1., EDGE);
    ui.label(18., 416., "Lane envelope routing");
    ui.button(
        Rect::new(235., 412., 162., 25.),
        &format!("Route slot {} of 4", local.route_slot + 1),
        local.route_slot > 0,
        Command::RouteSlot,
    );
    for i in 0..LANES {
        ui.button(
            Rect::new(16. + i as f32 * 51., 442., 46., 27.),
            &format!("{}", i + 1),
            local.lane == i,
            Command::Lane(i),
        );
    }
    ui.field(
        local,
        patch,
        Rect::new(431., 442., 143., 27.),
        "Target",
        Field::Route(false),
    );
    ui.field(
        local,
        patch,
        Rect::new(581., 442., 119., 27.),
        "Depth",
        Field::Depth(false),
    );
    let bipolar = patch.route(local.lane, local.route_slot).bipolar;
    ui.button(
        Rect::new(707., 442., 111., 27.),
        if bipolar { "Bipolar" } else { "Unipolar" },
        bipolar,
        Command::Bipolar(false),
    );
}

fn effects(ui: &mut Draw, local: &Local, patch: &mut Patch) {
    let fx = patch.fx;
    let boxes = [
        (16., 103., "Dynamics", BLUE),
        (421., 103., "Heat", PINK),
        (16., 301., "Tempo delay", TEAL),
        (421., 301., "Reverb", GOLD),
    ];
    for (x, y, name, tint) in boxes {
        let rect = Rect::new(x, y, 397., 187.);
        ui.c.fill_rrect(rect, 7., PANEL);
        ui.c.stroke_rrect(rect, 7., 1., EDGE);
        ui.c.fill_rrect(Rect::new(x + 12., y + 14., 4., 17.), 2., tint);
        ui.c.text(Font::new(15).bold(), x + 24., y + 12., TEXT, name);
    }
    let at = |x: f32, y: f32, slot: usize| {
        Rect::new(
            x + (slot % 2) as f32 * 186.,
            y + (slot / 2) as f32 * 32.,
            181.,
            28.,
        )
    };
    ui.button(
        Rect::new(146., 114., 105., 26.),
        if fx.ott { "3-band OTT" } else { "Compressor" },
        fx.ott,
        Command::FxToggle(0),
    );
    ui.button(
        Rect::new(258., 114., 141., 26.),
        if fx.auto_time {
            "Auto timing"
        } else {
            "Manual timing"
        },
        fx.auto_time,
        Command::FxToggle(1),
    );
    for (i, (label, field)) in [
        ("Depth", Field::Compressor),
        ("Time", Field::CompTime),
        ("Output", Field::CompOut),
        ("Low", Field::CompBand(0)),
        ("Mid", Field::CompBand(1)),
        ("High", Field::CompBand(2)),
    ]
    .into_iter()
    .enumerate()
    {
        if fx.ott || i < 3 {
            ui.field(local, patch, at(30., 151., i), label, field);
        }
    }
    if !fx.ott {
        ui.button(
            at(30., 151., 3),
            if fx.upward {
                "Upward + downward"
            } else {
                "Downward"
            },
            fx.upward,
            Command::Upward,
        );
    }

    ui.button(
        Rect::new(718., 114., 86., 26.),
        if fx.heat { "On" } else { "Bypass" },
        fx.heat,
        Command::FxToggle(2),
    );
    for (i, (label, field)) in [
        ("Model", Field::HeatMode),
        ("Drive", Field::Drive),
        ("Bias", Field::Bias),
        ("Mix", Field::HeatMix),
    ]
    .into_iter()
    .enumerate()
    {
        ui.field(local, patch, at(435., 151., i), label, field);
    }

    ui.button(
        Rect::new(173., 312., 112., 26.),
        if fx.ping { "Ping-pong" } else { "Stereo" },
        fx.ping,
        Command::FxToggle(3),
    );
    ui.button(
        Rect::new(292., 312., 107., 26.),
        "Freq shift",
        fx.freq,
        Command::FxToggle(4),
    );
    for (i, (label, field)) in [
        ("Mix", Field::Delay),
        ("Rate", Field::DelayRate),
        ("Feel", Field::DelayFeel),
        ("Feedback", Field::Feedback),
        ("Tone", Field::DelayTone),
        ("Shift × 5 Hz", Field::Shift),
    ]
    .into_iter()
    .enumerate()
    {
        ui.field(local, patch, at(30., 349., i), label, field);
    }

    ui.button(
        Rect::new(716., 312., 88., 26.),
        if fx.gated_room { "Gated" } else { "Hall" },
        fx.gated_room,
        Command::FxToggle(5),
    );
    for (i, (label, field)) in [
        ("Mix", Field::Reverb),
        ("Size", Field::RoomSize),
        ("Decay", Field::Decay),
        ("Damping", Field::Damp),
        ("Pre-delay", Field::Pre),
        ("Shimmer", Field::Shimmer),
        ("Shimmer pitch", Field::ShimmerPitch),
    ]
    .into_iter()
    .enumerate()
    {
        ui.field(local, patch, at(435., 349., i), label, field);
    }
}
