// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use os_ui::{Font, Rect, kit};

use super::super::dialog::{button, frame, hit, place};
use crate::{
    app::{Action, State, Ui},
    dialog::{DHit, Modal},
    icons::{self, Icon},
    project_forms::FHit,
    project_merge::{Category, Form, Hit, OptionKey, TITLE},
};

const ROW: f32 = 22.;
const PAD: f32 = 10.;

fn action(h: Hit) -> DHit {
    DHit::Form(FHit::Merge(h))
}

fn card(ui: &mut Ui, r: Rect) {
    ui.c.fill_rrect(r, 7., ui.t.button);
    ui.c.stroke_rrect(r, 7., 1., ui.t.toolbar_edge);
}

fn label(ui: &mut Ui, r: Rect, size: u16, text: &str, dim: bool) {
    ui.c.text_clip(
        Font::new(size),
        r.x,
        r.y,
        r.w,
        if dim { ui.t.text_dim } else { ui.t.text },
        text,
    );
}

fn check(ui: &mut Ui, r: Rect, text: &str, on: bool, active: bool, h: Hit, hint: &'static str) {
    let hover = active && hit(ui, r, action(h), hint);
    let b = Rect::new(r.x, r.cy() - 7., 14., 14.);
    ui.c.fill_rrect(
        b,
        3.,
        if on && active {
            ui.t.accent
        } else {
            ui.t.sunken
        },
    );
    ui.c.stroke_rrect(
        b,
        3.,
        1.,
        if hover {
            ui.t.accent
        } else {
            ui.t.toolbar_edge
        },
    );
    if on {
        kit::tick(ui.c, b, if active { ui.t.sunken } else { ui.t.text_dim });
    }
    label(
        ui,
        Rect::new(r.x + 21., r.y + 2., (r.w - 21.).max(0.), r.h - 2.),
        13,
        text,
        !active,
    );
}

fn press(
    ui: &mut Ui,
    r: Rect,
    text: &str,
    h: DHit,
    enabled: bool,
    primary: bool,
    hint: &'static str,
) {
    let hover = enabled && hit(ui, r, h.clone(), hint);
    let down = enabled && ui.down(r, &Action::Dlg(h));
    button(ui, r, text, primary && enabled, hover, down, false);
    if !enabled {
        ui.veil(r, ui.t.sunken.with_alpha(105));
    }
}

fn category_icon(category: Category) -> Icon {
    match category {
        Category::Mixer => Icon::Mixer,
        Category::Channels => Icon::ChannelRack,
        Category::Patterns => Icon::PianoRoll,
        Category::Arrangements => Icon::Playlist,
        Category::Automation => Icon::PianoRoll,
    }
}

fn rows(ui: &mut Ui, r: Rect, f: &Form, category: Category) {
    card(ui, r);
    let index = category as usize;
    let items = f
        .source
        .as_ref()
        .map_or(&[][..], |s| s.entries[index].as_slice());
    let requested = &f.selected[index];
    let automatic = f.included[index].difference(requested).count();
    let enabled = !items.is_empty();
    let title = Rect::new(r.x + PAD, r.y + 9., r.w - 2. * PAD, 20.);
    check(
        ui,
        title,
        category.label(),
        !requested.is_empty(),
        enabled,
        Hit::All(category, requested.is_empty()),
        "Toggle the whole category",
    );
    let status = if automatic == 0 {
        format!("{} / {} selected", requested.len(), items.len())
    } else {
        format!("{} selected · {} required", requested.len(), automatic)
    };
    label(
        ui,
        Rect::new(title.x + 21., title.y + 20., title.w - 21., 16.),
        11,
        &status,
        true,
    );

    let glyph_size = 34.;
    icons::draw(
        ui.c,
        category_icon(category),
        Rect::new(r.x + PAD, r.y + 56., glyph_size, glyph_size),
        ui.t.accent,
    );
    let list_x = r.x + 51.;
    let list = Rect::new(
        list_x,
        r.y + 49.,
        r.right() - PAD - list_x,
        (r.h - 89.).max(22.),
    );
    let visible = ((list.h - 4.) / ROW).floor().max(1.) as usize;
    let max = items.len().saturating_sub(visible);
    let offset = f.scroll[index].min(max);
    ui.c.fill_rrect(list, 4., ui.t.sunken);
    hit(
        ui,
        list,
        action(Hit::List(category, max)),
        "Scroll the import list",
    );
    if items.is_empty() {
        label(ui, list.inset(6.), 12, "No items", true);
    }
    for (n, item) in items.iter().skip(offset).take(visible).enumerate() {
        let row = Rect::new(list.x + 6., list.y + 2. + ROW * n as f32, list.w - 22., ROW);
        let explicit = requested.contains(&item.id);
        let required = !explicit && f.included[index].contains(&item.id);
        check(
            ui,
            row,
            &item.name,
            explicit || required,
            !required,
            Hit::Item(category, item.id),
            "Select an item from the source project",
        );
    }
    if max > 0 {
        let rail = Rect::new(list.right() - 12., list.y + 3., 9., list.h - 6.);
        let thumb = (rail.h * visible as f32 / items.len() as f32).clamp(12., rail.h);
        let top = rail.y + (rail.h - thumb) * offset as f32 / max as f32;
        ui.c.fill_rrect(rail, 3., ui.t.button);
        let thumb = Rect::new(rail.x, top, rail.w, thumb);
        let hot = hit(
            ui,
            rail,
            action(Hit::Scroll(category, rail, thumb, max)),
            "Drag to scroll the list",
        );
        ui.c.fill_rrect(thumb, 3., if hot { ui.t.accent } else { ui.t.text_dim });
    }
    let bar = Rect::new(list.x, r.bottom() - 33., list.w, 24.);
    let half = (bar.w - 6.) / 2.;
    press(
        ui,
        Rect::new(bar.x, bar.y, half, bar.h),
        "Select All",
        action(Hit::All(category, true)),
        enabled,
        false,
        "Select every item",
    );
    press(
        ui,
        Rect::new(bar.x + half + 6., bar.y, half, bar.h),
        "Deselect All",
        action(Hit::All(category, false)),
        enabled,
        false,
        "Clear explicit selections",
    );
}

