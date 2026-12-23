// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::{
    history, mixer,
    plugin_menu::{self, PlugCmd},
};
fn app() -> (App, usize) {
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
    crate::playlist::arr_mut(&mut a.state);
    a.plugins.effects = plugins::builtin_effects();
    a.state.plugdb.rebuild(&a.state.session.plugins);
    a.state.selected_mixer = 1;
    let i = a.plugins.effect_index(core::NAME).unwrap();
    assert!(a.plugins.effect_ready(i));
    assert!(include_str!("../../assets/native-effects-groups.json").contains("ML Patch"));
    plugin_menu::run(
        &mut a,
        PlugCmd::Effect {
            index: i,
            slot: Some(0),
        },
    );
    a.mixer_tick();
    a.params_tick();
    let key = plugins::fx_key(1, 0);
    assert!(form(&a.state).is_some());
    (a, key)
}
#[test]
fn ml_patch_preset_restore_updates_linked_macro_base_and_history() {
    use os_model::modulation::{Plugin,Owner,Route,Source};
    let (mut a,key)=app();let g=graph(&a,key).unwrap();
    g.lock().unwrap().set_macro(0,0.4);
    let mut modulation=Plugin::new(Owner::Effect(1,0));
    modulation.sources=vec![Source::default()];
    modulation.routes=vec![Route{source:0,parameter:0,base:0.4,amount:0.2}];
    a.state.project.plugin_modulation=vec![modulation];a.state.history.reset();
    let mut preset=g.lock().unwrap().snapshot().unwrap();preset.macros[0].value=0.7;
    let bytes=serde_json::to_vec(&serde_json::json!({"plugin":{"patch":preset}})).unwrap();
    crate::presets::restore_state(&mut a,key,&bytes).unwrap();
    assert_eq!(crate::params::edit_value(&a.state,key,0),Some(0.7));
    assert_eq!(g.lock().unwrap().doc.macros[0].value,0.7);
    assert_eq!(a.state.history.len(),1);
    history::undo(&mut a.state);
    assert_eq!(crate::params::edit_value(&a.state,key,0),Some(0.4));
    assert_eq!(g.lock().unwrap().doc.macros[0].value,0.4);
    history::redo(&mut a.state);
    assert_eq!(crate::params::edit_value(&a.state,key,0),Some(0.7));
    assert_eq!(g.lock().unwrap().doc.macros[0].value,0.7);
    assert!(crate::presets::restore_state(&mut a,key,b"invalid").is_err());
    assert_eq!(crate::params::edit_value(&a.state,key,0),Some(0.7));
}
#[test]
fn ml_patch_normal_picker_project_preset_undo_and_visibility() {
    let (mut a, key) = app();
    let balance = a.plugins.effect_index("ML Balance").unwrap();
    command(&mut a, Command::Choose(balance));
    let g = graph(&a, key).unwrap();
    assert_eq!(g.lock().unwrap().doc.nodes.len(), 1);
    let saved = a.plugins.state(key).unwrap();
    history::undo(&mut a.state);
    assert_eq!(g.lock().unwrap().doc.nodes.len(), 0);
    history::redo(&mut a.state);
    assert_eq!(g.lock().unwrap().doc.nodes.len(), 1);
    let mut p = a.state.project.clone();
    crate::project_plugins::store_hosted(&mut p, &a.plugins).unwrap();
    let file = os_flp::project::create(&p).unwrap();
    let p = os_flp::project::load(&file).unwrap();
    let mut b = App::new(None);
    b.plugins.effects = plugins::builtin_effects();
    b.state.session.project = crate::locked::Locked::new(p);
    b.sync_effects();
    assert_eq!(
        b.plugins.state(key).expect(&format!(
            "reopen: {:?}, slots {:?}, failed {:?}",
            b.state.message,
            b.state
                .project
                .mixer
                .iter()
                .flat_map(|m| m.slots.iter().filter_map(move |s| s.as_ref().map(|s| (
                    m.index,
                    s.name.clone(),
                    s.state.len(),
                    s.state.iter().take(12).copied().collect::<Vec<_>>()
                ))))
                .collect::<Vec<_>>(),
            b.fx_failed
        )),
        saved
    );
    let d = core::descriptor();
    let h = crate::presets::Header {
        plugin: d.name.clone(),
        id: d.uid(),
        format: d.format.as_str().into(),
        body: String::new(),
    };
    let encoded = crate::presets::encode(&h, &saved);
    let (_, blob) = crate::presets::decode(&encoded).unwrap();
    assert_eq!(blob, saved);
    command(&mut a, Command::Choose(balance));
    assert_eq!(g.lock().unwrap().doc.nodes.len(), 2);
    crate::presets::restore_state(&mut a, key, blob).unwrap();
    assert_eq!(g.lock().unwrap().doc.nodes.len(), 1);
    history::undo(&mut a.state);
    assert_eq!(g.lock().unwrap().doc.nodes.len(), 2);
    history::redo(&mut a.state);
    assert_eq!(a.plugins.state(key).unwrap(), saved);
    if let Some(out) = std::env::var_os("ML_PATCH_RENDER_DIR") {
        let path = std::path::PathBuf::from(out).join("ml-patch-roundtrip.lmn");
        a.save_to(path.clone());
        let loaded =
            os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(path).unwrap()).unwrap())
                .unwrap();
        assert!(
            loaded
                .mixer
                .iter()
                .any(|m| m.slots.iter().flatten().any(|s| s.name == core::NAME))
        );
    }
    for flag in [RACK_VISIBILITY, FACTORY_VISIBILITY] {
        crate::settings_file::set_flag(flag, false);
        let mut canvas = os_ui::Canvas::new(1200, 780, 1.).unwrap();
        a.paint(&mut canvas, None);
        assert!(
            a.hits
                .iter()
                .any(|h| h.action == Action::Dlg(DHit::Patch(Command::Add)))
        );
        if flag == RACK_VISIBILITY {
            assert!(
                !a.hits
                    .iter()
                    .any(|h| matches!(h.action, Action::Dlg(DHit::Patch(Command::PickEffect(_)))))
            );
        } else {
            assert!(
                !a.hits
                    .iter()
                    .any(|h| h.action == Action::Dlg(DHit::Patch(Command::Factory)))
            );
        }
        crate::settings_file::set_flag(flag, true);
        assert_eq!(a.plugins.state(key).unwrap(), saved);
    }
    crate::settings_file::set_flag(VISIBILITY, false);
    a.state.plugdb.rebuild(&a.state.session.plugins);
    assert!(
        !a.state
            .plugdb
            .lists
            .fx
            .iter()
            .any(|e| e.label == core::NAME)
    );
    assert_eq!(a.plugins.state(key).unwrap(), saved);
    crate::settings_file::set_flag(VISIBILITY, true);
    a.state.plugdb.rebuild(&a.state.session.plugins);
    assert_eq!(
        mixer::track(&a.state, 1).unwrap().slots[0]
            .as_ref()
            .unwrap()
            .name,
        core::NAME
    );
}
#[test]
fn ml_patch_map_connections_drag_cancel_and_scaled_render() {
    let (mut a, key) = app();
    let balance = a.plugins.effect_index("ML Balance").unwrap();
    command(&mut a, Command::Choose(balance));
    let g = graph(&a, key).unwrap();
    command(&mut a, Command::Out(2));
    command(&mut a, Command::In(2, false));
    assert!(
        form(&a.state)
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("Invalid")
    );
    assert_eq!(g.lock().unwrap().doc.edges.len(), 2);
    command(&mut a, Command::Out(0));
    command(&mut a, Command::In(1, false));
    assert_eq!(g.lock().unwrap().doc.edges.len(), 3);
    command(&mut a, Command::Undo);
    assert_eq!(g.lock().unwrap().doc.edges.len(), 2);
    command(&mut a, Command::Redo);
    assert_eq!(g.lock().unwrap().doc.edges.len(), 3);
    let old = g.lock().unwrap().doc.nodes[0].x;
    command(&mut a, Command::Select(2));
    motion(&mut a, 550., 350.);
    super::key(&mut a, &Key::Named(NamedKey::Escape), false, false);
    assert_eq!(g.lock().unwrap().doc.nodes[0].x, old);
    for (design, graphite, smooth, aero) in [
        (os_theme::Design::Lemon, false, false, false),
        (os_theme::Design::Citrus, false, false, false),
        (os_theme::Design::Citrus, true, false, false),
        (os_theme::Design::Citrus, true, true, false),
        (os_theme::Design::Citrus, true, false, true),
    ] {
        a.set_design(design, false);
        a.state.graphite = graphite;
        a.state.ml_smooth = smooth;
        if aero { a.set_featured(crate::vintage::Featured::FlAero, false); }
        for scale in [1., 1.5, 2.] {
            a.state.screen = (1200., 780.);
            let mut c =
                os_ui::Canvas::new((1200. * scale) as u32, (780. * scale) as u32, scale).unwrap();
            a.paint(&mut c, None);
            assert!(
                a.hits
                    .iter()
                    .any(|h| h.action == Action::Dlg(DHit::Patch(Command::Out(0))))
            );
            if let Some(out) = std::env::var_os("ML_PATCH_RENDER_DIR") {
                let appearance = if aero {
                    "ML Aero".to_owned()
                } else if smooth {
                    "ML Smooth".to_owned()
                } else if graphite {
                    "Graphite".to_owned()
                } else {
                    format!("{design:?}")
                };
                c.pixmap
                    .save_png(
                        std::path::PathBuf::from(out)
                            .join(format!("ml-patch-{appearance}-{scale}.png")),
                    )
                    .unwrap();
            }
        }
    }
}

