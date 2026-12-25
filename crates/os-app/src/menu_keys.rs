// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Navigation of the existing popup tree; activation stays on the normal menu command path.

use crate::{app::{Action, App}, playlist::{PItem, Popup}};
use winit::keyboard::{Key, NamedKey};

pub(crate) const VISIBILITY: &str = "visible_menu-key-navigation";

fn available(item: &PItem) -> bool {
    item.enabled && !item.head && !item.sep && !item.col
        && (item.children.is_empty() || item.children.iter().any(available))
}

fn entries<'a>(popup: &'a Popup, parents: &[usize]) -> Option<&'a [PItem]> {
    let mut items = popup.items.as_slice();
    for &parent in parents { items = &items.get(parent)?.children; }
    Some(items)
}

pub(crate) fn action(path: &[usize]) -> Action {
    let index = *path.last().expect("menu selection");
    match path.len() - 1 {
        0 => Action::PlPopup(index),
        1 => Action::PlPopupSub(index),
        depth => Action::PlPopupDeep(depth, index),
    }
}

pub(crate) fn selected_path(app: &App) -> Option<Vec<usize>> {
    let popup = app.state.playlist.popup.as_ref()?;
    let (depth, index) = match app.hover.as_ref()? {
        Action::PlPopup(i) => (0, *i),
        Action::PlPopupSub(i) => (1, *i),
        Action::PlPopupDeep(d, i) => (*d, *i),
        _ => return None,
    };
    let mut path = vec![];
    if depth > 0 {
        path.push(popup.sub?);
        path.extend(popup.cascade.get(..depth - 1)?.iter().map(|e| e.0));
    }
    let items = entries(popup, &path)?;
    if !available(items.get(index)?) { return None; }
    path.push(index);
    Some(path)
}

fn select(app: &mut App, path: Vec<usize>) {
    let popup = app.state.playlist.popup.as_mut().unwrap();
    let sub = (path.len() > 1).then(|| path[0]);
    if popup.sub != sub { popup.scroll[1] = 0; popup.cascade.clear(); }
    popup.sub = sub;
    let parents = if path.len() > 2 { &path[1..path.len() - 1] } else { &[] };
    let common = popup.cascade.iter().zip(parents).take_while(|(a, b)| a.0 == **b).count();
    popup.cascade.truncate(common);
    popup.cascade.extend(parents[common..].iter().map(|&i| (i, 0)));
    app.select_menu_key(action(&path));
}

/// Back out one keyboard-selected submenu. At the root, leave closing to the existing Escape path.
pub(crate) fn back(app: &mut App) -> bool {
    let Some(mut path) = selected_path(app).filter(|p| p.len() > 1) else { return false };
    path.pop();
    select(app, path);
    true
}

