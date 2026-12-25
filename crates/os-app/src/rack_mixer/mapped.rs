// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Native controls for a real insert effect. No additional DSP or parameter copies.
use super::{Command, VIEW, item, slot};
use crate::{
    app::{Action, App, State, Ui},
    mixer, params,
    playlist::{PItem, Popup},
    plugins::fx_key,
};
use os_model::StripMapping;
use os_ui::{Font, Rect};
use sha2::{Digest, Sha256};

pub const VISIBILITY: &str = "visible_mixer-mapped-channel-strip";
const ROWS: [(&str, [&str; 3]); 8] = [
    ("INPUT", ["Gain", "HPF", "LPF"]),
    ("HIGH", ["Freq", "Gain", "Q"]),
    ("HIGH MID", ["Freq", "Gain", "Q"]),
    ("LOW MID", ["Freq", "Gain", "Q"]),
    ("LOW", ["Freq", "Gain", "Q"]),
    ("COMP", ["Thresh", "Ratio", "Attack"]),
    ("DYNAMICS", ["Release", "Makeup", "Gate"]),
    ("OUTPUT", ["Drive", "Mix", "Gain"]),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Load(usize),
    Existing(u8),
    Control(usize),
    Assign(usize, Option<u32>),
    Save,
    Recall,
    Clear,
    Page(usize),
}
fn menu_item(n: u16, label: impl Into<std::borrow::Cow<'static, str>>, op: Op) -> PItem {
    item(label, Command::Mapped(n, op))
}
pub fn get(s: &State, n: u16) -> Option<&StripMapping> {
    mixer::track(s, n)?.rack_strip.as_ref()?.mapping.as_ref()
}
fn pref(uid: &str) -> String {
    format!("mapped_strip_v1_{:x}", Sha256::digest(uid.as_bytes()))
}
fn saved(uid: &str) -> Option<StripMapping> {
    let m: StripMapping = serde_json::from_str(&crate::prefs::text(&pref(uid))?).ok()?;
    (m.uid == uid).then_some(m)
}
fn initial(uid: String) -> StripMapping {
    saved(&uid).unwrap_or(StripMapping {
        uid,
        ids: [None; 24],
    })
}
fn defaults(n: u16, map: &StripMapping) -> Vec<PItem> {
    let mut v = vec![menu_item(n, "Save mapping as plug-in default", Op::Save)];
    if saved(&map.uid).is_some() {
        v.push(menu_item(n, "Load saved mapping", Op::Recall));
    }
    if map.ids.iter().any(Option::is_some) {
        v.push(menu_item(n, "Clear mappings on this insert", Op::Clear));
    }
    v
}
pub(super) fn add_menu(s: &State, n: u16, v: &mut Vec<PItem>) {
    let mut groups = std::collections::BTreeMap::<String, Vec<PItem>>::new();
    for fx in &s.plugdb.lists.fx {
        if !crate::workspace_visibility::shown(super::LINK_VISIBILITY)
            && super::is_ssl_link(&fx.name, &fx.vendor, fx.format)
        {
            continue;
        }
        let vendor = if fx.vendor.is_empty() {
            "Other".into()
        } else {
            fx.vendor.clone()
        };
        groups
            .entry(vendor)
            .or_default()
            .push(menu_item(n, fx.label.clone(), Op::Load(fx.index)));
    }
    let existing: Vec<_> = (0..64)
        .filter(|k| super::eligible_slot(s, n, *k))
        .filter(|&k| slot(s, n) != Some(k) || get(s, n).is_none())
        .map(|k| {
            menu_item(
                n,
                format!(
                    "{} · {}",
                    k + 1,
                    mixer::slot_name(s, n, k).unwrap_or_default()
                ),
                Op::Existing(k),
            )
        })
        .collect();
    let mut choices = Vec::new();
    if !existing.is_empty() {
        choices.push(PItem::sub("From this insert", existing));
    }
    choices.extend(groups.into_iter().map(|(name, fx)| PItem::sub(name, fx)));
    if choices.is_empty() {
        choices.push(PItem::head("Scan effects or add a plug-in first"));
    }
    v.push(PItem::sub("Load mapped channel strip", choices));
    if let Some(map) = get(s, n) {
        v.extend(defaults(n, map));
    } else if let Some(k) = slot(s, n) {
        v.push(menu_item(
            n,
            "Map this strip to native knobs",
            Op::Existing(k),
        ));
    }
}

