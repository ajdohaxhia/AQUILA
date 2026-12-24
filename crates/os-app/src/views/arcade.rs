// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The ML Arcade gallery uses full, uncropped screenshots of the original editors.
use super::dialog::{button, field, frame, hit, place};
use crate::{
    app::{State, Ui},
    arcade::{Browser, Command},
    dialog::{DHit, Modal},
};
use os_ui::{Canvas, Font, Rect, Sprite};
use std::cell::RefCell;
use std::collections::BTreeMap;

const GAP: f32 = 12.;

thread_local! {
    static SCREENSHOTS: RefCell<BTreeMap<&'static str, Option<Sprite>>> = RefCell::new(BTreeMap::new());
}

#[inline(never)]
fn screenshot(id: &str) -> Option<&'static [u8]> {
    Some(match id {
        "swtd.ba-55-vst" => include_bytes!("../../assets/arcade/swtd.ba-55-vst.png"),
        "swtd.oberbuergermeister" => {
            include_bytes!("../../assets/arcade/swtd.oberbuergermeister.png")
        }
        "swtd.doppelkopf" => include_bytes!("../../assets/arcade/swtd.doppelkopf.png"),
        "swtd.brutkasten" => include_bytes!("../../assets/arcade/swtd.brutkasten.png"),
        "swtd.ponyhof" => include_bytes!("../../assets/arcade/swtd.ponyhof.png"),
        "swtd.stablo9000" => include_bytes!("../../assets/arcade/swtd.stablo9000.png"),
        "swtd.gelenkbusfahrer" => include_bytes!("../../assets/arcade/swtd.gelenkbusfahrer.png"),
        "swtd.fr4nky" => include_bytes!("../../assets/arcade/swtd.fr4nky.png"),
        "swtd.matratze" => include_bytes!("../../assets/arcade/swtd.matratze.png"),
        "swtd.problem-6-vst" => include_bytes!("../../assets/arcade/swtd.problem-6-vst.png"),
        "swtd.cruise" => include_bytes!("../../assets/arcade/swtd.cruise.png"),
        "swtd.solarium-23a" => include_bytes!("../../assets/arcade/swtd.solarium-23a.png"),
        "swtd.sauna" => include_bytes!("../../assets/arcade/swtd.sauna.png"),
        "swtd.drohne" => include_bytes!("../../assets/arcade/swtd.drohne.png"),
        "swtd.holzweg" => include_bytes!("../../assets/arcade/swtd.holzweg.png"),
        "swtd.u-boot" => include_bytes!("../../assets/arcade/swtd.u-boot.png"),
        "swtd.suedpol-1a" => include_bytes!("../../assets/arcade/swtd.suedpol-1a.png"),
        "swtd.reeves" => include_bytes!("../../assets/arcade/swtd.reeves.png"),
        "swtd.fake5" => include_bytes!("../../assets/arcade/swtd.fake5.png"),
        "swtd.peek" => include_bytes!("../../assets/arcade/swtd.peek.png"),
        "swtd.gala_sh-1t" => include_bytes!("../../assets/arcade/swtd.gala_sh-1t.png"),
        "swtd.holymoly" => include_bytes!("../../assets/arcade/swtd.holymoly.png"),
        "swtd.treegone" => include_bytes!("../../assets/arcade/swtd.treegone.png"),
        "swtd.hydrate" => include_bytes!("../../assets/arcade/swtd.hydrate.png"),
        "swtd.hartermist" => include_bytes!("../../assets/arcade/swtd.hartermist.png"),
        "swtd.konsequent-37" => include_bytes!("../../assets/arcade/swtd.konsequent-37.png"),
        "swtd.ulis-dmna" => include_bytes!("../../assets/arcade/swtd.ulis-dmna.png"),
        "swtd.fikh-st" => include_bytes!("../../assets/arcade/swtd.fikh-st.png"),
        "swtd.jd-nein" => include_bytes!("../../assets/arcade/swtd.jd-nein.png"),
        "swtd.dr34mless" => include_bytes!("../../assets/arcade/swtd.dr34mless.png"),
        "swtd.schultz" => include_bytes!("../../assets/arcade/swtd.schultz.png"),
        "swtd.problem-10" => include_bytes!("../../assets/arcade/swtd.problem-10.png"),
        "swtd.problem-12" => include_bytes!("../../assets/arcade/swtd.problem-12.png"),
        "swtd.unfassbar-m" => include_bytes!("../../assets/arcade/swtd.unfassbar-m.png"),
        "swtd.super-gemein" => include_bytes!("../../assets/arcade/swtd.super-gemein.png"),
        "swtd.superlova" => include_bytes!("../../assets/arcade/swtd.superlova.png"),
        "swtd.kirre" => include_bytes!("../../assets/arcade/swtd.kirre.png"),
        "swtd.yr-1998" => include_bytes!("../../assets/arcade/swtd.yr-1998.png"),
        "swtd.oase" => include_bytes!("../../assets/arcade/swtd.oase.png"),
        _ => return None,
    })
}