pub(crate) fn key(app: &mut App, key: &Key, ctrl: bool, alt: bool) -> bool {
    if app.state.playlist.popup.is_none() || ctrl || alt || !crate::workspace_visibility::shown(VISIBILITY)
        || app.state.playlist.edit.is_some() || app.state.pat_ui.name_box.is_some()
        || app.state.pat_ui.confirm || app.modal_open() || crate::harmony::typed::active(&app.state)
    { return false; }
    let current = selected_path(app);
    match key {
        Key::Character(letter) if !letter.is_empty() && letter.chars().all(|c| !c.is_control()) => {
            let prefix = letter.to_lowercase();
            let mut matches = vec![];
            fn search(items: &[PItem], path: &mut Vec<usize>, prefix: &str, found: &mut Vec<Vec<usize>>) {
                let language = crate::prefs::language::Language::current();
                for (i, item) in items.iter().enumerate().filter(|(_, item)| available(item)) {
                    path.push(i);
                    if item.display_label(language).trim_start().to_lowercase().starts_with(prefix) { found.push(path.clone()); }
                    search(&item.children, path, prefix, found);
                    path.pop();
                }
            }
            search(&app.state.playlist.popup.as_ref().unwrap().items, &mut vec![], &prefix, &mut matches);
            if !matches.is_empty() {
                let next = current.as_ref().and_then(|p| matches.iter().position(|m| m == p))
                    .map_or(0, |i| (i + 1) % matches.len());
                select(app, matches.swap_remove(next));
            }
        }
        Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp | NamedKey::Home | NamedKey::End) => {
            let mut parents = current.clone().unwrap_or_default();
            parents.pop();
            let popup = app.state.playlist.popup.as_ref().unwrap();
            let rows: Vec<usize> = entries(popup, &parents).unwrap_or(&[]).iter().enumerate()
                .filter_map(|(i, item)| available(item).then_some(i)).collect();
            if rows.is_empty() { return true; }
            let at = current.as_ref().and_then(|p| rows.iter().position(|i| Some(i) == p.last()));
            let index = match key {
                Key::Named(NamedKey::Home) => 0,
                Key::Named(NamedKey::End) => rows.len() - 1,
                Key::Named(NamedKey::ArrowUp) => at.map_or(rows.len() - 1, |i| (i + rows.len() - 1) % rows.len()),
                _ => at.map_or(0, |i| (i + 1) % rows.len()),
            };
            parents.push(rows[index]);
            select(app, parents);
        }
        Key::Named(NamedKey::ArrowRight | NamedKey::Enter) => {
            if let Some(mut path) = current {
                let popup = app.state.playlist.popup.as_ref().unwrap();
                let children = &entries(popup, &path[..path.len()-1]).unwrap()[*path.last().unwrap()].children;
                if let Some(i) = children.iter().position(available) {
                    path.push(i);
                    select(app, path);
                } else if *key == Key::Named(NamedKey::Enter) {
                    app.act(action(&path));
                }
            }
        }
        Key::Named(NamedKey::ArrowLeft) => { back(app); }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::VISIBILITY;
    use crate::{app::{App, Action, Win}, playlist::{Cmd, PItem, Popup, Snap}};
    use os_ui::Canvas;
    use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey};

    fn app(items: Vec<PItem>) -> App {
        let mut app = App::new(None);
        app.transport.shutdown();
        *app.state.project = crate::app::test_project();
        app.state.z = vec![Win::Playlist];
        app.state.show_browser = false;
        app.state.startup_layout_pending = false;
        crate::settings_file::set_flag("visible_menu-key-navigation", true);
        app.state.playlist.popup = Some(Popup { x: 100., y: 170., items, sub: None, scroll: [0; 2], cascade: vec![] });
        app
    }

    fn press(app: &mut App, key: Key, code: Option<KeyCode>) {
        crate::native_key_press(app, &key, code, ModifiersState::empty(), false, false);
    }

    #[test]
    fn menu_letters_cycle_nested_choices_and_enter_uses_the_existing_command() {
        let mut app = app(vec![
            PItem::new("Ghost", Cmd::Snap(crate::snap::EditorSnap::Grid(Snap::None))).off(),
            PItem::head("G heading"),
            PItem::sub("Effects", vec![
                PItem::new("Gamma", Cmd::Snap(crate::snap::EditorSnap::Grid(Snap::Beat))),
                PItem::sub("Folder", vec![PItem::new("Gross beat", Cmd::Snap(crate::snap::EditorSnap::Grid(Snap::ThirdStep)))]),
            ]),
            PItem::new("Geometry", Cmd::Snap(crate::snap::EditorSnap::Grid(Snap::Bar))),
        ]);
        let saved = app.state.project.clone();
        if !app.typing_on() { app.toggle_typing(); }
        let g = Key::Character("g".into());
        press(&mut app, g.clone(), Some(KeyCode::KeyG));
        assert_eq!(app.hover, Some(Action::PlPopupSub(0)));
        assert_eq!(app.state.playlist.popup.as_ref().unwrap().sub, Some(2));
        press(&mut app, g.clone(), Some(KeyCode::KeyG));
        assert_eq!(app.hover, Some(Action::PlPopupDeep(2, 0)));
        assert_eq!(app.state.playlist.popup.as_ref().unwrap().cascade, vec![(1, 0)]);
        press(&mut app, g.clone(), Some(KeyCode::KeyG));
        assert_eq!(app.hover, Some(Action::PlPopup(3)));
        press(&mut app, g.clone(), Some(KeyCode::KeyG));
        press(&mut app, g, Some(KeyCode::KeyG));
        press(&mut app, Key::Named(NamedKey::Enter), Some(KeyCode::Enter));
        assert!(app.state.playlist.popup.is_none());
        assert_eq!(app.state.playlist.snap, crate::snap::EditorSnap::Grid(Snap::ThirdStep));
        assert_eq!(app.state.project.clone(), saved);
        assert!(app.typing_on());
    }

    #[test]
    fn menu_keys_back_out_cancel_skip_unavailable_rows_and_respect_visibility() {
        let mut app = app(vec![
            PItem::sep(), PItem::head("Header"), PItem::new("Off", Cmd::Nothing).off(),
            PItem::sub("Empty", vec![PItem::new("Off too", Cmd::Nothing).off()]),
            PItem::sub("Folder", vec![PItem::new("Écho", Cmd::Nothing), PItem::new("Étude", Cmd::Nothing)]),
            PItem::new("Last", Cmd::Nothing),
        ]);
        let saved = app.state.project.clone();
        press(&mut app, Key::Named(NamedKey::ArrowDown), None);
        assert_eq!(app.hover, Some(Action::PlPopup(4)));
        press(&mut app, Key::Named(NamedKey::ArrowRight), None);
        assert_eq!(app.hover, Some(Action::PlPopupSub(0)));
        press(&mut app, Key::Named(NamedKey::End), None);
        assert_eq!(app.hover, Some(Action::PlPopupSub(1)));
        press(&mut app, Key::Named(NamedKey::Home), None);
        assert_eq!(app.hover, Some(Action::PlPopupSub(0)));
        press(&mut app, Key::Character("É".into()), None);
        assert_eq!(app.hover, Some(Action::PlPopupSub(1)));
        press(&mut app, Key::Named(NamedKey::ArrowLeft), None);
        assert_eq!(app.hover, Some(Action::PlPopup(4)));
        assert_eq!(app.state.playlist.popup.as_ref().unwrap().sub, None);
        press(&mut app, Key::Named(NamedKey::ArrowUp), None);
        assert_eq!(app.hover, Some(Action::PlPopup(5)));
        crate::workspace_visibility::toggle(VISIBILITY);
        assert!(!crate::workspace_visibility::shown(VISIBILITY));
        assert!(!crate::settings_file::flag(VISIBILITY, true));
        assert!(!super::key(&mut app, &Key::Character("f".into()), false, false));
        assert_eq!(app.hover, Some(Action::PlPopup(5)));
        crate::workspace_visibility::toggle(VISIBILITY);
        assert!(!super::key(&mut app, &Key::Character("f".into()), true, false));
        assert!(!super::key(&mut app, &Key::Character("f".into()), false, true));
        press(&mut app, Key::Character("f".into()), None);
        press(&mut app, Key::Named(NamedKey::Enter), None);
        press(&mut app, Key::Named(NamedKey::Escape), None);
        assert_eq!(app.hover, Some(Action::PlPopup(4)));
        assert!(app.state.playlist.popup.is_some());
        press(&mut app, Key::Named(NamedKey::Escape), None);
        assert!(app.state.playlist.popup.is_none());
        assert!(!app.keyboard_menu);
        assert_eq!(app.state.project.clone(), saved);
    }

    #[test]
    fn menu_keyboard_selection_reveals_wide_nested_columns_and_mouse_takes_over() {
        let mut items: Vec<_> = (0..220).map(|i| PItem::new(format!("Other {i}"), Cmd::Nothing)).collect();
        let mut children = items.clone();
        children.push(PItem::new("Zulu", Cmd::Nothing));
        items.push(PItem::sub("Folder", children));
        let mut app = app(items);
        let mut canvas = Canvas::new(800, 600, 1.).unwrap();
        app.mouse_move(10., 10.);
        app.paint(&mut canvas, None);
        press(&mut app, Key::Character("z".into()), Some(KeyCode::KeyZ));
        for _ in 0..3 { app.paint(&mut canvas, None); }
        assert!(app.keyboard_menu);
        assert_eq!(app.mouse, (10., 10.));
        assert_eq!(app.hover, Some(Action::PlPopupSub(220)));
        let popup = app.state.playlist.popup.as_ref().unwrap();
        assert!(popup.scroll[0] > 0 && popup.scroll[1] > 0);
        let selected = app.hits.iter().find(|h| h.action == Action::PlPopupSub(220)).unwrap();
        assert!(selected.reveal.is_none() && selected.rect.h > 0.);
        let r = selected.rect;
        assert!(r.x >= 0. && r.right() <= 800. && r.y >= 0. && r.bottom() <= 600.);
        let pixel = |c: &Canvas| c.pixmap.pixel((r.x + 5.) as u32, r.cy() as u32).unwrap();
        let lit = pixel(&canvas);
        app.keyboard_menu = false;
        app.paint(&mut canvas, None);
        assert_ne!(pixel(&canvas), lit, "keyboard selection must paint its highlight away from the mouse");
        app.keyboard_menu = true;
        app.mouse_move(r.cx(), r.cy());
        assert!(!app.keyboard_menu);
        assert_eq!(app.hover, Some(Action::PlPopupSub(220)));
        app.mouse_move(11., 11.);
        assert_ne!(app.hover, Some(Action::PlPopupSub(220)));
    }

    #[test]
    fn plugin_menu_letter_selection_owns_input_over_a_focused_picker_search() {
        let mut app = app(vec![]);
        app.plugins.effects.push(crate::plugin_db::fake("Gross beat", os_host::Kind::Effect));
        app.state.plugdb.rebuild(&app.state.session.plugins);
        crate::prefs::set_text("fl_effect_groups", r#"{"Vendor / Effects":["Gross beat"]}"#);
        app.state.plugin_picker.open = true;
        crate::plugin_picker::focus_search(&mut app.state.plugin_picker).unwrap();
        app.open_plugin_menu(crate::plugin_menu::Target::Fx(Some(0)), (100., 170.));
        let query = app.state.plugin_picker.query.text.clone();
        press(&mut app, Key::Character("g".into()), Some(KeyCode::KeyG));
        let path = super::selected_path(&app).expect("plugin selected through its real category menu");
        let rows = super::entries(app.state.playlist.popup.as_ref().unwrap(), &path[..path.len()-1]).unwrap();
        let selected = &rows[*path.last().unwrap()];
        assert_eq!(selected.label, "Gross beat");
        assert!(matches!(selected.cmd, Cmd::Plugin(crate::plugin_menu::PlugCmd::Effect { .. })));
        assert_eq!(app.state.plugin_picker.query.text, query);
        assert_eq!(path.len(), 3);
    }
}
