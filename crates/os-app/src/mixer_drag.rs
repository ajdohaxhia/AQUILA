// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{
    app::App,
    mixer::{self, TrackCopyMode},
    mixer_presets::{self, Command, Faders, Scope},
    playlist::{Cmd, PItem},
};

pub(crate) const VISIBILITY: &str = "visible_mixer-preset-drag";
/// Copy an effect from its slot to the end of another insert's signal chain.
pub(crate) fn append_effect(app: &mut App, from: u16, slot: u8, destination: u16) -> Result<(), String> {
    app.mixer_tick();
    let target = mixer::track(&app.state, destination).ok_or("Select a Mixer insert.")?;
    let mut next = None;
    for key in mixer::user_slots(&app.state, destination) {
        if target.slots[usize::from(key)].is_some() {
            next = None;
        } else if next.is_none() {
            next = Some(key);
        }
    }
    let next = next.ok_or("There is no room after the last effect on this insert.")?;
    crate::plugin_picker::chains::copy_slot_to(app, from, slot, &[(destination, Some(next))])
}

pub(crate) const EFFECT_MENU: &str = "visible_mixer-effect-presets";

#[derive(Debug, Clone, Copy)]
pub(crate) enum Source {
    Copy(u16, TrackCopyMode),
    State(u16, Faders, bool),
    Effect(usize),
}

pub(crate) fn source(item: &PItem) -> Option<Source> {
    if let Cmd::Mixer(mixer::MCmd::CopyTrack(n, mode)) = item.cmd {
        return Some(Source::Copy(n, mode));
    }
    if !crate::workspace_visibility::shown(VISIBILITY) {
        return None;
    }
    match item.cmd {
        Cmd::Mixer(mixer::MCmd::StatePreset(Command::Save(Scope::Track(n), faders, plugins))) => {
            Some(Source::State(n, faders, plugins))
        }
        Cmd::Preset(crate::presets::PCmd::SaveAs(key)) if crate::plugins::fx_of(key).is_some() => {
            Some(Source::Effect(key))
        }
        _ if !item.children.is_empty() => track_save_tree(item),
        _ => None,
    }
}

fn track_save_tree(item: &PItem) -> Option<Source> {
    if item.children.is_empty() {
        return match item.cmd {
            Cmd::Mixer(mixer::MCmd::StatePreset(Command::Save(
                Scope::Track(n),
                faders,
                plugins,
            ))) => Some(Source::State(n, faders, plugins)),
            _ => None,
        };
    }
    let mut first = None;
    for child in item.children.iter().filter(|c| !c.head && !c.sep && !c.col) {
        let next @ Source::State(n, _, _) = track_save_tree(child)? else {
            return None;
        };
        if first.is_some_and(|s| matches!(s, Source::State(other, _, _) if other != n)) {
            return None;
        }
        if first.is_none() {
            first = Some(next);
        }
    }
    first
}

impl Source {
    pub(crate) fn label(self) -> String {
        match self {
            Self::Copy(_, mode) => format!("Copy {}", mode.label().to_lowercase()),
            Self::State(..) => "Copy Mixer track state".into(),
            Self::Effect(_) => "Copy effect preset".into(),
        }
    }

