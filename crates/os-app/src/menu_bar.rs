// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The macOS menu bar: Lemon Studio's application menu, then FILE ... HELP as native menus. Their entries are not written
//! here: each menu is filled when it opens from `views::menus::bar_model` (`update` keeps the latest), built from the
//! same `MENUS` table and project state as the dropdowns of the window's own menu bar, so a change to those menus shows
//! here too. Choosing an entry does what the dropdown's does (`take_picks`).
//!
//! The shortcuts are shown (Command for Ctrl, Option for Alt), but the keys are not the menus': the menus answer that
//! they have no key equivalent, so key presses reach the app as before and do what its own key handling does.
// spec: ui/menus.md

use std::cell::RefCell;
use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSMenu, NSMenuDelegate, NSMenuItem};
use objc2_foundation::{ns_string, NSString};

use crate::app::State;
use crate::playlist::PItem;
use crate::views::menus::{self, BarMenu, Kind, Mark};

thread_local! {
    /// The menus as they should read now (`update`).
    static MODEL: RefCell<Vec<BarMenu>> = const { RefCell::new(Vec::new()) };
    /// Entries chosen and not handled yet: (menu, flat item index), see `menus::pick`.
    static PICKS: RefCell<Vec<(usize, usize)>> = const { RefCell::new(Vec::new()) };
    /// What the ▸ entries open, by menu and flat item index (`update`), and when that was built.
    static SUBS: RefCell<(Vec<Sub>, Option<std::time::Instant>)> = const { RefCell::new((Vec::new(), None)) };
    /// The way to each entry of the submenus filled last: a negative tag counts in here.
    static WAYS: RefCell<Vec<Choice>> = const { RefCell::new(Vec::new()) };
    /// Submenu entries chosen and not handled yet.
    static CHOICES: RefCell<Vec<Choice>> = const { RefCell::new(Vec::new()) };
    /// The menus of the bar, by `MENUS` index, and the object that fills them and takes their choices.
    static BAR: RefCell<Option<(Vec<Retained<NSMenu>>, Retained<Target>)>> = const { RefCell::new(None) };
}

/// A ▸ entry's submenu: which one, and its lines.
type Sub = ((usize, usize), Vec<PItem>);

/// An entry of a submenu: the ▸ entry that opened it, the way down to it and its words.
#[derive(Clone)]
pub struct Choice {
    from: (usize, usize),
    way: Vec<usize>,
    label: String,
}

/// A menu item's tag: the menu and flat item index it does (`menus::pick`).
const PER_MENU: isize = 1 << 20;

define_class!(
    // SAFETY: NSObject has no subclassing requirements; `Target` has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MLStudioMenuBar"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    unsafe impl NSMenuDelegate for Target {
        /// A menu opens: its entries as `MODEL` has them.
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            fill(self, menu);
        }
    }

    impl Target {
        #[unsafe(method(pick:))]
        fn pick(&self, item: &NSMenuItem) {
            let tag = item.tag();
            if tag < 0 {
                let choice = WAYS.with(|w| w.borrow().get((-1 - tag) as usize).cloned());
                CHOICES.with(|c| c.borrow_mut().extend(choice));
                return crate::wake_ui();
            }
            PICKS.with(|p| p.borrow_mut().push(((tag / PER_MENU) as usize, (tag % PER_MENU) as usize)));
            crate::wake_ui();
        }

        /// The keys stay the app's (see the module notes).
        #[unsafe(method(menuHasKeyEquivalent:forEvent:target:action:))]
        fn has_key_equivalent(&self, _menu: &NSMenu, _event: &NSEvent, _target: *mut c_void, _action: *mut c_void) -> bool {
            false
        }
    }
);

/// Puts Lemon Studio's menu bar in place of winit's (UI thread, once the app runs).
pub fn install() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let target: Retained<Target> = unsafe { msg_send![super(mtm.alloc::<Target>().set_ivars(())), init] };
    let bar = NSMenu::new(mtm);
    bar.addItem(&with_submenu(mtm, app_menu(mtm, &target)));
    let mut menus = Vec::new();
    for (i, m) in menus::MENUS.iter().enumerate() {
        let title = NSString::from_str(&menus::bar_title(m.title));
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &title);
        menu.setAutoenablesItems(false);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
        bar.addItem(&with_submenu(mtm, menu.clone()));
        if i == menus::HELP_MENU {
            // The Help menu gets the system's search field.
            app.setHelpMenu(Some(&menu));
        }
        menus.push(menu);
    }
    app.setMainMenu(Some(&bar));
    BAR.with(|b| *b.borrow_mut() = Some((menus, target)));
}