#[test]
fn factory_patches_run_from_the_mixer_and_reopen_with_their_sound() {
    fn signal(g: &mut Graph) -> Vec<f32> {
        g.reset();
        let mut l = vec![0.; g.rate as usize];
        let mut r = l.clone();
        for i in 512..4096 {
            l[i] = (i as f32 * 0.0576).sin() * 0.22;
            r[i] = (i as f32 * 0.0231).sin() * 0.18;
        }
        g.process(g.rate, &mut l, &mut r);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        l
    }
    let (mut a, key) = app();
    let graph = graph(&a, key).unwrap();
    let dry = signal(&mut graph.lock().unwrap());
    assert!(dry.iter().any(|v| v.abs() > 0.03));
    for (i, p) in factory::PATCHES.iter().enumerate() {
        command(&mut a, Command::ApplyFactory(i));
        assert!(
            form(&a.state).unwrap().error.is_none(),
            "{:?}",
            form(&a.state).unwrap().error
        );
        let mut g = graph.lock().unwrap();
        assert_eq!(g.doc.nodes.len(), p.effects.len());
        assert!(g.doc.nodes.iter().all(|n| g.plugin(n.id).is_some()));
        assert!(g.doc.macros.iter().filter(|m| m.node > 1).count() >= 3);
        for m in g.doc.macros.iter().filter(|m| m.node > 1) {
            let child = g.plugin(m.node).unwrap();
            let actual = child.lock().unwrap().param_value(m.param).unwrap();
            assert!(
                (actual - m.value).abs() < 0.00001,
                "{}: {} shows {}, child is {}",
                p.name,
                m.name,
                m.value,
                actual
            );
        }
        let doc = g.snapshot().unwrap();
        let bytes = g.bytes().unwrap();
        let wet = signal(&mut g);
        assert!(wet.iter().any(|v| v.abs() > 0.03), "{}", p.name);
        assert!(
            dry.iter().zip(&wet).any(|(x, y)| (x - y).abs() > 0.005),
            "{}",
            p.name
        );
        let mut reopened = Graph::empty();
        reopened.rate = g.rate;
        reopened
            .replace(Graph::from_bytes(&bytes).unwrap())
            .unwrap();
        assert_eq!(reopened.doc, doc);
        let restored = signal(&mut reopened);
        let difference: f32 = restored
            .iter()
            .zip(&wet)
            .map(|(x, y)| (x - y).abs())
            .sum::<f32>()
            / wet.len() as f32;
        assert!(difference < 0.003, "{}: {difference}", p.name);
    }
    let old_count = graph.lock().unwrap().doc.nodes.len();
    command(&mut a, Command::Undo);
    command(&mut a, Command::Redo);
    assert_eq!(graph.lock().unwrap().doc.nodes.len(), old_count);
}