    pub(crate) fn finish(
        self,
        app: &mut App,
        destination: u16,
        slot: Option<u8>,
    ) -> Option<String> {
        match self {
            Self::Copy(from, mode) => mixer::drag_track_copy(app, from, destination, mode),
            Self::State(from, faders, plugins) => {
                mixer_presets::drag_track(app, from, destination, faders, plugins)
            }
            Self::Effect(key) => {
                let (from, source_slot) = crate::plugins::fx_of(key)?;
                let destinations = if let Some(slot) = slot {
                    if from == destination && source_slot == slot {
                        return None;
                    }
                    vec![(destination, Some(slot))]
                } else {
                    let targets = mixer::targets(&app.state, destination);
                    let own_only = targets.len() == 1 && targets[0] == from;
                    targets
                        .into_iter()
                        .filter(|&n| n != from || own_only)
                        .map(|n| (n, None))
                        .collect()
                };
                Some(
                    match crate::plugin_picker::chains::copy_slot_to(
                        app,
                        from,
                        source_slot,
                        &destinations,
                    ) {
                        Ok(()) => "Copied effect preset".into(),
                        Err(error) => error,
                    },
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        app::{Action, App, Win},
        mixer::{self, MCmd, MHit},
        mixer_presets::{Command, Faders, Scope},
        playlist::{Cmd, PItem},
    };
    use os_ui::{Canvas, Rect};

    fn app() -> App {
        let mut app = App::new(None);
        app.transport.shutdown();
        app.state.project = crate::app::test_project();
        crate::playlist::arr_mut(&mut app.state);
        app.state.z = vec![Win::Mixer];
        app.state.show_browser = false;
        app.state.startup_layout_pending = false;
        app.plugins = crate::plugins::Plugins::builtins();
        app.state.selected_mixer = 1;
        app.state.project.mixer[1].name = Some("Source insert".into());
        app.state.project.mixer[1].volume = Some(0.61);
        let index = app
            .plugins
            .effects
            .iter()
            .position(|p| p.desc.name == crate::plugins::LEMON_EQ)
            .unwrap();
        mixer::run(&mut app, MCmd::AddEffect(0, index));
        app.mixer_tick();
        let mut eq = lemon_parametric_eq_2::params::default_state();
        lemon_parametric_eq_2::params::set_field(&mut eq, 1, -630);
        assert!(app.plugins.set_state(
            crate::plugins::fx_key(1, 0),
            &lemon_parametric_eq_2::params::plugin_state_from_fl(&eq)
        ));
        app.state.project.mixer[1].slot_on[0] = false;
        app.state.project.mixer[1].slot_mix[0] = 0.42;
        app.state
            .mixer
            .slot_appearance
            .insert((1, 0), "Preset source".into());
        app.store_builtin_states();
        app
    }

    fn row(app: &App, action: &Action) -> Rect {
        app.hits
            .iter()
            .rev()
            .find(|h| &h.action == action)
            .unwrap_or_else(|| panic!("missing {action:?}"))
            .rect
    }

    fn menu(app: &mut App, canvas: &mut Canvas, wanted: &Cmd) -> Rect {
        menu_item(app, canvas, &|item| &item.cmd == wanted)
    }

    fn menu_item(app: &mut App, canvas: &mut Canvas, wanted: &dyn Fn(&PItem) -> bool) -> Rect {
        fn path(items: &[PItem], wanted: &dyn Fn(&PItem) -> bool) -> Option<Vec<usize>> {
            for (i, item) in items.iter().enumerate() {
                if wanted(item) {
                    return Some(vec![i]);
                }
                if let Some(mut found) = path(&item.children, wanted) {
                    found.insert(0, i);
                    return Some(found);
                }
            }
            None
        }
        let path = path(&app.state.playlist.popup.as_ref().unwrap().items, wanted)
            .expect("command in actual menu");
        for (depth, &index) in path.iter().enumerate() {
            app.paint(canvas, None);
            let action = match depth {
                0 => Action::PlPopup(index),
                1 => Action::PlPopupSub(index),
                d => Action::PlPopupDeep(d, index),
            };
            let r = row(app, &action);
            if depth + 1 == path.len() {
                return r;
            }
            app.mouse_move(r.cx(), r.cy());
            app.mouse_down();
            app.mouse_up();
        }
        unreachable!()
    }

    #[test]
    fn direct_slot_drag_copies_effect_to_the_end_and_opens_slot_eleven() {
        let mut app = app();
        mixer::set_regular_layout(&mut app.state, mixer::WIDE);
        let source_fx = app.state.project.mixer[1].slots[0].clone().unwrap();
        for slot in 0..10 { app.state.project.mixer[2].slots[slot] = Some(source_fx.clone()); }
        let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let source = row(&app, &Action::Mix(MHit::SlotName(0)));
        let destination = row(&app, &Action::Mix(MHit::Strip(2)));
        drag(&mut app, source, destination);
        assert!(app.state.project.mixer[2].slots[10].is_none());
        assert!(app.state.project.mixer[2].slots[11].is_some());
        assert_eq!(app.state.project.mixer[2].slot_mix[11], 0.42);
        assert_eq!(app.state.project.mixer[1].slots[0].as_ref(), Some(&source_fx));
        assert!(mixer::slot_count(&app.state, 2) >= 11);
        crate::history::undo(&mut app.state).unwrap();
        assert!(app.state.project.mixer[2].slots[11].is_none());
        crate::history::redo(&mut app.state).unwrap();
        assert!(app.state.project.mixer[2].slots[11].is_some());
    }

    #[test]
    fn save_track_menu_drag_clones_single_and_selected_targets_with_one_undo() {
        for layout in [mixer::WIDE, mixer::TRADITIONAL, crate::rack_mixer::VIEW] {
            for (group, own_drop) in [(false, false), (true, false), (true, true)] {
                let mut app = app();
                mixer::set_regular_layout(&mut app.state, layout);
                let mut canvas = Canvas::new(1920, 1080, 1.).unwrap();
                app.state.mixer.sel = if group { vec![1, 2, 3] } else { vec![1] };
                app.paint(&mut canvas, None);
                let source = row(&app, &Action::Mix(MHit::Strip(1)));
                app.mouse_move(source.cx(), source.y + 20.);
                assert!(mixer::right(&mut app, MHit::Strip(1)));
                let save = menu(
                    &mut app,
                    &mut canvas,
                    &Cmd::Mixer(MCmd::StatePreset(Command::Save(
                        Scope::Track(1),
                        Faders::Current,
                        true,
                    ))),
                );
                let before = app.state.project.clone();
                let destination = row(
                    &app,
                    &Action::Mix(MHit::Strip(if own_drop { 1 } else { 2 })),
                );
                app.mouse_move(save.cx(), save.cy());
                app.mouse_down();
                app.mouse_move(destination.cx(), destination.cy());
                app.mouse_up();
                assert_eq!(mixer::name(&app.state, 2), "Source insert");
                if group {
                    assert_eq!(mixer::name(&app.state, 3), "Source insert");
                } else {
                    assert_eq!(app.state.project.mixer[3], before.mixer[3]);
                }
                assert_eq!(app.state.project.mixer[1], before.mixer[1]);
                let copied = &app.state.project.mixer[2];
                assert_eq!(copied.volume, Some(0.61));
                assert_eq!((copied.slot_on[0], copied.slot_mix[0]), (false, 0.42));
                assert!(copied.slots[0].is_some());
                let after = app.state.project.clone();
                crate::history::undo(&mut app.state);
                assert_eq!(app.state.project, before);
                crate::history::redo(&mut app.state);
                assert_eq!(app.state.project, after);
                let file = os_flp::project::create(&after).unwrap();
                app.state.project = os_flp::project::load(&file).unwrap();
                assert_eq!(mixer::name(&app.state, 2), "Source insert");
                assert_eq!(app.state.project.mixer[2].slot_mix[0], 0.42);
            }
        }
    }

    #[test]
    fn customized_save_folders_keep_drag_behavior_without_turning_load_folders_into_drags() {
        let save = PItem::new(
            "My renamed action",
            Cmd::Mixer(MCmd::StatePreset(Command::Save(
                Scope::Track(1),
                Faders::Unity,
                false,
            ))),
        );
        let folder = PItem::sub("My track tools", vec![PItem::sub("Levels", vec![save])]);
        assert!(matches!(
            super::source(&folder),
            Some(super::Source::State(1, Faders::Unity, false))
        ));
        let mixed = PItem::sub(
            "Presets",
            vec![
                folder,
                PItem::new(
                    "Load",
                    Cmd::Mixer(MCmd::StatePreset(Command::Browse(Scope::Track(1)))),
                ),
            ],
        );
        assert!(super::source(&mixed).is_none());
    }

    fn open_track(app: &mut App, canvas: &mut Canvas, faders: Faders, plugins: bool) -> Rect {
        app.state.selected_mixer = 1;
        app.paint(canvas, None);
        let source = row(app, &Action::Mix(MHit::Strip(1)));
        app.mouse_move(source.cx(), source.y + 20.);
        assert!(mixer::right(app, MHit::Strip(1)));
        menu(
            app,
            canvas,
            &Cmd::Mixer(MCmd::StatePreset(Command::Save(
                Scope::Track(1),
                faders,
                plugins,
            ))),
        )
    }

    fn drag(app: &mut App, source: Rect, destination: Rect) {
        app.mouse_move(source.cx(), source.cy());
        app.mouse_down();
        app.mouse_move(destination.cx(), destination.cy());
        app.mouse_up();
    }

    #[test]
    fn save_menu_click_cancel_visibility_and_fader_options_keep_their_normal_behavior() {
        use crate::dialog::{Body, Reply};
        use winit::keyboard::{Key, NamedKey};
        let mut app = app();
        let mut canvas = Canvas::new(1920, 1080, 1.).unwrap();
        crate::dialog::fake::live(true);
        let save = open_track(&mut app, &mut canvas, Faders::Current, true);
        app.mouse_move(save.cx(), save.cy());
        app.mouse_down();
        app.mouse_up();
        assert!(matches!(
            app.state.dialogs.last().map(|d| &d.body),
            Some(Body::File(_))
        ));
        app.answer(Reply::File(None));
        let save = open_track(&mut app, &mut canvas, Faders::Current, true);
        let before = app.state.project.clone();
        let destination = row(&app, &Action::Mix(MHit::Strip(2)));
        app.mouse_move(save.cx(), save.cy());
        app.mouse_down();
        app.mouse_move(destination.cx(), destination.cy());
        app.key(&Key::Named(NamedKey::Escape), false, false);
        app.mouse_up();
        assert_eq!(app.state.project, before);
        assert!(app.state.browser_drag.is_none() && app.drag.is_none());
        let save = open_track(&mut app, &mut canvas, Faders::Current, true);
        drag(&mut app, save, Rect::new(5., 5., 4., 4.));
        assert_eq!(app.state.project, before);
        let save = open_track(&mut app, &mut canvas, Faders::Unity, false);
        let original_slots = app.state.project.mixer[2].slots.clone();
        drag(&mut app, save, destination);
        assert_eq!(app.state.project.mixer[2].volume, Some(0.8));
        assert_eq!(app.state.project.mixer[2].slots, original_slots);
        crate::history::undo(&mut app.state);
        assert_eq!(app.state.project, before);
        let save = open_track(&mut app, &mut canvas, Faders::Current, true);
        crate::workspace_visibility::toggle(super::VISIBILITY);
        app.mouse_move(save.cx(), save.cy());
        app.mouse_down();
        assert!(app.drag.is_none());
        app.mouse_up();
        assert!(matches!(
            app.state.dialogs.last().map(|d| &d.body),
            Some(Body::File(_))
        ));
        app.answer(Reply::File(None));
        crate::workspace_visibility::toggle(super::VISIBILITY);
        app.state.selected_mixer = 1;
        assert!(mixer::right(&mut app, MHit::Strip(1)));
        let parent = menu_item(&mut app, &mut canvas, &|item| {
            item.label == "Save mixer track state"
        });
        drag(&mut app, parent, destination);
        assert_eq!(mixer::name(&app.state, 2), "Source insert");
        crate::dialog::fake::live(false);
    }

    #[test]
    fn save_track_drag_rejects_locked_groups_and_feedback_without_partial_changes() {
        let mut app = app();
        app.state.mixer.sel = vec![1, 2, 3];
        app.state.project.mixer[3].edit_locked = true;
        let before = app.state.project.clone();
        let message =
            crate::mixer_presets::drag_track(&mut app, 1, 2, Faders::Current, true).unwrap();
        assert!(message.contains("locked") || message.contains("Unlock"));
        assert_eq!(app.state.project, before);
        app.state.project.mixer[3].edit_locked = false;
        app.state.project.mixer[1].routes = vec![2];
        let before = app.state.project.clone();
        let message =
            crate::mixer_presets::drag_track(&mut app, 1, 2, Faders::Current, true).unwrap();
        assert!(message.contains("own destination") || message.contains("feedback"));
        assert_eq!(app.state.project, before);
    }

    #[test]
    fn effect_save_menu_drag_copies_slots_tracks_groups_and_replaces_with_one_undo() {
        for (explicit_slot, group, occupied) in [
            (true, false, false),
            (true, false, true),
            (false, false, false),
            (false, true, false),
        ] {
            let mut app = app();
            if occupied {
                let index = app
                    .plugins
                    .effects
                    .iter()
                    .position(|p| p.desc.name == crate::plugins::LEMON_EQ)
                    .unwrap();
                mixer::run(&mut app, MCmd::AddEffect(1, index));
                app.mixer_tick();
                app.state
                    .mixer
                    .slot_appearance
                    .insert((1, 1), "Old effect".into());
                app.store_builtin_states();
            }
            app.state.mixer.sel = if group { vec![1, 2, 3] } else { vec![1] };
            let mut canvas = Canvas::new(1920, 1080, 1.).unwrap();
            app.paint(&mut canvas, None);
            let source_state = app.plugins.state(crate::plugins::fx_key(1, 0)).unwrap();
            assert!(mixer::right(&mut app, MHit::SlotArrow(0)));
            let save = menu(
                &mut app,
                &mut canvas,
                &Cmd::Preset(crate::presets::PCmd::SaveAs(crate::plugins::fx_key(1, 0))),
            );
            let target = if explicit_slot {
                row(&app, &Action::Mix(MHit::SlotName(1)))
            } else {
                row(&app, &Action::Mix(MHit::Strip(2)))
            };
            let before = app.state.project.clone();
            drag(&mut app, save, target);
            let (n, k) = if explicit_slot { (1, 1) } else { (2, 0) };
            let copied = &app.state.project.mixer[n as usize];
            assert!(copied.slots[k].is_some());
            assert_eq!((copied.slot_on[k], copied.slot_mix[k]), (false, 0.42));
            assert_eq!(
                app.plugins
                    .state(crate::plugins::fx_key(n, k as u8))
                    .unwrap(),
                source_state
            );
            assert_eq!(
                app.state
                    .mixer
                    .slot_appearance
                    .get(&(n, k as u8))
                    .unwrap()
                    .label
                    .as_deref(),
                Some("Preset source")
            );
            assert_eq!(
                app.state.project.mixer[1].slots[0],
                before.mixer[1].slots[0]
            );
            if group {
                assert!(app.state.project.mixer[3].slots[0].is_some());
            }
            let after = app.state.project.clone();
            crate::history::undo(&mut app.state);
            assert_eq!(app.state.project, before);
            crate::history::redo(&mut app.state);
            assert_eq!(app.state.project, after);
            let file = os_flp::project::create(&after).unwrap();
            let reopened = os_flp::project::load(&file).unwrap();
            assert_eq!(reopened.mixer[n as usize].slot_mix[k], 0.42);
            assert!(reopened.mixer[n as usize].slots[k].is_some());
        }
    }

    #[test]
    fn effect_preset_click_visibility_and_failed_group_copy_preserve_existing_effects() {
        let mut app = app();
        let mut canvas = Canvas::new(1920, 1080, 1.).unwrap();
        app.paint(&mut canvas, None);
        assert!(mixer::right(&mut app, MHit::SlotArrow(0)));
        let save = menu(
            &mut app,
            &mut canvas,
            &Cmd::Preset(crate::presets::PCmd::SaveAs(crate::plugins::fx_key(1, 0))),
        );
        crate::dialog::fake::live(true);
        app.mouse_move(save.cx(), save.cy());
        app.mouse_down();
        app.mouse_up();
        assert!(matches!(
            app.state.dialogs.last().map(|d| &d.body),
            Some(crate::dialog::Body::File(_))
        ));
        app.answer(crate::dialog::Reply::File(None));
        crate::dialog::fake::live(false);
        app.state.project.mixer[3].edit_locked = true;
        let before = app.state.project.clone();
        assert!(
            crate::plugin_picker::chains::copy_slot_to(&mut app, 1, 0, &[(2, None), (3, None)])
                .is_err()
        );
        assert_eq!(app.state.project, before);
        app.state.project.mixer[3].edit_locked = false;
        let effect = app.state.project.mixer[1].slots[0].clone();
        app.state.project.mixer[3].slots.fill(effect);
        app.sync_effects();
        app.store_builtin_states();
        let before = app.state.project.clone();
        assert!(
            crate::plugin_picker::chains::copy_slot_to(&mut app, 1, 0, &[(2, None), (3, None)])
                .is_err()
        );
        assert_eq!(app.state.project, before);
        crate::workspace_visibility::toggle(super::EFFECT_MENU);
        assert!(mixer::right(&mut app, MHit::SlotArrow(0)));
        assert!(
            !app.state
                .playlist
                .popup
                .as_ref()
                .unwrap()
                .items
                .iter()
                .any(|i| i.label == "Presets")
        );
    }
}