/// The menus as they should read now (UI tick); a menu opened later shows it.
pub fn update(s: &State) {
    let model = menus::bar_model(s);
    // The submenus list every effect and every template: once a second keeps them true.
    SUBS.with(|subs| {
        let mut subs = subs.borrow_mut();
        if subs.1.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(1)) { return; }
        subs.0 = model.iter().flat_map(|m| &m.rows).filter_map(|row| row.sub)
            .filter_map(|at| menus::sub_at(at.0, at.1).map(|build| (at, build(s)))).collect();
        subs.1 = Some(std::time::Instant::now());
    });
    // The titles follow the language.
    BAR.with(|bar| {
        for (menu, m) in bar.borrow().iter().flat_map(|(menus, _)| menus).zip(&model) {
            let title = NSString::from_str(words(&m.title));
            if menu.title() != title { menu.setTitle(&title); }
        }
    });
    MODEL.with(|m| {
        let mut m = m.borrow_mut();
        if *m != model {
            *m = model;
        }
    });
}

/// `text` in the language of the interface.
fn words(text: &str) -> &str { crate::prefs::language::Language::current().text(text) }

/// Submenu entries chosen since the last call.
pub fn take_choices() -> Vec<Choice> {
    CHOICES.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// Does what a submenu's entry says, if it still stands where it was.
pub(crate) fn choose(app: &mut crate::app::App, choice: &Choice) {
    if app.modal_open() { return; }
    let Some(build) = menus::sub_at(choice.from.0, choice.from.1) else { return };
    let mut items = build(&app.state);
    let Some((&last, way)) = choice.way.split_last() else { return };
    for &i in way {
        let Some(item) = items.into_iter().nth(i) else { return };
        items = item.children;
    }
    if let Some(item) = items.into_iter().nth(last).filter(|item| item.enabled && item.label == choice.label) {
        let message = crate::playlist::run(app, item.cmd);
        if message.is_some() { app.state.message = message; }
    }
}

/// Entries chosen since the last call: (menu, flat item index) for `menus::pick`.
pub fn take_picks() -> Vec<(usize, usize)> {
    PICKS.with(|p| std::mem::take(&mut *p.borrow_mut()))
}

/// An item that opens `menu`.
fn with_submenu(mtm: MainThreadMarker, menu: Retained<NSMenu>) -> Retained<NSMenuItem> {
    let item = NSMenuItem::new(mtm);
    item.setTitle(&menu.title());
    item.setSubmenu(Some(&menu));
    item
}

/// The application menu: About, Settings (OPTIONS > General settings), the system's Services and Hide entries, Quit
/// (the same save and shutdown path as File > Exit). These keep their usual key equivalents.
fn app_menu(mtm: MainThreadMarker, target: &Target) -> Retained<NSMenu> {
    let app = NSApplication::sharedApplication(mtm);
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("AQUILA"));
    menu.setAutoenablesItems(false);
    let add = |title: &NSString, action: Option<Sel>, key: &NSString, mods: NSEventModifierFlags| {
        let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), title, action, key) };
        item.setKeyEquivalentModifierMask(mods);
        menu.addItem(&item);
        item
    };
    let cmd = NSEventModifierFlags::Command;
    // About and Settings are the menus' own entries.
    let own = |item: Retained<NSMenuItem>, at: Option<(usize, usize)>| {
        match at.filter(|&(m, i)| menus::item_at(m, i).is_some_and(|it| menus::works(m, it))) {
            Some((m, i)) => {
                unsafe { item.setTarget(Some(target)) };
                item.setTag(m as isize * PER_MENU + i as isize);
            }
            None => item.setEnabled(false),
        }
    };
    let named = |text: &'static str| NSString::from_str(words(text));
    own(add(&named("About AQUILA"), Some(sel!(pick:)), ns_string!(""), cmd), Some((menus::HELP_MENU, menus::HELP_ABOUT)));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let settings = menus::MENUS[menus::OPTIONS_MENU].cols.iter().flat_map(|(_, items)| items.iter()).position(|it| it.label == "General settings");
    own(add(&named("Settings…"), Some(sel!(pick:)), ns_string!(","), cmd), settings.map(|i| (menus::OPTIONS_MENU, i)));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let services = NSMenu::initWithTitle(NSMenu::alloc(mtm), &named("Services"));
    let item = add(&named("Services"), None, ns_string!(""), cmd);
    item.setSubmenu(Some(&services));
    app.setServicesMenu(Some(&services));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    add(&named("Hide AQUILA"), Some(sel!(hide:)), ns_string!("h"), cmd);
    add(&named("Hide Others"), Some(sel!(hideOtherApplications:)), ns_string!("h"), cmd | NSEventModifierFlags::Option);
    add(&named("Show All"), Some(sel!(unhideAllApplications:)), ns_string!(""), cmd);
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    // Return through run_app so audio and plug-in instances shut down before vendor finalizers.
    own(add(&named("Quit AQUILA"), Some(sel!(pick:)), ns_string!("q"), cmd), Some((0, menus::FILE_EXIT)));
    menu
}