#[test]
fn patch_cable_mix_is_click_free_and_legacy_routes_are_unity() {
    let legacy = Graph::empty().bytes().unwrap();
    let text = std::str::from_utf8(&legacy).unwrap();
    assert!(!text.contains("\"inverted\"") && !text.contains("\"db\""));
    let mut g = Graph::empty();
    g.replace(Graph::from_bytes(&legacy).unwrap()).unwrap();
    let steady = |g: &mut Graph| {
        let mut l = [0.25; 1024];
        let mut r = l;
        g.process(48000, &mut l, &mut r);
        assert!(l.iter().all(|x| x.is_finite()));
        l
    };
    assert_eq!(steady(&mut g)[1023], 0.25);
    let mut e = g.doc.edges[0];
    e.db = -6;
    g.mix_edge(0, e);
    let quieter = steady(&mut g);
    assert!(quieter[0] > quieter[1023]);
    assert!((quieter[1023] - 0.1253).abs() < 0.0002);
    e.inverted = true;
    g.mix_edge(0, e);
    let negative = steady(&mut g);
    assert!(negative[0] > 0. && negative[1023] < 0.);
    e.muted = true;
    g.mix_edge(0, e);
    assert_eq!(steady(&mut g)[1023], 0.);
    assert_eq!(Graph::from_bytes(&g.bytes().unwrap()).unwrap().edges[0], e);
    let mut d = g.doc.clone();
    d.edges.push(Edge::new(0, 1, false));
    assert!(d.validate().is_err());
}

