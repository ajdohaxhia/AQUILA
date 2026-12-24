// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{ROLES, Form, Hit, packs, workspace::button};
use crate::app::Ui;
use os_ui::{Font, Rect};

pub const ROWS: usize = 7;
pub fn visible(pack: usize) -> bool {
    !packs::PACKS[pack].is_versilian()
        || crate::workspace_visibility::shown(packs::VERSILIAN_STRINGS)
}

pub fn archives() -> Vec<usize> {
    packs::archives().into_iter().filter(|&i| visible(i)).collect()
}

pub fn pending(core_only: bool) -> Vec<usize> {
    archives()
        .into_iter()
        .filter(|&i| {
            let p = &packs::PACKS[i];
            (!core_only || p.core) && !p.installed()
        })
        .collect()
}
fn marker() -> Option<std::path::PathBuf> {
    os_paths::user_dir().map(|p| p.join("Settings").join("arranger-library-v1.seen"))
}
pub fn first_open() -> bool {
    marker().is_some_and(|p| !p.is_file()) && !pending(true).is_empty()
}
pub fn remember() -> Result<(), String> {
    if let Some(path) = marker() {
        std::fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| std::fs::write(path, b"1"))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub fn midi_archive() -> Result<std::path::PathBuf, String> {
    use std::io::Write;
    let dir = os_paths::user_file("Libraries").ok_or("Profile library folder is unavailable")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("ML Arranger Rhythm MIDI v1.zip");
    if !path.is_file() {
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        tmp.write_all(super::performance::RHYTHMS)
            .map_err(|e| e.to_string())?;
        if let Err(e) = tmp.persist_noclobber(&path)
            && !path.is_file()
        {
            return Err(e.to_string());
        }
    }
    Ok(path)
}
pub fn statuses() -> Vec<String> {
    (0..packs::PACKS.len()).map(packs::status).collect()
}
fn bytes(f: &Form, ids: &[usize], core_only: bool) -> String {
    let n: u64 = ids
        .iter()
        .filter(|&&i| f.pack_status[i] != "Installed" && (!core_only || packs::PACKS[i].core))
        .map(|&i| packs::PACKS[i].size)
        .sum();
    if n >= 1_000_000_000 {
        format!("{:.2} GB", n as f64 / 1e9)
    } else {
        format!("{:.1} MB", n as f64 / 1e6)
    }
}
pub fn paint(ui: &mut Ui, area: Rect, f: &Form) {
    let r = Rect::new(area.x + 18., area.y + 32., area.w - 36., area.h - 46.);
    let grid = |x: f32, y: f32, w: f32, h: f32| {
        Rect::new(r.x + x * r.w, r.y + y * r.h, w * r.w - 5., h * r.h - 4.)
    };
    let heading = if f.welcome {
        "Set up your Arranger sound library"
    } else {
        "Studio sounds"
    };
    ui.c.text(Font::new(19).bold(), r.x, r.y + 6., ui.t.text, heading);
    let sub = if f.welcome {
        "Add sampled drums, bass, guitars and keys. The bundled instruments and grooves are ready to play."
    } else {
        "Choose instrument packs to install. Switch patches from the player’s Instrument menu."
    };
    ui.c.text_clip(Font::new(13), r.x, r.y + 32., r.w, ui.t.text, sub);
    let archives = archives();
    if f.welcome {
        button(
            ui,
            grid(0., 0.31, 1., 0.12),
            &format!("Install Core Library · {}", bytes(f, &archives, true)),
            Hit::PackCore,
            true,
        );
        button(
            ui,
            grid(0., 0.46, 1., 0.12),
            "Choose Packs",
            Hit::SoundsPage,
            false,
        );
        button(
            ui,
            grid(0., 0.61, 1., 0.12),
            "Not Now · Use bundled sounds",
            Hit::PackLater,
            false,
        );
        return;
    }
    let last = archives.len().saturating_sub(ROWS);
    let page = f.pack_page.min(last);
    let list = super::workspace::scroll_list(ui,grid(0.,0.14,1.,0.574),super::ScrollList::Packs,page,ROWS,archives.len());
    for (j, &i) in archives.iter().skip(page).take(ROWS).enumerate() {
        let p = &packs::PACKS[i];
        let names = packs::PACKS
            .iter()
            .filter(|other| other.file == p.file)
            .map(|p| p.name)
            .collect::<Vec<_>>()
            .join(" / ");
        let y = 0.14 + j as f32 * 0.082;
        let selected = f.checked.contains(&i);
        button(
            ui,
            grid(0., y, 0.68, 0.077),
            &format!("{}  {} · {names}", if selected { "✓" } else { "□" }, p.role),
            Hit::PackCheck(i),
            selected,
        );
        button(
            ui,
            { let b=grid(0.68,y,0.32,0.077); Rect::new(b.x,b.y,(list.right()-b.x).max(1.),b.h) },
            &f.pack_status[i],
            Hit::PackDownload(i),
            false,
        );
    }
    button(
        ui,
        grid(0.32, 0.73, 0.28, 0.07),
        "Show original MIDI archive",
        Hit::OriginalMidi,
        false,
    );
    button(
        ui,
        grid(0.60, 0.73, 0.40, 0.07),
        &format!("Install All · {}", bytes(f, &archives, false)),
        Hit::PackAll,
        false,
    );
    button(
        ui,
        grid(0.56, 0., 0.44, 0.08),
        &format!("← Back to {} · {}", ROLES[f.edit_role], f.section_label()),
        Hit::Home,
        false,
    );
    button(
        ui,
        grid(0.25, 0.84, 0.32, 0.095),
        "Preview bundled sounds",
        Hit::BundledPreview,
        false,
    );
    button(
        ui,
        grid(0.57, 0.84, 0.43, 0.095),
        &format!("Install selected · {}", bytes(f, &f.checked, false)),
        Hit::PackInstall,
        true,
    );
    ui.c.text_clip(
        Font::new(12),
        r.x,
        r.bottom() - 14.,
        r.w,
        ui.t.text,
        &f.message,
    );
}
