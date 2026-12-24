// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Settings > Controls. Browse keyboard actions or edit bindings by input.
use super::{
    ActionBrowser, Binding, CONTEXTS, Edit, Editor, EVENTS, KEYBOARD, MACRO_VISIBILITY, Panel,
    action_browser, action_label, bindings, current, direct_action, effective_binding, event,
    is_pointer, keyboard, mod_label, page_size, saved_binding, saved_matches, trigger_label, wait_ms, workflow,
};
use crate::{app::{Action, State, Ui}, views::settings::SAct};
use os_ui::{Font, Rect};

const GAP: f32 = 8.;

#[derive(Clone, Copy)]
struct Layout(Rect);

impl Layout {
    fn row(self, y: f32) -> Rect {
        self.rect(0., y, self.0.w, 29.)
    }

    fn rect(self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(self.0.x + x, self.0.y + y, w.max(0.), h)
    }
}

fn text(ui: &mut Ui, rect: Rect, value: &str, size: u32, subtle: bool) {
    let ink = if subtle { ui.t.text_dim } else { ui.t.text };
    ui.c.text_clip(Font::new(size as _), rect.x, rect.y, rect.w, ink, value);
}

fn button(ui: &mut Ui, rect: Rect, title: &str, hint: &str, action: Edit, enabled: bool, active: bool) {
    let hovered = enabled && ui.hit(rect, Action::Settings(SAct::InputBindings(action)), hint.to_owned());
    let border = if active { ui.t.accent } else { ui.t.toolbar_edge };
    let background = os_ui::kit::face(ui.t.toolbar, os_ui::kit::State::hover(hovered || active));
    os_ui::kit::bordered(ui.c, rect, 1., border, background);
    text(ui, Rect::new(rect.x + 8., rect.y + 7., (rect.w - 16.).max(0.), 18.), title, 13, !enabled);
}

fn value(ui: &mut Ui, layout: Layout, x: f32, y: f32, width: f32, title: &str, value: &str, action: Edit) {
    text(ui, layout.rect(x, y, width, 18.), title, 13, true);
    let caption = format!("{value}  ▾");
    button(ui, layout.rect(x, y + 20., width, 29.), &caption, title, action, true, false);
}

fn section(ui: &mut Ui, layout: Layout, y: f32, title: &str) {
    text(ui, layout.rect(0., y, layout.0.w, 24.), title, 16, false);
}

fn search(ui: &mut Ui, l: Layout, y: f32, editor: &Editor, placeholder: &str) {
    let has_query = !editor.search.text.is_empty();
    let title = if has_query { editor.search.text.as_str() } else { placeholder };
    let width = l.0.w - if has_query { 61. } else { 0. };
    button(ui, l.rect(0., y, width, 29.), title, placeholder, Edit::Search, true, editor.searching);
    if has_query {
        button(ui, l.rect(width + GAP, y, 53., 29.), "Clear", "Clear search", Edit::ClearSearch, true, false);
    }
}

fn pager(ui: &mut Ui, l: Layout, y: f32, page: usize, pages: usize) {
    if pages <= 1 { return; }
    let caption = format!("{} of {pages}", page + 1);
    button(ui, l.rect(0., y, 86., 29.), "Previous", "Previous page", Edit::Page(-1), page > 0, false);
    text(ui, l.rect(98., y + 7., 95., 18.), &caption, 13, true);
    button(ui, l.rect(l.0.w - 72., y, 72., 29.), "Next", "Next page", Edit::Page(1), page + 1 < pages, false);
}

fn page(editor: &Editor, count: usize, rows: usize) -> (usize, usize) {
    let pages = count.div_ceil(rows).max(1);
    (editor.page.min(pages - 1), pages)
}

pub(super) fn title(id: &str, all: &[Binding], browser: Option<&ActionBrowser>) -> String {
    action_label(id)
        .or_else(|| saved_binding(all, id).map(|binding| binding.name.clone()))
        .or_else(|| browser.and_then(|b| b.items.iter().find(|item| item.id == id)).map(|item| item.label.clone()))
        .or_else(|| super::BUILTINS.iter().find(|&&(key, _, _)| key == id).map(|&(_, label, _)| label.into()))
        .or_else(|| workflow::ACTIONS.iter().find(|&&(key, _)| key == id).map(|&(_, label)| label.into()))
        .unwrap_or_else(|| match id {
            "ignore" => "Do nothing".into(),
            "select" => "Marquee select".into(),
            "native-left" => "Normal left-button action".into(),
            "native-right" => "Normal right-button action".into(),
            _ => id.to_owned(),
        })
}