#[test]
fn patch_controls_work_through_the_painted_editor() {
    let (mut a, key) = app();
    let mut c = os_ui::Canvas::new(1200, 780, 1.).unwrap();
    a.state.screen = (1200., 780.);
    let rect = |a: &mut App, c: &mut os_ui::Canvas, cmd| {
        a.paint(c, None);
        a.hits
            .iter()
            .rev()
            .find(|h| h.action == Action::Dlg(DHit::Patch(cmd)))
            .unwrap_or_else(|| panic!("Missing visible hit {cmd:?}"))
            .rect
    };
    let click = |a: &mut App, c: &mut os_ui::Canvas, cmd| {
        let r = rect(a, c, cmd);
        a.mouse_move(r.cx(), r.cy());
        a.mouse_down();
        a.mouse_up();
    };
    // The effect rack stays on screen while the user builds the graph.
    let delay = a.plugins.effect_index("ML Delay").unwrap();
    click(&mut a, &mut c, Command::Cable(0));
    click(&mut a, &mut c, Command::CableGain(-1));
    click(&mut a, &mut c, Command::CableInvert);
    let row = rect(&mut a, &mut c, Command::PickEffect(delay));
    let wire = rect(&mut a, &mut c, Command::Cable(0));
    a.mouse_move(row.cx(), row.cy());
    a.mouse_down();
    a.mouse_move(wire.cx(), wire.cy());
    a.mouse_up();
    {
        let handle = graph(&a, key).unwrap();
        let g = handle.lock().unwrap();
        assert_eq!(g.doc.nodes.len(), 1);
        assert_eq!(
            g.doc.edges,
            vec![
                Edge::new(0, 2, false),
                Edge {
                    db: -1,
                    inverted: true,
                    ..Edge::new(2, 1, false)
                }
            ]
        );
    }
    command(&mut a, Command::Undo);
    // Escape while dragging must leave the existing cable and history untouched.
    let before = graph(&a, key).unwrap().lock().unwrap().snapshot().unwrap();
    let row = rect(&mut a, &mut c, Command::PickEffect(delay));
    a.mouse_move(row.cx(), row.cy());
    a.mouse_down();
    a.mouse_move(wire.cx(), wire.cy());
    super::key(&mut a, &Key::Named(NamedKey::Escape), false, false);
    a.mouse_up();
    assert_eq!(
        graph(&a, key).unwrap().lock().unwrap().snapshot().unwrap(),
        before
    );
    click(&mut a, &mut c, Command::Factory);
    click(&mut a, &mut c, Command::PreviewFactory(0));
    click(&mut a, &mut c, Command::ApplyFactory(0));
    assert!(
        form(&a.state).unwrap().error.is_none(),
        "{:?}",
        form(&a.state).unwrap().error
    );
    // Drop a stock module on the map, then undo the complete placement.
    click(&mut a, &mut c, Command::Add);
    super::key(&mut a, &Key::Character("Balance".into()), false, false);
    let balance = a.plugins.effect_index("ML Balance").unwrap();
    let row = rect(&mut a, &mut c, Command::PickEffect(balance));
    let canvas = view::canvas_rect(a.state.dialogs.last().unwrap().rect.get());
    a.mouse_move(row.cx(), row.cy());
    a.mouse_down();
    a.mouse_move(canvas.cx(), canvas.y + 55.);
    a.mouse_up();
    assert_eq!(graph(&a, key).unwrap().lock().unwrap().doc.nodes.len(), 3);
    assert_eq!(graph(&a, key).unwrap().lock().unwrap().doc.edges.len(), 4);
    command(&mut a, Command::Undo);
    let g = graph(&a, key).unwrap();
    click(&mut a, &mut c, Command::DockMacros(true));
    let slot = 0;
    let before = g.lock().unwrap().doc.macros[slot].value;
    let r = rect(&mut a, &mut c, Command::Grab(Control::Macro(slot as u8)));
    a.mouse_move(r.cx(), r.cy());
    a.mouse_down();
    a.mouse_move(r.cx() + 34., r.cy());
    a.mouse_up();
    assert!((g.lock().unwrap().doc.macros[slot].value - before - 0.2).abs() < 0.002);
    command(&mut a, Command::Undo);
    assert!((g.lock().unwrap().doc.macros[slot].value - before).abs() < 0.002);
    command(&mut a, Command::Redo);
    click(&mut a, &mut c, Command::Cable(0));
    click(&mut a, &mut c, Command::CableMute);
    assert!(g.lock().unwrap().doc.edges[0].muted);
    click(&mut a, &mut c, Command::CableInvert);
    assert!(g.lock().unwrap().doc.edges[0].inverted);
    click(&mut a, &mut c, Command::CableGain(-1));
    assert_eq!(g.lock().unwrap().doc.edges[0].db, -1);
    click(&mut a, &mut c, Command::Disconnect);
    assert_eq!(g.lock().unwrap().doc.edges.len(), 3);
    command(&mut a, Command::Undo);
    assert_eq!(g.lock().unwrap().doc.edges.len(), 4);
    command(&mut a, Command::ApplyFactory(4));
    command(&mut a, Command::Select(3));
    release(&mut a);
    if let Some(out) = std::env::var_os("ML_PATCH_SHOWCASE") {
        a.paint(&mut c, None);
        let modal = a.state.dialogs.last().unwrap().rect.get();
        let crop = tiny_skia::IntRect::from_xywh(
            modal.x as i32,
            modal.y as i32,
            modal.w as u32,
            modal.h as u32,
        )
        .unwrap();
        let picture = c.pixmap.clone_rect(crop).unwrap();
        picture.save_png(std::path::PathBuf::from(out)).unwrap();
        if let Some(icon) = std::env::var_os("ML_PATCH_PICKER_PICTURE") {
            let ratio = 480. / picture.width() as f32;
            let mut scaled =
                tiny_skia::Pixmap::new(480, (picture.height() as f32 * ratio).round() as u32)
                    .unwrap();
            let brush = tiny_skia::PixmapPaint {
                quality: tiny_skia::FilterQuality::Bicubic,
                ..Default::default()
            };
            scaled.draw_pixmap(
                0,
                0,
                picture.as_ref(),
                &brush,
                tiny_skia::Transform::from_scale(ratio, ratio),
                None,
            );
            scaled.save_png(std::path::PathBuf::from(icon)).unwrap();
        }
    }
}