fn writable(e: &params::Entry) -> bool {
    !e.hidden && !e.read_only && e.id != u32::MAX
}
pub(super) fn check(app: &App, t: u16, k: u8) -> Result<(), String> {
    let host = app
        .plugins
        .hosted
        .get(&fx_key(t, k))
        .ok_or("Wait for this effect to load.")?;
    let p = host.plugin.lock().map_err(|_| "Effect unavailable")?;
    if !(0..p.param_count()).any(|i| {
        p.param_info(i)
            .is_some_and(|e| !e.hidden && !e.read_only && e.id != u32::MAX)
    }) {
        return Err("This effect exposes no writable parameters. Use its original editor.".into());
    }
    Ok(())
}

pub(super) fn change(s: &mut State, n: u16, new: Option<StripMapping>) {
    let old = get(s, n).cloned();
    if old == new {
        return;
    }
    crate::history::record(
        s,
        "Channel strip mapping",
        crate::history::Snap::StripMap(n, old),
    );
    if let Some(h) = mixer::track_mut(s, n).and_then(|m| m.rack_strip.as_mut()) {
        h.mapping = new;
    }
}

fn bank<'a>(s: &'a State, n: u16, map: &StripMapping) -> Option<(usize, &'a params::List)> {
    let key = fx_key(n, slot(s, n)?);
    let list = s.params.lists.get(&key)?;
    (list.uid == map.uid).then_some((key, list))
}
fn resolve(s: &State, n: u16, i: usize) -> Option<(usize, usize)> {
    let map = get(s, n)?;
    let id = (*map.ids.get(i)?)?;
    let (key, list) = bank(s, n, map)?;
    Some((
        key,
        list.params.iter().position(|p| p.id == id && writable(p))?,
    ))
}
pub fn target(s: &State, a: &Action) -> Option<(usize, usize)> {
    if let Action::RackStrip(Command::Mapped(n, Op::Control(i))) = a {
        resolve(s, *n, *i)
    } else {
        None
    }
}