fn name(binding: &Binding, all: &[Binding], browser: Option<&ActionBrowser>) -> String {
    if !binding.name.is_empty() { return binding.name.clone(); }
    let first = title(&binding.actions[0], all, browser);
    if binding.actions.len() == 1 { first } else { format!("{first} + {} more", binding.actions.len() - 1) }
}

pub(crate) fn editor_height(s: &State) -> f32 {
    let rows = page_size(s) as f32;
    match s.settings.input_editor.panel {
        Panel::Shortcuts => 190. + rows * 43.,
        Panel::Assign => 347. + rows * 32.,
        Panel::Sequence => 295. + rows * 33.,
        Panel::Saved => 185. + rows * 44.,
    }
}

pub(crate) fn paint(ui: &mut Ui, s: &State, rect: Rect) {
    let e = &s.settings.input_editor;
    let l = Layout(rect);
    let mut x = 0.;
    for (width, label, panel) in [
        (91., "Shortcuts", Panel::Shortcuts),
        (66., "Assign", Panel::Assign),
        (84., "Sequence", Panel::Sequence),
        (61., "Saved", Panel::Saved),
    ] {
        if panel == Panel::Shortcuts && !crate::workspace_visibility::shown(super::SHORTCUT_BROWSER_VISIBILITY) {
            continue;
        }
        button(ui, l.rect(x, 0., width, 30.), label, label, Edit::Show(panel), true, e.panel == panel && !e.adding_step);
        x += width + 5.;
    }
    button(ui, l.rect(rect.w - 101., 0., 101., 30.), "Profile…", "Choose a keyboard layout or manage custom controls", Edit::Profile, true, false);
    let all = bindings();
    let rows = page_size(s);
    match e.panel {
        Panel::Shortcuts => shortcuts(ui, l, s, e, rows),
        Panel::Assign => assign(ui, l, s, e, rows),
        Panel::Sequence => sequence(ui, l, s, e, &all, rows),
        Panel::Saved => saved(ui, l, e, &all, rows),
    }
    if !e.notice.is_empty() {
        text(ui, l.rect(0., editor_height(s) - 25., rect.w, 20.), &e.notice, 13, false);
    }
}