#[test]
fn patch_export_fixture_uses_the_saved_mixer_slot() {
    // When supplied the reusable stereo fixture, export a populated project for
    // the installed executable's offline-render check, alongside a neutral patch.
    let Some(dir) = std::env::var_os("ML_PATCH_EXPORT_FIXTURE") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let read = std::fs::read(dir.join("off.lmn")).unwrap();
    let mut project = os_flp::project::load(&os_flp::FlpFile::parse(&read).unwrap()).unwrap();
    let (mut a, key) = app();
    let master = project.mixer.iter_mut().find(|m| m.index == 0).unwrap();
    let index = master.slots.iter().position(|s| s.is_none()).unwrap();
    for (file, preset) in [
        ("Through", None),
        ("Velvet Orbit", Some(0)),
        ("Parallel Crush", Some(2)),
    ] {
        if let Some(i) = preset {
            command(&mut a, Command::ApplyFactory(i));
        }
        let mut source = a.state.project.clone();
        crate::project_plugins::store_hosted(&mut source, &a.plugins).unwrap();
        let slot = source.mixer.iter().find(|m| m.index == 1).unwrap().slots[0]
            .clone()
            .unwrap();
        assert_eq!(slot.state, a.plugins.state(key).unwrap());
        project
            .mixer
            .iter_mut()
            .find(|m| m.index == 0)
            .unwrap()
            .slots[index] = Some(slot);
        let flp = os_flp::project::create(&project)
            .unwrap()
            .to_bytes()
            .unwrap();
        std::fs::write(dir.join(format!("{file}.lmn")), flp).unwrap();
    }
}