fn picker(app: &mut App, n: u16, i: usize) {
    let s = &app.state;
    let Some(map) = get(s, n).filter(|m| i < m.ids.len()) else {
        return;
    };
    let Some((key, list)) = bank(s, n, map) else {
        return;
    };
    let (section, labels) = ROWS[i / 3];
    let mut v = vec![PItem::head(format!("{} · {}", section, labels[i % 3]))];
    if let Some((_, index)) = resolve(s, n, i) {
        v.push(PItem::head(format!(
            "Linked to {}",
            list.params[index].name
        )));
        if let Some(p) = params::param_menu(s, key, index, app.mouse.0, app.mouse.1) {
            v.push(PItem::sub("Parameter options", p.items));
        }
    }
    if map.ids[i].is_some() {
        v.push(menu_item(n, "Unlink this knob", Op::Assign(i, None)));
    }
    if let Some(params::Tweak::Plugin { key: k, index }) = s.params.last.first()
        && *k == key
        && let Some(e) = list.params.get(*index).filter(|e| writable(e))
    {
        v.push(menu_item(
            n,
            format!("Link last touched · {}", e.name),
            Op::Assign(i, Some(e.id)),
        ));
    }
    // Keep virtual MIDI controllers available outside the effect's audio controls.
    let (midi, controls): (Vec<_>, Vec<_>) = list
        .params
        .iter()
        .enumerate()
        .filter(|(_, e)| writable(e))
        .partition(|(_, e)| e.name.starts_with("MIDI CC "));
    let pages = |entries: Vec<(usize, &params::Entry)>| {
        let mut groups = vec![];
        for (page, chunk) in entries.chunks(32).enumerate() {
            let items = chunk
                .iter()
                .map(|(idx, e)| {
                    menu_item(
                        n,
                        format!("{}  {}", idx + 1, e.name),
                        Op::Assign(i, Some(e.id)),
                    )
                    .mark(crate::playlist::Mark::Check(map.ids[i] == Some(e.id)))
                })
                .collect();
            if entries.len() <= 32 {
                groups = items;
            } else {
                let (_, label) = chunk[0];
                groups.push(PItem::sub(
                    format!(
                        "{}  {} – {}",
                        page + 1,
                        label.name,
                        chunk.last().unwrap().1.name
                    ),
                    items,
                ));
            }
        }
        groups
    };
    let mut groups = pages(controls);
    if !midi.is_empty() {
        groups.push(PItem::sub("MIDI controllers", pages(midi)));
    }
    v.push(PItem::sub("Link to parameter", groups));
    v.push(PItem::sep());
    v.extend(defaults(n, map));
    v.push(item("Open original plug-in window", Command::Open(n)));
    app.state.playlist.popup = Some(Popup {
        x: app.mouse.0,
        y: app.mouse.1,
        items: v,
        sub: None,
        scroll: [0; 2],
        cascade: vec![],
    });
    app.invalidate();
}
pub fn right_click(app: &mut App, c: &Command) {
    if mixer::view(&app.state) != VIEW {
        return;
    }
    match c {
        Command::Mapped(n, Op::Control(i)) if !mixer::locked(&app.state, *n) => picker(app, *n, *i),
        Command::Menu(n) | Command::Mapped(n, _) => {
            super::run(app, Command::Menu(*n));
        }
        _ => {}
    }
}

fn existing(app: &mut App, n: u16, k: u8) -> Result<String, String> {
    if !super::eligible_slot(&app.state, n, k) {
        return Err("Choose an existing insert effect.".into());
    }
    app.sync_effects();
    app.sync_wrapped();
    let key = fx_key(n, k);
    check(app, n, k)?;
    let uid = app
        .plugins
        .descriptor(key)
        .ok_or("Effect unavailable")?
        .uid();
    let map = initial(uid);
    if slot(&app.state, n) != Some(k) {
        let old = super::save(app, &[n])?;
        super::record(app, old);
        super::bind(&mut app.state, n, k);
        mixer::track_mut(&mut app.state, n)
            .unwrap()
            .rack_strip
            .as_mut()
            .unwrap()
            .mapping = Some(map);
    } else {
        if app
            .state
            .mixer
            .strip_edit
            .as_ref()
            .is_some_and(|e| e.track == n)
        {
            crate::strip_layout::cancel(&mut app.state);
        }
        change(&mut app.state, n, Some(map));
    }
    #[cfg(any(windows, target_os = "macos"))]
    app.editors.close_rack(key);
    #[cfg(plugin_windows)]
    app.editors.close_window(&mut app.state.session.plugins, key);
    app.params_tick();
    Ok("Right-click a knob to link a plug-in parameter.".into())
}
pub(super) fn run(app: &mut App, n: u16, op: Op) -> Option<String> {
    if n == 0 || mixer::view(&app.state) != VIEW || !crate::workspace_visibility::shown(VISIBILITY)
    {
        return None;
    }
    if mixer::locked(&app.state, n) {
        return Some(mixer::LOCK_MESSAGE.into());
    }
    app.invalidate();
    match op {
        Op::Control(i) => {
            if let Some((key, index)) = resolve(&app.state, n, i) {
                app.press_mapped_value(key, index);
            } else {
                picker(app, n, i);
            }
            return None;
        }
        Op::Page(page) => {
            app.state.mixer.mapped_page.insert(n, page.min(7));
            return None;
        }
        _ => {}
    }
    if app.state.rec.recording() || app.state.rec.audio {
        return Some("Stop recording before changing strip mappings.".into());
    }
    match op {
        Op::Load(index) => {
            let uid = app.plugins.effects.get(index)?.desc.uid();
            let result = super::choose(app, n, index, false, None, Some(initial(uid)));
            return super::report(app, n, result);
        }
        Op::Existing(k) => {
            let result = existing(app, n, k);
            return super::report(app, n, result);
        }
        _ => {}
    }
    let mut map = get(&app.state, n)?.clone();
    let (_, list) = bank(&app.state, n, &map)?;
    match op {
        Op::Save => {
            crate::prefs::set_text(&pref(&map.uid), &serde_json::to_string(&map).ok()?);
            return Some(
                "Saved default for this plug-in. Existing inserts keep their own mappings.".into(),
            );
        }
        Op::Recall => map = saved(&map.uid)?,
        Op::Clear => map.ids.fill(None),
        Op::Assign(i, id) => {
            if let Some(id) = id
                && !list.params.iter().any(|e| e.id == id && writable(e))
            {
                return Some("Parameter unavailable. Choose a new link.".into());
            }
            *map.ids.get_mut(i)? = id;
        }
        _ => return None,
    }
    change(&mut app.state, n, Some(map));
    None
}

