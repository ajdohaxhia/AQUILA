// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use os_ui::{Font, Rect};

use crate::{
    app::{Action, App, State, Ui},
    dialog::{Body, DHit, Modal},
    mixer,
    views::dialog,
};

use super::{Input, Outcome, start};

const PAGE_SIZE: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    Pick(bool),
    Page(bool),
    Track(u16),
    Analyze,
    Listen(u8),
    Stop,
    Apply,
}

pub(crate) struct Form {
    input: Input,
    selection: Option<(u64, u64)>,
    picking_target: Option<bool>,
    page: usize,
    pub(super) job: Option<u64>,
    pub(super) progress: f32,
    pub(super) status: String,
    ready: bool,
    working: bool,
    bands: Vec<(f32, f32)>,
}

impl Form {
    pub(super) fn new(input: Input, job: Option<u64>) -> Self {
        Self {
            input,
            job,
            selection: (input.span.0 < input.span.1).then_some(input.span),
            picking_target: None,
            page: 0,
            progress: 0.0,
            status: String::new(),
            ready: false,
            working: false,
            bands: Vec::new(),
        }
    }
}

pub(super) fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body {
        Body::MixLens(form) => Some(form),
        _ => None,
    }
}

fn tracks(state: &State) -> Vec<u16> {
    let mut ids: Vec<_> = state.project.mixer.iter().filter(|m| m.index != 0 && !m.clip_fx).map(|m| m.index).collect();
    ids.sort_unstable();
    ids
}

pub(crate) fn open(app: &mut App) {
    if app.modal_open() {
        return;
    }
    let ids = tracks(&app.state);
    let mut selected = mixer::selected(&app.state).into_iter().filter(|id| ids.contains(id));
    let source = selected.next().unwrap_or_else(|| ids.first().copied().unwrap_or(0));
    let target = selected.next().filter(|&id| id != source).unwrap_or(0);
    let span = app.state.session.project.playlist_loop.map_or((0, 0), |(a, b)| (u64::from(a.min(b)), u64::from(a.max(b))));
    app.state.playlist.popup = None;
    app.show_form(Body::MixLens(Box::new(Form::new(Input { source, target, span }, None))));
}

pub(super) fn analyze(app: &mut App) -> Result<(), String> {
    let input = form(app).ok_or("Open Mix Lens first.")?.input;
    let id = start(app, input, false)?;
    if let Some(form) = form(app) {
        form.job = Some(id);
    }
    update(app);
    Ok(())
}

pub(super) fn select(app: &mut App, hit: Hit) {
    let ids = tracks(&app.state);
    let Some(form) = form(app) else { return };
    if form.working {
        return;
    }
    match hit {
        Hit::Pick(target) => {
            form.picking_target = Some(target);
            let id = if target { form.input.target } else { form.input.source };
            form.page = ids.iter().position(|&i| i == id).unwrap_or(0) / PAGE_SIZE;
        }
        Hit::Page(true) => {
            form.page = (form.page + 1).min(ids.len().saturating_sub(1) / PAGE_SIZE);
        }
        Hit::Page(false) => form.page = form.page.saturating_sub(1),
        Hit::Track(id) if ids.contains(&id) => {
            let Some(target) = form.picking_target.take() else { return };
            let selected = if target { &mut form.input.target } else { &mut form.input.source };
            if *selected != id {
                *selected = id;
                form.ready = false;
                form.bands.clear();
                form.job = None;
                form.status.clear();
                if app.mix_lens.job.as_ref().is_some_and(|job| !job.mcp) {
                    super::discard(app);
                }
                super::stop(app);
            }
        }
        _ => {}
    }
}

pub(super) fn update(app: &mut App) {
    let job_id = form(app).and_then(|form| form.job);
    let display = app.mix_lens.job.as_ref().filter(|job| Some(job.id) == job_id).map(|job| {
        let stale = job.stale(app);
        let status = if stale {
            "The project changed. Analyze the selection again.".into()
        } else {
            match &job.outcome {
                Outcome::Working if job.report.is_some() => "Rendering the Spectral Duck comparison…".into(),
                Outcome::Working => "Measuring overlap…".into(),
                Outcome::Empty => "No sustained overlap was detected in the low-frequency bands.".into(),
                Outcome::Failed(error) => error.clone(),
                Outcome::Stale => "The project changed. Analyze the selection again.".into(),
                Outcome::Ready(review) => format!(
                    "Spectral Duck · {:.0} Hz · {:.2} oct · up to 3 dB",
                    review.proposal.band.frequency_hz, review.proposal.band.width_octaves,
                ),
            }
        };
        let bands = job
            .report
            .as_ref()
            .map_or_else(Vec::new, |report| report.bands.iter().map(|b| (b.frequency_hz, b.overlap)).collect());
        (status, bands, !stale && matches!(job.outcome, Outcome::Ready(_)), matches!(job.outcome, Outcome::Working))
    });
    if let Some(form) = form(app) {
        let (status, bands, ready, working) = display.unwrap_or_default();
        form.status = status;
        form.bands = bands;
        form.ready = ready;
        form.working = working;
        form.progress = 0.0;
    }
    app.invalidate();
}