pub(crate) fn verify_thumbnails() {
    let catalogue = ml_arcade::catalogue();
    for synth in catalogue {
        let sprite = screenshot(&synth.id).and_then(Sprite::png)
            .unwrap_or_else(|| panic!("Missing or unreadable ML Arcade thumbnail for {}", synth.id));
        let (width, height) = sprite.dimensions();
        assert!(width > 0 && height > 0, "Empty ML Arcade thumbnail for {}", synth.id);
    }
    println!("Verified all {} ML Arcade thumbnails", catalogue.len());
}

fn editor_thumbnail(canvas: &mut Canvas, r: Rect, id: &'static str) {
    SCREENSHOTS.with_borrow_mut(|cache| {
        if let Some(sprite) = cache
            .entry(id)
            .or_insert_with(|| screenshot(id).and_then(Sprite::png))
        {
            let (w, h) = sprite.dimensions();
            let scale = (r.w / w as f32).min(r.h / h as f32);
            let (w, h) = (w as f32 * scale, h as f32 * scale);
            canvas.sprite(Rect::new(r.cx() - w / 2., r.cy() - h / 2., w, h), sprite);
        }
    });
}

pub(super) fn paint(ui: &mut Ui, state: &State, modal: &Modal, browser: &Browser) {
    let width = (state.screen.0 - 20.).clamp(1., 1100.);
    let height = (state.screen.1 - 20.).clamp(1., 780.);
    let r = place(state, modal, width, height);
    frame(ui, r, ml_arcade::NAME);
    let t = ui.t;
    let aero = ui.c.fl_aero;
    let surface = Rect::new(r.x + 5., r.y + 28., r.w - 10., r.h - 33.);
    if aero {
        os_ui::aero::glass(ui.c, surface, os_ui::aero::ICE, 8.);
    } else {
        ui.c.fill_rect_gradient(surface, t.s(0x2a303b), t.s(0x20242d), 8.);
    }

    let x = r.x + 17.;
    let right = r.right() - 17.;
    let search = Rect::new(x, r.y + 41., ((right - x) * 0.64).min(386.), 31.);
    field(
        ui,
        search,
        &browser.search,
        browser.search_focus,
        DHit::Arcade(Command::Search),
        "Search by ML name or original synth name",
    );
    if browser.search.is_empty() {
        let font = Font::new(14);
        let y = search.cy() - ui.c.line_height(font) / 2.;
        ui.c.text_clip(
            font,
            search.x + 10.,
            y,
            search.w - 20.,
            t.text_dim,
            "Search instruments",
        );
    }
    let entries: Vec<_> = browser.entries().collect();
    let count = if entries.len() == ml_arcade::catalogue().len() {
        format!("{} instruments", entries.len())
    } else {
        format!(
            "{} of {} instruments",
            entries.len(),
            ml_arcade::catalogue().len()
        )
    };
    let count_font = Font::new(13);
    let count_w = ui.c.text_width(count_font, &count);
    ui.c.text_center(
        count_font,
        Rect::new(
            (right - count_w - 8.).max(search.right() + 8.),
            search.y,
            count_w + 8.,
            search.h,
        ),
        t.text_dim,
        &count,
    );

    let footer = Rect::new(x, r.bottom() - 67., right - x, 53.);
    let top = search.bottom() + 14.;
    let grid = Rect::new(x, top, right - x, (footer.y - top - 12.).max(1.));
    let columns = ((grid.w + GAP) / 183.).floor().clamp(1., 6.) as usize;
    let tile_w = (grid.w + GAP) / columns as f32 - GAP;
    let preferred_h = (tile_w * 0.62 + 22.).clamp(90., 155.);
    let rows = ((grid.h + GAP) / (preferred_h + GAP)).floor().max(1.) as usize;
    let tile_h = ((grid.h + GAP) / rows as f32 - GAP).min(172.);
    let visible = browser.visible_rows(columns, rows, entries.len());

    if entries.is_empty() {
        ui.c.text_center(Font::new(18), grid, t.text_dim, "No matching instruments");
    }
    for (index, synth) in entries[visible.clone()].iter().enumerate() {
        let tile = Rect::new(
            grid.x + (index % columns) as f32 * (tile_w + GAP),
            grid.y + (index / columns) as f32 * (tile_h + GAP),
            tile_w,
            tile_h,
        );
        let id = synth.id.as_str();
        let selected = browser.selected == Some(id);
        let installed = browser.installed.contains(id);
        let loaded = browser.playing && browser.current.is_some_and(|active| active.id == synth.id);
        let hot = hit(
            ui,
            tile,
            DHit::Arcade(Command::Tile(id)),
            "Double-click to load and open the synth",
        );
        let base = if aero {
            os_ui::aero::ICE
        } else {
            t.s(0x303642)
        };
        let face = if selected {
            base.mix(t.accent, 0.25)
        } else if hot {
            base.mix(t.accent, 0.12)
        } else {
            base
        };
        let edge = if selected {
            t.accent
        } else if hot {
            t.accent.mix(base, 0.4)
        } else {
            t.s(0x414955)
        };
        if aero {
            os_ui::aero::glass(ui.c, tile, face, 8.);
        } else {
            ui.c.fill_rect_gradient(tile, face, face.mix(t.s(0x151821), 0.24), 8.);
        }
        let well = Rect::new(
            tile.x + 6.,
            tile.y + 6.,
            tile.w - 12.,
            (tile.h - 34.).max(1.),
        );
        ui.c.fill_rrect(well, 5., t.s(0x141820));
        editor_thumbnail(ui.c, well.inset(3.), id);
        let label = Font::new(15);
        let label_y = tile.bottom() - 14. - ui.c.line_height(label) / 2.;
        ui.c.text_clip(
            label,
            tile.x + 10.,
            label_y,
            tile.w - 28.,
            t.text,
            &synth.ml_name,
        );
        if loaded || !installed {
            let dot = if loaded { t.accent } else { t.text_dim };
            ui.c.fill_circle(
                tile.right() - 12.,
                tile.bottom() - 14.,
                if loaded { 3.5 } else { 2.5 },
                dot,
            );
        }
        ui.c.stroke_rrect(tile, 8., if selected { 2. } else { 1. }, edge);
    }

    let footer_face = if aero {
        os_ui::aero::ICE
    } else {
        t.s(0x2a303b)
    };
    ui.c.fill_rrect(footer, 7., footer_face);
    let activate = Rect::new(footer.right() - 126., footer.cy() - 16., 114., 32.);
    let prev = Rect::new(activate.x - 78., activate.y, 30., 32.);
    let next = Rect::new(prev.right() + 5., prev.y, prev.w, prev.h);
    for (button_rect, delta, label, enabled) in [
        (prev, -1, "‹", visible.start > 0),
        (next, 1, "›", visible.end < entries.len()),
    ] {
        if enabled {
            let hot = hit(
                ui,
                button_rect,
                DHit::Arcade(Command::Page(delta)),
                "Browse more instruments",
            );
            button(ui, button_rect, label, false, hot, false, false);
        } else {
            ui.c.text_center(
                Font::new(19),
                button_rect,
                t.text_dim.with_alpha(105),
                label,
            );
        }
    }

    let Some(synth) = browser.selected.and_then(ml_arcade::find) else {
        return;
    };
    let available = browser.installed.contains(synth.id.as_str());
    let playing = browser.playing && browser.current.is_some_and(|active| active.id == synth.id);
    let label_x = footer.x + 12.;
    let label_w = (prev.x - label_x - 8.).max(1.);
    let name = if playing {
        format!("{} · Loaded", synth.ml_name)
    } else {
        synth.ml_name.clone()
    };
    ui.c.text_clip(
        Font::new(15),
        label_x,
        footer.y + 8.,
        label_w,
        t.text,
        &name,
    );
    let credit = format!("{} · SWTD Audio", synth.upstream_name);
    let status = if let Some(message) = &browser.message {
        message
    } else if !available {
        "Original VST3 is missing"
    } else {
        &credit
    };
    ui.c.text_clip(
        Font::new(12),
        label_x,
        footer.y + 30.,
        label_w,
        t.text_dim,
        status,
    );
    if available || playing {
        let hot = hit(
            ui,
            activate,
            DHit::Arcade(Command::Activate),
            "Load and open the synth (Enter)",
        );
        button(ui, activate, "Open synth", true, hot, false, false);
    } else {
        ui.c.text_center(Font::new(13), activate, t.text_dim, "Unavailable");
    }
}
