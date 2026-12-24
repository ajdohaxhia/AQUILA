// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use super::localization::text as tr;
use crate::{
    app::{Action, Ui},
    dialog::DHit,
};
use os_ui::{Color, Font, Rect};

pub(super) const ACCENT: Color = Color::rgb(0x71d9f4);
pub(super) const TEXT: Color = Color::rgb(0xf1f5fa);
pub(super) const MUTED: Color = Color::rgb(0xaabacd);
pub(super) const PANEL: Color = Color::rgb(0x171f29);
const OUTLINE: Color = Color::rgb(0x343f4e);
const WAVE_COLORS: [Color; 4] = [
    Color::rgb(0x65c7f4),
    Color::rgb(0x9b86ef),
    Color::rgb(0x69dfd7),
    Color::rgb(0x799cfa),
];
const TRACK_COLORS: [Color; 4] = [
    Color::rgb(0xf47c88),
    Color::rgb(0x67dcca),
    Color::rgb(0x73bcff),
    Color::rgb(0xffcb7a),
];
pub(super) const COLUMNS: usize = 480;

pub(super) const fn font(size: u16) -> Font {
    Font::light(size, 0).natural()
}

pub(super) fn frame(ui: &mut Ui, r: Rect) {
    ui.hit(r, Action::Dlg(DHit::Body), "");
    ui.c.fill_rrect(r.outset(6.), 15., Color::rgb(0).with_alpha(62));
    ui.c.fill_rect_gradient(r, Color::rgb(0x1a232e), Color::rgb(0x141b23), 11.);
    ui.c.stroke_rrect(r, 11., 1., Color::rgb(0x536172));
    ui.c.text(font(13).bold(), r.x + 22., r.y + 16., MUTED, "AQUILA");
    ui.c.text(font(34).bold(), r.x + 22., r.y + 33., TEXT, tr("Mix Assistant"));
    ui.hit(
        Rect::new(r.x, r.y, r.w - 46., 76.),
        Action::Dlg(DHit::Caption),
        tr("Drag to move"),
    );
    let close = Rect::new(r.right() - 39., r.y + 16., 24., 24.);
    if ui.hit(
        close,
        Action::Dlg(DHit::MixAssistant(Hit::Close)),
        tr("Close (Esc)"),
    ) {
        ui.c.fill_rrect(close, 5., Color::rgb(0x333e4b));
    }
    crate::icons::draw(ui.c, crate::icons::Icon::Close, close.inset(6.), MUTED);
}

pub(super) fn panel(ui: &mut Ui, r: Rect) {
    ui.c.fill_rect_gradient(r, PANEL, Color::rgb(0x151c25), 8.);
    ui.c.stroke_rrect(r, 8., 1., OUTLINE);
}