fn routing(ui: &mut Ui, r: Rect, f: &Form) {
    card(ui, r);
    check(
        ui,
        Rect::new(r.x + PAD, r.y + 9., r.w - 2. * PAD, 20.),
        "Mixer Routing",
        f.options.routing,
        true,
        Hit::Routing,
        "Include sends and channel output assignments",
    );
    label(
        ui,
        Rect::new(r.x + PAD, r.y + 42., r.w - 2. * PAD, 18.),
        12,
        "Preserve sends and sidechains",
        false,
    );
    label(
        ui,
        Rect::new(r.x + PAD, r.y + 59., r.w - 2. * PAD, 18.),
        12,
        "between imported Mixer inserts.",
        true,
    );
    icons::draw(
        ui.c,
        Icon::Mixer,
        Rect::new(r.x + PAD, r.y + 90., 40., 40.),
        ui.t.accent,
    );
    let x = r.x + 59.;
    for (i, end) in [r.cx() + 16., r.right() - 21.].into_iter().enumerate() {
        let y = r.y + 101. + i as f32 * 15.;
        let ink = if f.options.routing {
            ui.t.accent
        } else {
            ui.t.text_dim
        };
        ui.c.line(x, y, end, y, 1.5, ink);
        ui.c.fill_rrect(Rect::new(end - 3., y - 3., 6., 6.), 3., ink);
    }
}

fn preview(ui: &mut Ui, r: Rect, f: &Form) {
    card(ui, r);
    label(ui, r.inset(PAD), 16, "Import Preview", false);
    let mut y = r.y + 43.;
    let total: usize = f.included.iter().map(|set| set.len()).sum();
    for category in Category::ALL {
        let count = f.included[category as usize].len();
        icons::draw(
            ui.c,
            category_icon(category),
            Rect::new(r.x + PAD, y, 20., 20.),
            if count > 0 {
                ui.t.accent
            } else {
                ui.t.text_dim
            },
        );
        label(
            ui,
            Rect::new(r.x + 37., y + 1., r.w - 47., 20.),
            12,
            &format!("{count} {}", category.label()),
            count == 0,
        );
        y += 33.;
    }
    label(
        ui,
        Rect::new(r.x + PAD, y + 1., r.w - 2. * PAD, 19.),
        12,
        if f.options.routing && f.ready() {
            "Mixer routing included"
        } else {
            "Mixer routing off or empty"
        },
        true,
    );
    y += 29.;
    ui.c.fill_rect(
        Rect::new(r.x + PAD, y, r.w - 2. * PAD, 1.),
        ui.t.toolbar_edge,
    );
    label(
        ui,
        Rect::new(r.x + PAD, y + 9., r.w - 2. * PAD, 21.),
        14,
        &format!("{total} items"),
        false,
    );
    if f.included
        .iter()
        .zip(&f.selected)
        .any(|(all, chosen)| all != chosen)
    {
        label(
            ui,
            Rect::new(r.x + PAD, y + 35., r.w - 2. * PAD, 18.),
            11,
            "Includes required items.",
            true,
        );
    }
    let target = if f.options.append {
        "Add on unused Playlist rows"
    } else {
        "Create separate arrangements"
    };
    label(
        ui,
        Rect::new(r.x + PAD, r.bottom() - 26., r.w - 2. * PAD, 18.),
        11,
        target,
        true,
    );
}