pub(super) fn paint(ui: &mut Ui, s: &State, n: u16, r: Rect, map: &StripMapping) {
    let t = ui.t;
    ui.hit(
        r,
        Action::RackStrip(Command::Menu(n)),
        "Mapped channel strip options",
    );
    if !crate::workspace_visibility::shown(VISIBILITY) {
        ui.c.text_center(Font::new(10), r, t.text_dim, "Controls hidden");
        return;
    }
    if r.h < 44. {
        ui.c.text_center(Font::new(9), r, t.text_dim, "Expand mixer");
        return;
    }
    let name = mixer::slot_name(s, n, slot(s, n).unwrap()).unwrap_or_default();
    let head = Rect::new(r.x + 1., r.y + 1., r.w - 2., 21.);
    ui.c.fill_rrect(head, 2., t.button);
    ui.c.text_clip(
        Font::new(10).bold(),
        head.x + 6.,
        head.y + 4.,
        head.w - 23.,
        t.text,
        &name,
    );
    ui.c.text_center(
        Font::new(11),
        Rect::new(head.right() - 17., head.y, 16., head.h),
        t.text,
        "▾",
    );
    let Some((_, list)) = bank(s, n, map) else {
        ui.c.text_center(Font::new(10), r, t.text_dim, "Effect unavailable");
        return;
    };
    let count = map.ids.iter().flatten().count();
    let rows = if r.h >= 338. {
        8
    } else if r.h >= 182. {
        4
    } else if r.h >= 102. {
        2
    } else {
        1
    };
    let pages = 8 / rows;
    let page = s
        .mixer
        .mapped_page
        .get(&n)
        .copied()
        .unwrap_or(0)
        .min(pages - 1);
    let foot = Rect::new(r.x, r.bottom() + 2., r.w, 14.);
    ui.c.text_center(
        Font::new(9),
        foot,
        t.text_dim,
        &if pages == 1 {
            format!("{count} / 24 linked")
        } else {
            format!("{} / {pages}", page + 1)
        },
    );
    if pages > 1 {
        for (x, d, enabled) in [(r.x, -1, page > 0), (r.right() - 24., 1, page + 1 < pages)] {
            let b = Rect::new(x, foot.y, 24., foot.h);
            let hot = enabled
                && ui.hit(
                    b,
                    Action::RackStrip(Command::Mapped(n, Op::Page(page.saturating_add_signed(d)))),
                    "Mapped strip page",
                );
            ui.c.fill_rrect(b, 2., if hot { t.button_hi } else { t.button });
            ui.c.text_center(
                Font::new(11),
                b,
                if enabled { t.text } else { t.text_dim },
                if d < 0 { "‹" } else { "›" },
            );
        }
    }
    if r.h < 60. {
        return;
    }
    let h = (r.h - 24.) / rows as f32;
    let values = &list.values;
    for j in 0..rows {
        let row = page * rows + j;
        let (title, labels) = ROWS[row];
        let b = Rect::new(r.x + 2., r.y + 23. + j as f32 * h, r.w - 4., h - 1.);
        let ink = match row {
            0 | 7 => t.accent,
            1..=4 => t.insert_knob_ring,
            _ => t.meter_high,
        };
        ui.c.fill_rrect(b, 2., t.mixer_strip);
        ui.c.fill_cell(Rect::new(b.x, b.y, 2., b.h), ink);
        ui.c.text_center(
            Font::new(9).bold(),
            Rect::new(b.x, b.y, b.w, 11.),
            t.text,
            title,
        );
        let w = (b.w - 4.) / 3.;
        for (col, label) in labels.iter().enumerate() {
            let i = row * 3 + col;
            let cell = Rect::new(b.x + 3. + col as f32 * w, b.y + 11., w, b.h - 11.);
            let entry = map.ids[i].and_then(|id| {
                list.params
                    .iter()
                    .enumerate()
                    .find(|(_, e)| e.id == id && writable(e))
            });
            let value = entry.map(|(index, e)| {
                let playback = s.params.playback.get(&os_model::target::Target::SlotParam(
                    n,
                    slot(s, n).unwrap(),
                    index as u16,
                ));
                playback
                    .or_else(|| values.get(&e.id))
                    .copied()
                    .unwrap_or(e.default)
                    .clamp(0., 1.)
            });
            let hint = if let Some((_, e)) = entry {
                format!(
                    "{title} {label} · {}  {:.1}% · Right-click to remap",
                    e.name,
                    value.unwrap() * 100.
                )
            } else {
                format!("{title} {label} · Click to link a plug-in parameter")
            };
            let hot = ui.hit(
                cell,
                Action::RackStrip(Command::Mapped(n, Op::Control(i))),
                hint,
            );
            if hot {
                ui.c.fill_rrect(cell, 2., t.button_hi);
            }
            let radius = ((cell.h - 14.) / 2.).clamp(4., 12.);
            let cy = cell.y + (cell.h - 11.) * 0.5;
            if let Some(value) = value {
                os_ui::kit::inst::dial(
                    ui.c,
                    t,
                    cell.cx(),
                    cy,
                    radius * 0.68,
                    radius,
                    value as f32,
                    false,
                    ink,
                    os_ui::kit::State::hover(hot),
                );
            } else {
                ui.c.fill_circle(cell.cx(), cy, radius, t.sunken_dark);
                ui.c.stroke_circle(
                    cell.cx(),
                    cy,
                    radius,
                    1.,
                    if hot { ink } else { t.splitter_dark },
                );
                ui.c.text_center(
                    Font::new(10),
                    Rect::new(cell.x, cy - 7., w, 14.),
                    if map.ids[i].is_some() {
                        t.meter_clip
                    } else {
                        t.text_dim
                    },
                    if map.ids[i].is_some() { "!" } else { "+" },
                );
            }
            let pct = if hot {
                value.map(|v| format!("{:.0}%", 100. * v))
            } else {
                None
            };
            ui.c.text_center(
                Font::new(9),
                Rect::new(cell.x, cell.bottom() - 12., w, 12.),
                if hot || value.is_some() {
                    t.text
                } else {
                    t.text_dim
                },
                pct.as_deref().unwrap_or(label),
            );
        }
    }
}