fn shortcuts(ui: &mut Ui, l: Layout, s: &State, e: &Editor, visible: usize) {
    use keyboard::{Edit as K, Target};
    let w = l.0.w;
    let short = |action| Edit::Shortcut(action);
    if let Some(pending) = &e.shortcuts.pending {
        section(ui, l, 51., &format!("{} is already in use", pending.chord.label()));
        let label = keyboard::target_label(s, &pending.target);
        text(ui, l.rect(0., 79., w, 20.), &format!("Assign to {label}"), 14, false);
        text(ui, l.rect(0., 106., w, 19.), "Current assignments in overlapping scopes", 13, true);
        for (index, conflict) in pending.conflicts.iter().take(6).enumerate() {
            text(ui, l.rect(0., 132. + index as f32 * 23., w, 21.), conflict, 14, false);
        }
        let count = pending.conflicts.len();
        if count > 6 {
            text(ui, l.rect(0., 276., w, 18.), &format!("{} more assignments", count - 6), 13, true);
        }
        let y = if count > 6 { 302. } else { 142. + count as f32 * 23. };
        button(ui, l.rect(0., y, 179., 31.), "Replace shortcut", "Confirm the reassignment", short(K::Confirm), true, true);
        button(ui, l.rect(190., y, 90., 31.), "Cancel", "Keep current shortcuts", short(K::Cancel), true, false);
        return;
    }
    if let Some(target) = &e.shortcuts.capturing {
        let label = keyboard::target_label(s, target);
        section(ui, l, 53., &label);
        text(ui, l.rect(0., 86., w, 22.), "Press the new key combination", 15, false);
        button(ui, l.rect(0., 123., 91., 30.), "Cancel", "Cancel shortcut capture", short(K::Cancel), true, false);
        return;
    }

    search(ui, l, 45., e, "Search actions or keys…");
    let section_text = format!("{}  ▾", e.shortcuts.section.label());
    button(ui, l.rect(0., 82., 215., 29.), &section_text, "Browse shortcut sections", short(K::Sections), true, false);
    button(ui, l.rect(224., 82., 110., 29.), if e.shortcuts.assigned_only { "Assigned only" } else { "All actions" },
        "Show assigned shortcuts only", short(K::Assigned), true, e.shortcuts.assigned_only);

    let rows = keyboard::filtered(s);
    let pages = rows.len().div_ceil(visible).max(1);
    let first = e.page.min(rows.len().saturating_sub(visible));
    let page = if first != 0 && first + visible >= rows.len() { pages - 1 } else { first / visible };
    let list_top = 141.;
    let row_height = 43.;
    let bar_width = 14.;
    let w = if pages > 1 { w - bar_width - GAP } else { w };
    let key_x = (w * 0.53).max(w - 309.);
    let button_x = w - 80.;
    text(ui, l.rect(8., 121., key_x - 8., 18.), "Action", 12, true);
    text(ui, l.rect(key_x, 121., button_x - key_x, 18.), "Current keys", 12, true);
    for (index, row) in rows.iter().skip(first).take(visible).enumerate() {
        let y = list_top + index as f32 * row_height;
        let card = l.rect(0., y, w, 40.);
        let hover = ui.hit(card, Action::Settings(SAct::InputBindings(short(K::Capture(row.target.clone())))),
            format!("{} · {}", row.label, keyboard::scope_label(row.target.scope())));
        os_ui::kit::bordered(ui.c, card, 1., ui.t.toolbar_edge,
            os_ui::kit::face(ui.t.toolbar, os_ui::kit::State::hover(hover)));
        text(ui, l.rect(8., y + 3., key_x - 18., 18.), &row.label, 14, false);
        let path = if matches!(row.target, Target::Bound { .. }) { row.path.clone() }
            else { format!("{} · {}", keyboard::scope_label(row.target.scope()), row.path) };
        text(ui, l.rect(8., y + 22., key_x - 18., 16.), &path, 11, true);
        let keys = row.keys();
        let custom = matches!(row.target, Target::Bound { .. });
        let change = if custom {
            Some(row.target.clone())
        } else if row.custom.len() == 1 {
            Some(Target::Bound { scope: row.target.scope(), chord: row.custom[0].clone() })
        } else { None };
        if let Some(target) = change {
            let key_width = (button_x - key_x - 7.).max(0.);
            button(ui, l.rect(key_x, y + 5., key_width, 29.), &keys, "Change this custom shortcut", short(K::Capture(target)), true, false);
        } else {
            text(ui, l.rect(key_x, y + 13., button_x - key_x - 6., 18.), &keys, 13,
                row.native.is_none() && row.custom.is_empty() || row.overridden);
        }
        let (title, hint, action) = if custom {
            ("Remove", "Remove this custom keyboard binding", K::Remove(row.target.clone()))
        } else {
            ("Add…", "Capture a keyboard shortcut for this action", K::Capture(row.target.clone()))
        };
        button(ui, l.rect(button_x, y + 5., 74., 29.), title, hint, short(action), true, false);
    }
    if rows.is_empty() {
        text(ui, l.rect(8., 157., w, 22.), "No matching shortcuts in this section", 14, true);
    }
    if pages > 1 {
        let track = l.rect(w + GAP, list_top, bar_width, visible as f32 * row_height - 3.);
        crate::views::scrollbar(ui, track, true, first as f32, visible as f32, rows.len() as f32,
            crate::app::Scroll::ControlShortcuts);
    }
    pager(ui, l, list_top + 4. + visible as f32 * row_height, page, pages);
}