pub(super) fn button(ui: &mut Ui, r: Rect, label: &str, hit: Hit, active: bool, enabled: bool) {
    if r.w <= 0. || r.h <= 0. {
        return;
    }
    let label = tr(label);
    let action = Action::Dlg(DHit::MixAssistant(hit));
    let pressed = enabled && ui.down(r, &action);
    let hover = enabled && ui.hit(r, action, label.to_owned());
    let solid = enabled
        && active
        && matches!(
            hit,
            Hit::Analyze | Hit::Preview | Hit::Apply | Hit::Strength(_)
        );
    let fill = if !enabled {
        Color::rgb(0x202832)
    } else if solid {
        ACCENT
    } else if active {
        Color::rgb(0x253d4a)
    } else {
        Color::rgb(0x252e39)
    };
    ui.c.fill_rrect(
        r,
        5.,
        fill.shade(if pressed {
            -0.10
        } else if hover {
            0.085
        } else {
            0.
        }),
    );
    ui.c.stroke_rrect(
        r,
        5.,
        1.,
        if active && enabled {
            ACCENT.with_alpha(if solid { 140 } else { 155 })
        } else {
            OUTLINE
        },
    );
    let ink = if !enabled {
        MUTED.with_alpha(132)
    } else if solid {
        Color::rgb(0x0b2030)
    } else if active {
        ACCENT
    } else {
        TEXT
    };
    let size = if solid && r.h >= 30. { 14 } else { 12 };
    let dropdown = matches!(hit, Hit::RoleMenu(_) | Hit::GenreMenu);
    let label_area = if dropdown {
        Rect::new(r.x, r.y, r.w - 16., r.h)
    } else {
        r
    };
    let mut font = font(size);
    if solid {
        font = font.bold();
    }
    let available = (label_area.w - 8.).max(0.);
    while font.size > 10 && ui.c.text_width(font, label) > available {
        font.size -= 1;
    }
    let text_w = ui.c.text_width(font, label).min(available);
    let text_y = label_area.cy() - ui.c.line_height(font) / 2.;
    ui.c.text_clip(
        font,
        label_area.cx() - text_w / 2.,
        text_y,
        text_w + 1.,
        ink,
        label,
    );
    if dropdown {
        let x = r.right() - 12.;
        let y = r.cy();
        ui.c.line(x - 3., y - 1.5, x, y + 1.5, 1.15, ink);
        ui.c.line(x, y + 1.5, x + 3., y - 1.5, 1.15, ink);
    }
}

pub(super) fn checkbox(ui: &mut Ui, r: Rect, track: u16, on: bool, enabled: bool) {
    let hover = enabled
        && ui.hit(
            r.outset(3.),
            Action::Dlg(DHit::MixAssistant(Hit::Include(track))),
            if on {
                tr("Included · click to exclude")
            } else {
                tr("Excluded · click to include")
            },
        );
    ui.c.fill_rrect(
        r,
        4.,
        if on {
            ACCENT
        } else if hover {
            Color::rgb(0x364957)
        } else {
            Color::rgb(0x242d38)
        },
    );
    ui.c.stroke_rrect(r, 4., 1., if hover || on { ACCENT } else { OUTLINE });
    if on {
        let ink = Color::rgb(0x0d2634);
        ui.c.line(r.x + 4., r.cy(), r.x + 7., r.cy() + 3., 1.7, ink);
        ui.c.line(r.x + 7., r.cy() + 3., r.right() - 4., r.y + 5., 1.7, ink);
    }
}

fn toggle(ui: &mut Ui, r: Rect, label: &str, hit: Hit, active: bool) {
    let label = tr(label);
    let hover = ui.hit(r, Action::Dlg(DHit::MixAssistant(hit)), label.to_owned());
    if hover {
        ui.c.fill_rrect(r, 4., Color::rgb(0x273543));
    }
    ui.c.text_clip(font(12), r.x + 1., r.cy() - 7., r.w - 40., TEXT, label);
    let pill = Rect::new(r.right() - 33., r.cy() - 8., 32., 16.);
    ui.c.fill_rrect(pill, 8., if active { ACCENT } else { Color::rgb(0x344253) });
    ui.c.fill_circle(
        if active {
            pill.right() - 8.
        } else {
            pill.x + 8.
        },
        pill.cy(),
        6.,
        if active { TEXT } else { MUTED },
    );
}