pub(super) fn paint(ui: &mut Ui, s: &State, modal: &Modal, f: &Form) {
    let w = (s.screen.0 - 20.).clamp(760., 1260.);
    let h = (s.screen.1 - 20.).clamp(550., 750.);
    let r = place(s, modal, w, h);
    frame(ui, r, TITLE);
    let left = r.x + 12.;
    let content_w = r.w - 24.;
    let source_y = r.y + 35.;
    label(
        ui,
        Rect::new(left, source_y + 6., 112., 24.),
        14,
        "Source Project",
        false,
    );
    let field = Rect::new(left + 115., source_y, content_w - 224., 29.);
    let source_name = f
        .source
        .as_ref()
        .map(|s| crate::project_merge::basename(&s.path))
        .unwrap_or_else(|| "Choose an AQUILA or FL Studio project".into());
    ui.c.fill_rrect(field, 4., ui.t.sunken);
    label(
        ui,
        Rect::new(field.x + 9., field.y + 5., field.w - 18., 20.),
        13,
        &source_name,
        f.source.is_none(),
    );
    hit(
        ui,
        field,
        action(Hit::Browse),
        "Browse for the source project",
    );
    press(
        ui,
        Rect::new(field.right() + 10., source_y, 99., 29.),
        "Browse...",
        action(Hit::Browse),
        true,
        false,
        "Choose the source project",
    );
    if let Some(source) = &f.source {
        let version = if source.project.saved_by.is_empty() {
            "Project"
        } else {
            &source.project.saved_by
        };
        label(
            ui,
            Rect::new(field.x, field.bottom() + 3., field.w, 18.),
            11,
            &format!(
                "{version}   ·   {:.2} BPM   ·   {} patterns   ·   {} Mixer inserts",
                source.project.tempo.unwrap_or(130.),
                source.entries[2].len(),
                source.entries[0].len().saturating_sub(1)
            ),
            true,
        );
    }
    let y = source_y + 73.;
    let preview_w = (content_w * 0.19).clamp(155., 224.);
    let cards_w = content_w - preview_w - 8.;
    let bottom = r.bottom() - 57.;
    let options_h = 94.;
    let cards_h = bottom - options_h - 8. - y;
    let cell_w = (cards_w - 16.) / 3.;
    let cell_h = (cards_h - 8.) / 2.;
    label(
        ui,
        Rect::new(left, y - 24., cards_w, 22.),
        14,
        "Select what to import",
        false,
    );
    for (i, category) in Category::ALL.into_iter().enumerate() {
        rows(
            ui,
            Rect::new(
                left + (i % 3) as f32 * (cell_w + 8.),
                y + (i / 3) as f32 * (cell_h + 8.),
                cell_w,
                cell_h,
            ),
            f,
            category,
        );
    }
    routing(
        ui,
        Rect::new(left + 2. * (cell_w + 8.), y + cell_h + 8., cell_w, cell_h),
        f,
    );
    preview(
        ui,
        Rect::new(left + cards_w + 8., y, preview_w, bottom - y),
        f,
    );

    let options = Rect::new(left, bottom - options_h, cards_w, options_h);
    card(ui, options);
    label(ui, options.inset(PAD), 13, "Additional Options", false);
    let half = (options.w - 2. * PAD) / 2.;
    for (i, (key, caption, hint_text)) in [
        (
            OptionKey::Reuse,
            "Reuse identical channels",
            "Only reuse exact matches without independent control links",
        ),
        (
            OptionKey::Append,
            "Merge into current Playlist",
            "Add tracks below existing content at their original timeline positions",
        ),
        (
            OptionKey::Timing,
            "Replace tempo and time signature",
            "Use the source project's tempo and time signature",
        ),
        (
            OptionKey::Effects,
            "Import FX and plugin settings",
            "Copy Mixer effect slots and their saved states",
        ),
        (
            OptionKey::Samples,
            "Copy imported sample files",
            "Copy available media to the destination's sample folder",
        ),
        (
            OptionKey::Reveal,
            "Open imported Playlist",
            "Show the imported arrangement when the merge finishes",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let row = Rect::new(
            options.x + PAD + (i / 3) as f32 * half,
            options.y + 28. + (i % 3) as f32 * 19.,
            half,
            19.,
        );
        check(
            ui,
            row,
            caption,
            f.options.value(key),
            true,
            Hit::Option(key),
            hint_text,
        );
    }
    let cancel = Rect::new(r.right() - 104., r.bottom() - 42., 92., 30.);
    let merge = Rect::new(cancel.x - 156., cancel.y, 147., cancel.h);
    if let Some(warning) = &f.warning {
        let hint = Rect::new(
            left,
            cancel.y,
            (merge.x - left - 12.).max(0.),
            cancel.h + 3.,
        );
        label(ui, hint, 12, warning, false);
        ui.hit(hint, Action::Swallow, warning.clone());
    }
    press(
        ui,
        merge,
        "Import & Merge",
        DHit::Form(FHit::Main),
        f.ready(),
        true,
        "Merge the selected items into the current project",
    );
    press(
        ui,
        cancel,
        "Cancel",
        DHit::Cancel,
        true,
        false,
        "Close without merging",
    );
}