fn assign(ui: &mut Ui, l: Layout, s: &State, e: &Editor, rows: usize) {
    let w = l.0.w;
    let half = (w - GAP) / 2.;
    let browser = action_browser(s);
    let active = current(e, &browser.bindings);
    let ready = e.event != KEYBOARD || !e.key.is_empty();
    if e.adding_step {
        section(ui, l, 47., "Add an action");
        let trigger = trigger_label(e.context, &event(e), e.modifiers);
        text(ui, l.rect(0., 77., w - 136., 22.), &trigger, 13, true);
        button(ui, l.rect(w - 129., 64., 129., 29.), "Back to sequence", "Back to sequence", Edit::Show(Panel::Sequence), true, false);
    } else {
        let scope = if e.context == 0 { "Everywhere" } else { CONTEXTS[e.context] };
        value(ui, l, 0., 45., half, "Where it works", scope, Edit::Context);
        let input = if e.event == KEYBOARD { "Keyboard shortcut" } else { EVENTS[e.event] };
        value(ui, l, half + GAP, 45., half, "Input", input, Edit::Event);
        if e.event == KEYBOARD {
            let caption = if e.capture { "Press the shortcut…" } else if ready { "Change shortcut…" } else { "Record shortcut…" };
            button(ui, l.rect(0., 101., half, 31.), caption, "Press the key and any modifiers together", Edit::Capture, true, e.capture || !ready);
            let detail = if ready { trigger_label(e.context, &event(e), e.modifiers) } else { "Press a key with any modifiers.".into() };
            text(ui, l.rect(half + GAP + 3., 109., half - 3., 20.), &detail, 13, true);
        } else {
            let caption = format!("Modifiers · {}  ▾", mod_label(e.modifiers));
            button(ui, l.rect(0., 101., half, 29.), &caption, "Choose which modifiers must be held", Edit::Modifiers, true, false);
        }
        let effective = active.or_else(|| effective_binding(&browser.bindings, e.context, &event(e), e.modifiers));
        let assigned = if !ready {
            "Record a shortcut to see its assignment".into()
        } else if let Some(binding) = effective {
            let title = name(binding, &browser.bindings, Some(&browser));
            if binding.context == e.context { title } else { format!("{title} · from {}", CONTEXTS[binding.context]) }
        } else { "Default behavior".into() };
        os_ui::kit::bordered(ui.c, l.rect(0., 145., w, 53.), 1., ui.t.toolbar_edge, ui.t.toolbar);
        text(ui, l.rect(9., 152., w - 212., 17.), "Current action", 12, true);
        text(ui, l.rect(9., 172., w - 212., 21.), &assigned, 14, false);
        if active.is_some() {
            button(ui, l.rect(w - 192., 157., 111., 29.), "Edit sequence", "View or edit the steps for this input", Edit::Show(Panel::Sequence), true, false);
            button(ui, l.rect(w - 74., 157., 65., 29.), "Reset", "Remove this override and restore inherited behavior", Edit::Remove, true, false);
        }
        section(ui, l, 211., "Choose an action");
    }

    let search_y = if e.adding_step { 110. } else { 235. };
    search(ui, l, search_y, e, "Search actions…");
    let (page, pages) = page(e, browser.filtered.len(), rows);
    let verb = if e.adding_step { "Add" } else if active.is_some() { "Change" } else { "Assign" };
    for (row, &index) in browser.filtered.iter().skip(page * rows).take(rows).enumerate() {
        let choice = &browser.items[index];
        let y = search_y + 36. + row as f32 * 32.;
        let area = l.row(y);
        let hover = ready && ui.hit(area, Action::Settings(SAct::InputBindings(Edit::ChooseAction(choice.id.clone()))), choice.label.clone());
        os_ui::kit::bordered(ui.c, area, 1., ui.t.toolbar_edge, os_ui::kit::face(ui.t.toolbar, os_ui::kit::State::hover(hover)));
        text(ui, l.rect(8., y + 7., w - 85., 18.), &choice.label.replace(" / ", "  ·  "), 13, false);
        text(ui, l.rect(w - 63., y + 7., 58., 18.), verb, 13, !ready);
    }
    if browser.filtered.is_empty() {
        text(ui, l.rect(0., search_y + 49., w, 21.), "No matching actions", 14, true);
    }
    pager(ui, l, search_y + 38. + rows as f32 * 32., page, pages);
}