pub(super) fn options(ui: &mut Ui, f: &Form, pane: Rect, compact: bool, show_passes: bool) {
    panel(ui, pane);
    let inner = pane.inset(12.);
    let left_w = if compact {
        (inner.w - 10.) * 0.57
    } else {
        inner.w
    };
    let left = Rect::new(inner.x, inner.y, left_w, inner.h);
    let right = if compact {
        Rect::new(left.right() + 10., inner.y, inner.w - left.w - 10., inner.h)
    } else {
        inner
    };
    let heading =
        |ui: &mut Ui, r: Rect, y: f32, label: &str| ui.c.text(font(12).bold(), r.x, y, TEXT, tr(label));
    heading(ui, left, left.y, "Genre");
    let pick = Rect::new(left.x, left.y + 21., left.w, 31.);
    button(
        ui,
        pick,
        f.genre.label(),
        Hit::GenreMenu,
        f.genre_menu,
        true,
    );
    ui.hit(
        pick,
        Action::Dlg(DHit::MixAssistant(Hit::GenreMenu)),
        format!("{} · {}", tr(f.genre.description()), tr(f.references.status())),
    );
    if show_passes {
        let label_y = left.y + if compact { 58. } else { 64. };
        heading(ui, left, label_y, "Strength");
        let gap = 3.;
        let width = (left.w - gap * 2.) / 3.;
        for (i, (label, strength)) in [("Conservative", 40), ("Medium", 70), ("Aggressive", 100)]
            .into_iter()
            .enumerate()
        {
            let short = if compact && width < 72. {
                ["Gentle", "Medium", "Strong"][i]
            } else {
                label
            };
            let segment = Rect::new(left.x + i as f32 * (width + gap), label_y + 19., width, 25.);
            button(
                ui,
                segment,
                short,
                Hit::Strength(strength),
                f.strength == strength,
                true,
            );
            if short != label {
                ui.hit(
                    segment,
                    Action::Dlg(DHit::MixAssistant(Hit::Strength(strength))),
                    tr(label),
                );
            }
        }
    }
    let mut y = right.y
        + if compact {
            0.
        } else if show_passes {
            119.
        } else {
            58.
        };
    let stride = if compact { 25. } else { 32. };
    for (label, hit, on) in [
        ("Processing", Hit::Processing, f.processing),
        ("Automation rides", Hit::Rides, f.rides_enabled),
        ("Add warmth", Hit::Character, f.character),
        ("Add space", Hit::Space, f.space),
    ] {
        if !show_passes && matches!(hit, Hit::Processing | Hit::Rides) {
            continue;
        }
        let line = Rect::new(right.x, y, right.w, stride);
        divider(ui, line.x, line.right(), line.y);
        toggle(ui, line, label, hit, on);
        y += stride;
    }
    if show_passes {
        if compact {
            y = left.y + 109.;
        } else {
            y += 12.;
            heading(ui, right, y, "Level pass");
            y += 21.;
        }
        let bounds = if compact { inner } else { right };
        let w = (bounds.w - 6.) / 3.;
        for (i, (label, pass, tip)) in [
            (
                "Keep levels",
                LevelPass::Keep,
                "Apply the chosen effects with the current fader levels",
            ),
            (
                "Gain staging",
                LevelPass::Stage,
                "Use ML Gain for insert headroom. Keep the existing fader positions",
            ),
            (
                "Gain + leveling",
                LevelPass::Balance,
                "Gain-stage the stems and balance them with the Mixer faders",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::new(bounds.x + i as f32 * (w + 3.), y, w, 24.);
            button(
                ui,
                r,
                label,
                Hit::LevelPass(pass),
                f.level_pass == pass,
                true,
            );
            ui.hit(
                r,
                Action::Dlg(DHit::MixAssistant(Hit::LevelPass(pass))),
                tr(tip),
            );
        }
    }
}

pub(super) fn divider(ui: &mut Ui, x: f32, end: f32, y: f32) {
    ui.c.fill_rect(
        Rect::new(x, y, (end - x).max(0.), 1.),
        OUTLINE.with_alpha(165),
    );
}

pub(super) fn track_color(row: usize) -> Color {
    TRACK_COLORS[row % TRACK_COLORS.len()]
}

/// One shared fixed-size buffer for the selected lanes. The renderer never waits for the UI.
pub(crate) type LiveWave = Arc<std::sync::Mutex<Wave>>;
pub(crate) struct Wave {
    lanes: Vec<(u16, [f32; COLUMNS])>,
}
impl Wave {
    #[cfg(test)]
    pub(super) fn populated_lanes(&self) -> usize {
        self.lanes
            .iter()
            .filter(|(_, wave)| wave.iter().any(|p| *p > 0.))
            .count()
    }

    pub(super) fn new(ids: impl Iterator<Item = u16>) -> LiveWave {
        Arc::new(std::sync::Mutex::new(Self {
            lanes: ids.take(4).map(|id| (id, [0.; COLUMNS])).collect(),
        }))
    }

    pub(super) fn capture(
        &mut self,
        stems: &[Vec<f32>],
        first: usize,
        last: usize,
        offset: usize,
        total: usize,
    ) {
        let length = (last - first) / 2;
        let column = |sample: usize| (sample.saturating_mul(COLUMNS) / total).min(COLUMNS - 1);
        for (id, peaks) in &mut self.lanes {
            let Some(stem) = stems.get(usize::from(*id)).filter(|s| s.len() >= last) else {
                continue;
            };
            for n in (0..length).step_by((total / (COLUMNS * 24)).clamp(1, 12)) {
                let peak = stem[first + n * 2].abs().max(stem[first + n * 2 + 1].abs());
                if peak.is_finite() {
                    let bin = &mut peaks[column(offset + n)];
                    *bin = bin.max(peak);
                }
            }
        }
    }
}

pub(super) fn activity(
    project: &Project,
    playlist: &crate::playlist::PlaylistState,
    tracks: &[Track],
    selection: Option<(u64, u64)>,
) -> BTreeMap<u16, [f32; COLUMNS]> {
    use os_model::ClipSource;
    let Some(arrangement) = project.arrangement() else {
        return BTreeMap::new();
    };
    let clips: Vec<_> = arrangement
        .clips
        .iter()
        .chain(&arrangement.timeline.arranger_clips)
        .filter(|clip| {
            !clip.muted
                && clip.length > 0
                && arrangement
                    .tracks
                    .iter()
                    .find(|row| row.number == u32::from(clip.track) + 1)
                    .is_none_or(|row| row.enabled)
        })
        .collect();
    let (start, end) = selection.unwrap_or((
        0,
        clips.iter().map(|c| u64::from(c.end())).max().unwrap_or(0),
    ));
    if end <= start {
        return BTreeMap::new();
    }
    let at =
        |tick: u64| ((tick.clamp(start, end) - start) * COLUMNS as u64 / (end - start)) as usize;
    let mut map: BTreeMap<_, [f32; COLUMNS]> =
        tracks.iter().map(|t| (t.id, [0.; COLUMNS])).collect();
    let routes: BTreeMap<_, _> = project
        .channels
        .iter()
        .filter(|ch| ch.enabled && ch.kind != os_model::ChannelKind::Automation)
        .map(|ch| (ch.index, ch.mixer_track))
        .collect();
    let cached = playlist.waves.borrow();
    let mut patterns = BTreeMap::new();
    for clip in clips {
        let lo = at(u64::from(clip.position));
        let hi = at(u64::from(clip.end()));
        if hi <= lo {
            continue;
        }
        match clip.source {
            ClipSource::Channel(id) => {
                if let Some(peaks) = routes.get(&id).and_then(|id| map.get_mut(id)) {
                    let cached = project
                        .channel(id)
                        .and_then(|ch| ch.sample_path.as_ref())
                        .and_then(|path| cached.get(path)?.as_ref());
                    if let Some(w) = cached.filter(|w| !w.peaks.is_empty()) {
                        let to_bin = |ms: f64| {
                            (ms.max(0.) * f64::from(w.rate) / 1_000. / w.per.max(1) as f64) as usize
                        };
                        let (from, to) = clip.window.unwrap_or((0., w.secs() * 1_000.));
                        let (first, last) = (
                            to_bin(from).min(w.peaks.len() - 1),
                            to_bin(to).clamp(1, w.peaks.len()),
                        );
                        let span = last.saturating_sub(first).max(1);
                        for (i, slot) in peaks[lo..hi].iter_mut().enumerate() {
                            let idx = first + i * span / (hi - lo);
                            let end = (first + (i + 1) * span / (hi - lo))
                                .max(idx + 1)
                                .min(w.peaks.len());
                            let peak = w.peaks[idx..end]
                                .iter()
                                .step_by(((end - idx) / 32).max(1))
                                .map(|(a, b)| a.abs().max(b.abs()))
                                .fold(0., f32::max);
                            *slot = (*slot).max(peak.sqrt());
                        }
                    } else {
                        for value in &mut peaks[lo..hi] {
                            *value = (*value).max(0.24);
                        }
                        peaks[lo] = peaks[lo].max(0.66);
                    }
                }
            }
            ClipSource::Pattern(id) => {
                let ids = patterns.entry(id).or_insert_with(|| {
                    project
                        .pattern(id)
                        .into_iter()
                        .flat_map(|p| &p.notes)
                        .filter_map(|note| routes.get(&note.channel))
                        .copied()
                        .collect::<BTreeSet<_>>()
                });
                for id in ids.iter() {
                    if let Some(peaks) = map.get_mut(id) {
                        peaks[lo..hi].fill(0.33);
                        peaks[lo] = 0.77;
                    }
                }
            }
        }
    }
    map
}

fn wave(ui: &mut Ui, r: Rect, peaks: &[f32; COLUMNS], tint: Color, pass: f32, measured: bool) {
    let grey = tint.mix(PANEL, 0.76);
    divider(ui, r.x, r.right(), r.cy());
    let stride = (r.w / COLUMNS as f32).max(0.6);
    for (i, v) in peaks.iter().copied().enumerate() {
        if v <= 0. {
            continue;
        }
        let position = i as f32 / COLUMNS as f32;
        let x = r.x + position * r.w;
        let amp = if measured { v.sqrt() } else { v };
        let height = amp.clamp(0., 1.) * r.h * if measured { 0.76 } else { 1. };
        let ink = if position <= pass {
            tint.with_alpha(232)
        } else {
            grey
        };
        ui.c.fill_rect(
            Rect::new(
                x,
                r.cy() - height / 2.,
                stride.min(r.right() - x),
                height.max(1.),
            ),
            ink,
        );
    }
}

pub(super) fn thumbnail(ui: &mut Ui, form: &Form, r: Rect, id: u16, row: usize) {
    let cache = form.wave.as_ref().and_then(|w| w.try_lock().ok());
    let actual = cache
        .as_ref()
        .and_then(|w| w.lanes.iter().find(|x| x.0 == id));
    if let Some((_, peaks)) = actual {
        wave(ui, r, peaks, WAVE_COLORS[row % 4], 1., true);
    } else if let Some(peaks) = form.activity.get(&id) {
        wave(ui, r, peaks, WAVE_COLORS[row % 4], 1., false);
    }
}

pub(super) fn analyzing(
    ui: &mut Ui,
    f: &Form,
    r: Rect,
    body: Rect,
    animate: bool,
    show_scan: bool,
) {
    let (status, progress) = f.working.unwrap();
    let p = progress.clamp(0., 0.999);
    let pad = 18.;
    let footer = r.bottom() - 61.;
    let panel_r = Rect::new(body.x, body.y, body.w, (footer - body.y - 95.).max(100.));
    if show_scan {
        panel(ui, panel_r);
        let graph = panel_r.inset(10.);
        for i in 1..16 {
            ui.c.fill_rect(
                Rect::new(graph.x + graph.w * i as f32 / 16., graph.y, 1., graph.h),
                OUTLINE.with_alpha(75),
            );
        }
        let cache = f
            .wave
            .as_ref()
            .and_then(|w| w.try_lock().ok())
            .map(|w| w.lanes.clone())
            .unwrap_or_default();
        let tracks: Vec<_> = f
            .rows
            .iter()
            .filter(|t| included(t, &f.selected, f.selection_only))
            .take(4)
            .collect();
        let n = tracks.len().max(1);
        let height = graph.h / n as f32;
        let sweep = if progress < 0. { 0. } else { f.sweep };
        for (i, t) in tracks.iter().enumerate() {
            let color = WAVE_COLORS[i];
            let rr = Rect::new(
                graph.x + 3.,
                graph.y + i as f32 * height,
                graph.w - 6.,
                height,
            );
            let plot = Rect::new(rr.x, rr.y + 10., rr.w, rr.h - 20.);
            let peaks = cache.iter().find(|lane| lane.0 == t.id).map(|lane| &lane.1);
            if let Some(peaks) = peaks.filter(|lane| lane.iter().any(|p| *p > 0.)) {
                let mut combined = *peaks;
                if let Some(activity) = f.activity.get(&t.id) {
                    for (i, value) in combined
                        .iter_mut()
                        .enumerate()
                        .skip((f.wave_progress * COLUMNS as f32).ceil() as usize)
                    {
                        *value = activity[i] * 0.105;
                    }
                }
                wave(
                    ui,
                    plot,
                    &combined,
                    color,
                    if animate { sweep } else { p },
                    true,
                );
            } else if let Some(activity) = f.activity.get(&t.id) {
                wave(
                    ui,
                    plot,
                    activity,
                    color.mix(PANEL, 0.36),
                    if animate { sweep } else { p },
                    false,
                );
            } else {
                divider(ui, plot.x, plot.right(), plot.cy());
            }
            ui.c.text_clip(
                font(11).bold(),
                rr.x + 5.,
                rr.y + 1.,
                rr.w - 10.,
                MUTED,
                &t.name,
            );
            if i + 1 < n {
                divider(ui, rr.x, rr.right(), rr.bottom());
            }
        }
        if animate && progress >= 0. && !tracks.is_empty() {
            let x = graph.x + graph.w * sweep.clamp(0., 1.);
            for i in (1..=9).rev() {
                let w = 3. + i as f32 * 3.;
                let left = (x - w).max(graph.x);
                let right = (x + w * 0.28).min(graph.right());
                ui.c.fill_rect(
                    Rect::new(left, graph.y, right - left, graph.h),
                    ACCENT.with_alpha(4 + i / 4),
                );
            }
            ui.c.fill_rect(
                Rect::new(x.min(graph.right() - 1.5), graph.y, 1.5, graph.h),
                ACCENT.mix(TEXT, 0.58),
            );
        }
    }
    let y = if show_scan {
        panel_r.bottom() + 18.
    } else {
        body.cy() - 28.
    };
    let left = r.x + pad;
    let width = r.w - pad * 2.;
    ui.c.text(
        font(22).bold(),
        left,
        y,
        TEXT,
        if progress < 0. {
            tr("Scanning tracks")
        } else {
            tr("Analyzing tracks")
        },
    );
    if progress >= 0. {
        let value = format!("{}%", (p * 100.).floor() as u8);
        let font = font(17).bold();
        let tw = ui.c.text_width(font, &value);
        ui.c.text(font, left + width - tw, y + 4., TEXT, &value);
    }
    let bar = Rect::new(left, y + 34., width, 7.);
    ui.c.fill_rrect(bar, 3.5, Color::rgb(0x374353));
    if p > 0. {
        ui.c.fill_rrect(Rect::new(bar.x, bar.y, bar.w * p, bar.h), 3.5, ACCENT);
    }
    ui.c.text_clip(
        font(13),
        left,
        y + 52.,
        width - 116.,
        MUTED,
        &localization::diagnostic(f.message.as_deref().unwrap_or(status)),
    );
    button(
        ui,
        Rect::new(r.right() - pad - 96., footer + 8., 96., 34.),
        "Cancel",
        Hit::Close,
        false,
        true,
    );
}