fn button(ui: &mut Ui, rect: Rect, label: &str, hit: Hit, enabled: bool, primary: bool) {
    if !enabled {
        ui.c.fill_rrect(rect, 4.0, ui.t.button);
        ui.c.text_center(Font::new(12), rect, ui.t.text_dim, label);
        return;
    }
    let action = Action::Dlg(DHit::MixLens(hit));
    let down = ui.down(rect, &action);
    let hover = ui.hit(rect, action, label.to_owned());
    dialog::button(ui, rect, label, primary, hover, down, false);
}

pub(crate) fn paint(ui: &mut Ui, state: &State, modal: &Modal, form: &Form) {
    let r = dialog::place(state, modal, (state.screen.0 - 24.0).clamp(360.0, 570.0), 436.0);
    dialog::frame(ui, r, "Mix Lens");
    let x = r.x + 16.0;
    let w = r.w - 32.0;
    let half = (w - 10.0) / 2.0;
    let row = |y| Rect::new(x, r.y + y, w, 27.0);
    let line = |ui: &mut Ui, y, text: &str| {
        ui.c.text_clip(Font::new(12), x, r.y + y, w, ui.t.text, text);
    };
    if let Some(picking_target) = form.picking_target {
        let role = if picking_target { "Destination" } else { "Sidechain trigger" };
        line(ui, 38.0, role);
        let ids = tracks(state);
        for (i, &id) in ids.iter().skip(form.page * PAGE_SIZE).take(PAGE_SIZE).enumerate() {
            button(
                ui,
                row(64.0 + i as f32 * 33.0),
                &format!("{id}  {}", mixer::name(state, id)),
                Hit::Track(id),
                true,
                false,
            );
        }
        button(ui, Rect::new(x, r.bottom() - 54.0, half, 27.0), "Previous", Hit::Page(false), form.page > 0, false);
        button(
            ui,
            Rect::new(x + half + 10.0, r.bottom() - 54.0, half, 27.0),
            "Next",
            Hit::Page(true),
            (form.page + 1) * PAGE_SIZE < ids.len(),
            false,
        );
        return;
    }
    let label = |id| if id == 0 { "Choose insert".into() } else { mixer::name(state, id) };
    let roles = [("Sidechain trigger", form.input.source), ("Destination", form.input.target)];
    for (i, (role, id)) in roles.into_iter().enumerate() {
        let x = x + i as f32 * (half + 10.0);
        ui.c.text_clip(Font::new(12), x, r.y + 40.0, half, ui.t.text_dim, role);
        button(ui, Rect::new(x, r.y + 62.0, half, 27.0), &label(id), Hit::Pick(i == 1), !form.working, false);
    }
    if form.selection.is_some() {
        line(ui, 106.0, "Playlist time selection · Post-fader measurement");
    } else {
        line(ui, 106.0, "Select a time range in the Playlist, then reopen Mix Lens.");
    }
    if form.working {
        let bar = Rect::new(x, r.y + 130.0, w, 4.0);
        ui.c.fill_rrect(bar, 2.0, ui.t.button);
        ui.c.fill_rrect(Rect::new(bar.x, bar.y, w * form.progress, bar.h), 2.0, ui.t.text);
    }
    line(ui, 151.0, &form.status);
    if !form.bands.is_empty() {
        let stride = w / form.bands.len() as f32;
        for (i, &(hz, overlap)) in form.bands.iter().enumerate() {
            let left = x + i as f32 * stride + 4.0;
            let h = 75.0 * overlap.clamp(0.0, 1.0);
            ui.c.fill_rrect(Rect::new(left, r.y + 249.0 - h, stride - 8.0, h), 2.0, ui.t.text_dim);
            ui.c.text_center(
                Font::new(11),
                Rect::new(left, r.y + 254.0, stride - 8.0, 20.0),
                ui.t.text,
                &format!("{hz:.0}"),
            );
        }
        line(ui, 281.0, "Shared energy by band (Hz)");
    }
    if form.ready {
        for (i, label) in ["Master A", "Master B", "Trigger band", "Target band"].into_iter().enumerate() {
            let stride = (w + 8.0) / 4.0;
            button(
                ui,
                Rect::new(x + i as f32 * stride, r.y + 317.0, stride - 8.0, 27.0),
                label,
                Hit::Listen(i as u8),
                true,
                false,
            );
        }
        button(ui, Rect::new(x, r.y + 353.0, 92.0, 27.0), "Stop", Hit::Stop, true, false);
    }
    let footer = r.bottom() - 42.0;
    let can_analyze = form.selection.is_some()
        && form.input.source > 0
        && form.input.target > 0
        && form.input.source != form.input.target
        && !form.working;
    button(ui, Rect::new(x, footer, half, 28.0), "Analyze", Hit::Analyze, can_analyze, !form.ready);
    if form.ready {
        button(ui, Rect::new(x + half + 10.0, footer, half, 28.0), "Apply Spectral Duck", Hit::Apply, true, true);
    }
}