fn sequence(ui: &mut Ui, l: Layout, s: &State, e: &Editor, all: &[Binding], rows: usize) {
    let w = l.0.w;
    let ready = e.event != KEYBOARD || !e.key.is_empty();
    let active = current(e, all);
    let extra = crate::workspace_visibility::shown(MACRO_VISIBILITY);
    let browser = action_browser(s);
    let steps = active.map_or(&[][..], |binding| binding.actions.as_slice());
    let can_add = ready && steps.len() < 32 && steps.iter().all(|id| {
        !workflow::terminal(id) && (direct_action(e.context, id)
            || browser.items.iter().any(|item| item.id == *id && item.sequence))
    });
    section(ui, l, 47., "Runs when");
    let trigger = if ready { trigger_label(e.context, &event(e), e.modifiers) } else { "Choose an input first".into() };
    text(ui, l.rect(0., 75., w - 137., 20.), &trigger, 13, true);
    button(ui, l.rect(w - 114., 61., 114., 29.), if ready { "Change input" } else { "Choose input" },
        "Choose the key or mouse gesture for this sequence", Edit::Show(Panel::Assign), true, false);

    let (page, pages) = page(e, steps.len(), rows);
    let has_name = active.is_some_and(|binding| !binding.name.is_empty());
    let name_text = if e.name.text.is_empty() { "Name this sequence…" } else { &e.name.text };
    let can_pin = active.is_some_and(|binding| has_name && !binding.actions.iter().any(|id| is_pointer(id)));
    let pin_label = if active.is_some_and(|binding| binding.pinned) { "Unpin from toolbar" } else { "Pin to toolbar" };
    button(ui, l.rect(0., 106., w - 226., 29.), name_text, "Edit sequence name", Edit::Name, active.is_some(), e.naming);
    button(ui, l.rect(w - 218., 106., 69., 29.), "Save", "Save sequence name", Edit::SaveName, e.naming, false);
    button(ui, l.rect(w - 141., 106., 141., 29.), pin_label, pin_label, Edit::Pin, can_pin, false);

    for (row, (i, id)) in steps.iter().enumerate().skip(page * rows).take(rows).enumerate() {
        let y = 149. + row as f32 * 33.;
        os_ui::kit::bordered(ui.c, l.row(y), 1., ui.t.toolbar_edge, ui.t.toolbar);
        text(ui, l.rect(8., y + 7., 27., 18.), &(i + 1).to_string(), 13, true);
        text(ui, l.rect(35., y + 7., w - 142., 18.), &title(id, all, Some(&browser)), 13, false);
        if extra {
            button(ui, l.rect(w - 102., y + 2., 29., 25.), "↑", "Move this step up", Edit::MoveStep(i, -1), i > 0, false);
            button(ui, l.rect(w - 69., y + 2., 29., 25.), "↓", "Move this step down", Edit::MoveStep(i, 1), i + 1 < steps.len(), false);
        }
        button(ui, l.rect(w - 36., y + 2., 29., 25.), "×", "Remove this step", Edit::RemoveStep(i), extra || i + 1 == steps.len(), false);
    }
    if steps.is_empty() {
        text(ui, l.rect(0., 160., w, 22.), "Add the first action for this input.", 14, true);
    }
    let row_end = 149. + steps.len().min(rows).max(1) as f32 * 33.;
    pager(ui, l, row_end + 2., page, pages);
    let compose_y = row_end + if pages > 1 { 42. } else { 10. };
    let compose = if extra { (w - GAP * 3.) / 4. } else { w };
    button(ui, l.rect(0., compose_y, compose, 31.), "Add action…", "Search for a compatible action", Edit::BrowseSteps, can_add, can_add);
    if extra {
        let x = |i| (compose + GAP) * i as f32;
        button(ui, l.rect(x(1), compose_y, compose, 31.), "Add plug-in…", "Insert an effect into the selected Mixer track", Edit::AddEffect, can_add, false);
        button(ui, l.rect(x(2), compose_y, compose, 31.), "Wait…", "Wait before the next step", Edit::AddWait, can_add && !steps.is_empty(), false);
        let repeatable = steps.last().is_some_and(|id| wait_ms(id).is_none());
        button(ui, l.rect(x(3), compose_y, compose, 31.), "Repeat last…", "Run the previous action several times", Edit::AddRepeat, can_add && repeatable, false);
    }
}

fn saved(ui: &mut Ui, l: Layout, e: &Editor, all: &[Binding], rows: usize) {
    let w = l.0.w;
    section(ui, l, 47., "Saved bindings");
    if all.is_empty() {
        text(ui, l.rect(0., 84., w, 24.), "Your custom shortcuts and gestures appear here.", 14, true);
        button(ui, l.rect(0., 119., 159., 31.), "Assign a control", "Set up a shortcut or gesture", Edit::Show(Panel::Assign), true, true);
        return;
    }
    search(ui, l, 75., e, "Find a saved binding…");
    let matches = saved_matches(all, &e.search.text);
    let (page, pages) = page(e, matches.len(), rows);
    for (row, &index) in matches.iter().skip(page * rows).take(rows).enumerate() {
        let binding = &all[index];
        let y = 112. + row as f32 * 44.;
        let title = name(binding, all, None);
        let trigger = trigger_label(binding.context, &binding.event, binding.modifiers);
        let area = l.rect(0., y, w, 40.);
        let hover = ui.hit(area, Action::Settings(SAct::InputBindings(Edit::Load(index))), format!("{title} · {trigger}"));
        os_ui::kit::bordered(ui.c, area, 1., ui.t.toolbar_edge, os_ui::kit::face(ui.t.toolbar, os_ui::kit::State::hover(hover)));
        text(ui, l.rect(8., y + 4., w - 94., 17.), &title, 14, false);
        text(ui, l.rect(8., y + 21., w - 94., 17.), &trigger, 12, true);
        text(ui, l.rect(w - 62., y + 12., 56., 20.), "Edit  ›", 13, false);
    }
    if matches.is_empty() {
        text(ui, l.rect(0., 123., w, 21.), "No matching bindings", 14, true);
    }
    pager(ui, l, 112. + rows as f32 * 44., page, pages);
}