pub(crate) fn dispatch(app: &mut crate::app::App, menu: usize, item: usize) {
    // As with the menus of the window: a dialog is answered first.
    if app.modal_open() { return; }
    app.act(menus::pick(menu, item));
    app.handle_close_request();
}

/// Exercise the application menu without showing a window (native plug-in shutdown check).
pub(crate) fn check_quit_item() -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let target: Retained<Target> = unsafe { msg_send![super(mtm.alloc::<Target>().set_ivars(())), init] };
    let menu = app_menu(mtm, &target);
    let index = menu.indexOfItemWithTitle(&NSString::from_str(words("Quit AQUILA")));
    if index < 0 { return false; }
    let Some(item) = menu.itemAtIndex(index) else { return false };
    if item.action() != Some(sel!(pick:)) || item.keyEquivalent().to_string() != "q"
        || item.keyEquivalentModifierMask() != NSEventModifierFlags::Command { return false }
    menu.performActionForItemAtIndex(index);
    let picks = take_picks();
    if picks != [(0, menus::FILE_EXIT)] { return false; }
    let mut app = crate::app::App::new(None);
    dispatch(&mut app, picks[0].0, picks[0].1);
    app.want_exit && !app.want_close
}

/// Fills `menu` (one of the bar's) with its entries from `MODEL`.
fn fill(target: &Target, menu: &NSMenu) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(index) = BAR.with(|b| b.borrow().as_ref().and_then(|(menus, _)| menus.iter().position(|m| std::ptr::eq(&**m, menu)))) else { return };
    let Some(model) = MODEL.with(|m| m.borrow().get(index).cloned()) else { return };
    menu.removeAllItems();
    WAYS.with(|w| w.borrow_mut().clear());
    // Section headers (macOS 14 and later) are system ones; earlier ones are greyed-out entries.
    let headers = AnyClass::get(c"NSMenuItem").is_some_and(|c| c.class_method(sel!(sectionHeaderWithTitle:)).is_some());
    for row in &model.rows {
        let title = NSString::from_str(&words(&row.label).replace("...", "…"));
        let item = match row.kind {
            Kind::Sep => NSMenuItem::separatorItem(mtm),
            Kind::Head if headers => NSMenuItem::sectionHeaderWithTitle(&title, mtm),
            Kind::Head => {
                let item = NSMenuItem::new(mtm);
                item.setTitle(&title);
                item.setEnabled(false);
                item
            }
            Kind::Item => {
                let item = NSMenuItem::new(mtm);
                item.setTitle(&title);
                if let Some((key, mods)) = key_equivalent(row.shortcut) {
                    item.setKeyEquivalent(&NSString::from_str(&key));
                    item.setKeyEquivalentModifierMask(mods);
                }
                item.setEnabled(row.enabled);
                if let Some((m, i)) = row.pick {
                    unsafe {
                        item.setTarget(Some(target));
                        item.setAction(Some(sel!(pick:)));
                    }
                    item.setTag(m as isize * PER_MENU + i as isize);
                }
                if let Some(at) = row.sub {
                    let items = SUBS.with(|s| s.borrow().0.iter().find(|(from, _)| *from == at).map(|(_, items)| items.clone()));
                    let sub = submenu(mtm, target, at, &mut Vec::new(), &items.unwrap_or_default());
                    item.setSubmenu(Some(&sub));
                }
                // NSControlStateValueOn / Off.
                item.setState(isize::from(matches!(row.mark, Mark::Check(true) | Mark::Radio(true))));
                item
            }
        };
        menu.addItem(&item);
    }
}

/// The submenu of the ▸ entry `from`, or of its entry down `way`.
fn submenu(mtm: MainThreadMarker, target: &Target, from: (usize, usize), way: &mut Vec<usize>, items: &[PItem]) -> Retained<NSMenu> {
    use crate::playlist::{Cmd, Mark};
    let language = crate::prefs::language::Language::current();
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    let headers = AnyClass::get(c"NSMenuItem").is_some_and(|c| c.class_method(sel!(sectionHeaderWithTitle:)).is_some());
    for (i, it) in items.iter().enumerate() {
        let title = NSString::from_str(&it.display_label(language).replace("...", "…"));
        if it.sep || it.col {
            if menu.numberOfItems() > 0 { menu.addItem(&NSMenuItem::separatorItem(mtm)); }
            continue;
        }
        if it.head && headers {
            menu.addItem(&NSMenuItem::sectionHeaderWithTitle(&title, mtm));
            continue;
        }
        let item = NSMenuItem::new(mtm);
        item.setTitle(&title);
        item.setEnabled(it.enabled && !it.head && !matches!(it.cmd, Cmd::NotYet(_)));
        item.setState(isize::from(matches!(it.mark, Mark::Check(true) | Mark::Radio(true))));
        way.push(i);
        if !it.children.is_empty() {
            item.setSubmenu(Some(&submenu(mtm, target, from, way, &it.children)));
        } else {
            if let Some((key, mods)) = key_equivalent(it.key) {
                item.setKeyEquivalent(&NSString::from_str(&key));
                item.setKeyEquivalentModifierMask(mods);
            }
            let tag = WAYS.with(|w| {
                let mut w = w.borrow_mut();
                w.push(Choice { from, way: way.clone(), label: it.label.to_string() });
                -(w.len() as isize)
            });
            unsafe {
                item.setTarget(Some(target));
                item.setAction(Some(sel!(pick:)));
            }
            item.setTag(tag);
        }
        way.pop();
        menu.addItem(&item);
    }
    menu
}

/// Keys the application menu keeps (`app_menu`), which macOS users expect there: Hide (Command+H), Hide Others, Quit,
/// Settings. A shortcut of the window's menus on one of them is not shown (Ctrl+H, TOOLS > Stop sound, would be
/// Command+H: the key hides Lemon Studio).
const RESERVED: &[(&str, NSEventModifierFlags)] = &[
    ("h", NSEventModifierFlags::Command),
    ("h", NSEventModifierFlags::Command.union(NSEventModifierFlags::Option)),
    ("q", NSEventModifierFlags::Command),
    (",", NSEventModifierFlags::Command),
];

/// A shortcut as `MENUS` writes it ("Shift+Ctrl+S", "Alt+F8", "F5") as a menu key equivalent: the key, and Command for
/// Ctrl, Option for Alt. `None` for keys a menu cannot show, and for the application menu's own (`RESERVED`).
fn key_equivalent(shortcut: &str) -> Option<(String, NSEventModifierFlags)> {
    let mut parts: Vec<&str> = shortcut.split('+').collect();
    let key = parts.pop().filter(|k| !k.is_empty())?;
    let mut mods = NSEventModifierFlags::empty();
    for p in parts {
        mods |= match p {
            "Ctrl" => NSEventModifierFlags::Command,
            "Shift" => NSEventModifierFlags::Shift,
            "Alt" => NSEventModifierFlags::Option,
            _ => return None,
        };
    }
    // AppKit's function key characters (`NSUpArrowFunctionKey` ...).
    let function = |code: u32| char::from_u32(code).map(String::from);
    let key = match key {
        "Up" => function(0xF700)?,
        "Down" => function(0xF701)?,
        "Left" => function(0xF702)?,
        "Right" => function(0xF703)?,
        "Ins" => function(0xF727)?,
        "Del" => function(0xF728)?,
        f if f.len() > 1 && f.starts_with('F') => function(0xF703 + f[1..].parse::<u32>().ok().filter(|n| (1..=24).contains(n))?)?,
        k if k.chars().count() == 1 => k.to_lowercase(),
        _ => return None,
    };
    (!RESERVED.iter().any(|&(k, m)| k == key && m == mods)).then_some((key, mods))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_become_key_equivalents() {
        let k = |s| key_equivalent(s).map(|(k, m)| (k.chars().map(|c| c as u32).collect::<Vec<_>>(), m));
        assert_eq!(k("Ctrl+O"), Some((vec!['o' as u32], NSEventModifierFlags::Command)));
        assert_eq!(k("Shift+Ctrl+S"), Some((vec!['s' as u32], NSEventModifierFlags::Shift | NSEventModifierFlags::Command)));
        assert_eq!(k("F5"), Some((vec![0xF708], NSEventModifierFlags::empty())));
        assert_eq!(k("Alt+F8"), Some((vec![0xF70B], NSEventModifierFlags::Option)));
        assert_eq!(k("Shift+Ctrl+Up"), Some((vec![0xF700], NSEventModifierFlags::Shift | NSEventModifierFlags::Command)));
        assert_eq!(k(""), None);
        // The application menu's keys stay its own: TOOLS > Stop sound shows no shortcut.
        assert_eq!(k("Ctrl+H"), None);
        assert!(k("Shift+Ctrl+H").is_some());
    }
}
