// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::app::{Scroll, Win};
use crate::views::menus::{self, HELP_GUIDE, HELP_MENU};
use os_ui::Canvas;

#[test]
fn helper_guide_contains_live_menu_reference_and_mixer_selection() {
    let text = content::helper_text();
    assert!(!text.contains("<!-- menu-reference"));
    for (_, title, items) in content::menu_groups() {
        for item in items { assert!(text.contains(&format!("- {title} > {}", item.label))); }
    }
    assert!(text.contains("### Select multiple Mixer channels"));
    assert!(text.contains("Ctrl-click"));
    for &(group, rows) in crate::workspace_visibility::GROUPS {
        for &(label, key) in rows {
            let title = format!("Visibility: {label} ({group})");
            assert!(topics().iter().any(|topic| topic.title == title), "Missing guide topic: {title}");
            assert!(text.contains(&format!("Settings > Visibility > {group} > {label}")));
            let article = text.split(&format!("### {title}\n")).nth(1).unwrap().split("\n### ").next().unwrap();
            let default = if crate::workspace_visibility::ships_shown(key) { "on" } else { "off" };
            assert!(article.contains(&format!("default visibility is **{default}**")), "Wrong default: {title}");
        }
    }
    assert!(text.contains("### Find a missing Playlist recording button"));
    if let Some(path) = std::env::var_os("ML_HELPER_EXPORT_GUIDE") {
        std::fs::write(path, text).unwrap();
    }
}

#[test]
fn ssl_link_setup_opens_article_and_respects_guide_visibility() {
    let mut app = App::new(None);
    crate::settings_file::set_flag(VISIBILITY, true);
    crate::settings_file::set_flag(DETACHED_PREF, false);
    crate::rack_mixer::run(&mut app, crate::rack_mixer::Command::LinkHelp);
    assert!(is_open(&app.state));
    assert_eq!(topics()[app.state.guide.topic().unwrap()].title, crate::rack_mixer::LINK_GUIDE);
    app.state.settings.open = false;
    crate::settings_file::set_flag(VISIBILITY, false);
    crate::rack_mixer::run(&mut app, crate::rack_mixer::Command::LinkHelp);
    assert!(!is_open(&app.state));
    crate::settings_file::set_flag(VISIBILITY, true);
}

/// Scrolls until `action` is on the page: a small window shows a chapter's first articles only.
fn reach(app: &mut App, canvas: &mut Canvas, action: Hit) {
    for _ in 0..80 {
        app.paint(canvas, None);
        if app.hits.iter().any(|h| h.action == hit(action) && !h.rect.is_empty()) { return; }
        app.state.guide.scroll_by(40., body(&app.state).h);
    }
}

fn click(app: &mut App, action: Hit) {
    let r = app
        .hits
        .iter()
        .find(|h| h.action == hit(action) && !h.rect.is_empty())
        .unwrap()
        .rect;
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    app.mouse_up();
}

fn shot(canvas: &Canvas, name: &str) {
    if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
        canvas
            .pixmap
            .save_png(std::path::PathBuf::from(dir).join(name))
            .unwrap();
    }
}

#[test]
fn ml_ott_guide_appears_in_search() {
    let topic = results("ML OTT").into_iter().map(|index| &topics()[index])
        .find(|topic| topic.title == "ML OTT").expect("stock ML OTT guide article");
    assert!(!topic.keywords.is_empty());
}

#[test]
fn guide_catalog_links_images_and_stock_plugins() {
    use super::content::Block;
    for target in include_str!("../../../../docs/user-guide.md")
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Guide: "))
    {
        assert!(spotlight::Target::from_key(target).is_some(), "Unregistered guide destination: {target}");
    }
    assert_eq!(chapters().len(), 15);
    assert!(topics().len() >= 140);
    for (i, chapter) in chapters().iter().enumerate() {
        assert!(!chapter.intro.is_empty() && !chapter.topics.is_empty());
        assert!(chapter.topics.clone().all(|t| topics()[t].chapter == i));
    }
    for topic in topics() {
        assert!(
            !topic.keywords.is_empty(),
            "missing keywords in {}",
            topic.title
        );
        assert!(!topic.blocks.is_empty(), "empty article {}", topic.title);
        for title in &topic.related {
            assert_eq!(
                topics()
                    .iter()
                    .filter(|topic| topic.title == *title)
                    .count(),
                1,
                "{title}"
            );
        }
        if let Some(name) = topic.picture {
            assert!(wiki::picture_for(name).is_some(), "{name}");
        }
    }
    let instruments = [
        crate::midi_out_instrument::NAME,
        "ML Pure Player",
        "ML Sampler",
        "ML Trio",
        "ML Wave",
        "ML Plasma",
        "ML Chop",
        "ML Citrus",
    ];
    for name in instruments
        .into_iter()
        .chain(crate::plugins::LINKED_EFFECTS)
        .chain(crate::plugins::FILE_MAPPED)
        .chain([crate::master_assistant::NAME,crate::ml_patch::core::NAME])
    {
        assert!(
            topics()
                .iter()
                .any(|topic| topic.title.contains(name) && !topic.title.contains("parameter names")),
            "{name}"
        );
    }
    assert!(topics().iter().any(|topic| {
        topic
            .blocks
            .iter()
            .any(|b| matches!(b, Block::MenuReference(_)))
    }));
    assert_eq!(
        topics()[results("How do I warp audio?")[0]].title,
        "Edit audio timing with warp markers"
    );
    assert!(!results("ctrl wheel").is_empty());
    assert!(!results("hardware out").is_empty());
    assert!(results("input delay compensation").iter().any(|&i| topics()[i].title == "Align an outboard hardware return"));
    assert!(results("zzzznoresult").is_empty());
}

#[test]
fn guide_search_accepts_a_symptom_with_extra_words() {
    for query in [
        "master meter moves but headphones are silent",
        "master meter moves but headphones are silent scarlett",
    ] {
        let matches = results(query);
        assert_eq!(
            matches.first().map(|&index| topics()[index].title),
            Some("Trace silent playback through the Mixer"),
            "{query}"
        );
    }
    assert!(results("quantum teleportation").is_empty());
}

#[test]
fn guide_menu_browse_search_read_picture_and_visibility() {
    let mut app = App::new(None);
    let item = menus::item_at(HELP_MENU, HELP_GUIDE).unwrap();
    assert_eq!(item.label, "User Guide");
    assert!(menus::in_menu(&app.state, HELP_MENU, item));
    let chapter = chapters().iter().position(|chapter| chapter.title == "Start here").unwrap();
    let illustrated = chapters()[chapter].topics.clone().find(|&i| topics()[i].picture.is_some()).unwrap();
    assert!(topics()[illustrated].picture.is_some());

    for (w, h) in [(1280, 800), (700, 460), (430, 320)] {
        app.state.guide = View::default();
        let mut canvas = Canvas::new(w, h, 1.).unwrap();
        app.menu_item(HELP_MENU, HELP_GUIDE);
        assert!(is_open(&app.state));
        app.paint(&mut canvas, None);
        shot(&canvas, &format!("guide-home-{w}.png"));
        // The first article with a picture (the guide's first articles have none).
        let illustrated = topics().iter().position(|t| t.picture.is_some_and(|p| super::wiki::picture_for(p).is_some())).unwrap();
        let chapter = topics()[illustrated].chapter;
        click(&mut app, Hit::Section(chapter));
        assert_eq!(app.state.guide.page, Page::Chapter(chapter));
        reach(&mut app, &mut canvas, Hit::Topic(illustrated));
        click(&mut app, Hit::Topic(illustrated));
        assert_eq!(app.state.guide.page, Page::Topic(illustrated));
        app.paint(&mut canvas, None);
        if w < 800 {
            app.state.guide.scroll_by(140., body(&app.state).h);
            app.paint(&mut canvas, None);
        }
        click(&mut app, Hit::Picture);
        assert!(app.state.guide.picture);
        app.paint(&mut canvas, None);
        shot(&canvas, &format!("guide-picture-{w}.png"));
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(!app.state.guide.picture);
        app.key(&Key::Character("k".into()), true, false);
        app.key(&Key::Character("warp audio".into()), false, false);
        app.paint(&mut canvas, None);
        shot(&canvas, &format!("guide-search-{w}.png"));
        app.key(&Key::Named(NamedKey::Enter), false, false);
        let warp = results("warp audio")[0];
        assert_eq!(app.state.guide.topic(), Some(warp));
        app.paint(&mut canvas, None);
        shot(&canvas, &format!("guide-article-{w}.png"));
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(app.state.guide.searching());
        assert_eq!(app.state.guide.search.text.text, "warp audio");
        act(&mut app, Hit::Close);
    }
    crate::workspace_visibility::toggle(VISIBILITY);
    assert!(!menus::in_menu(&app.state, HELP_MENU, item));
    app.menu_item(HELP_MENU, HELP_GUIDE);
    assert!(!is_open(&app.state));
}

#[test]
fn guide_opens_arranger_workflow_and_its_related_articles() {
    let mut app = App::new(None);
    let mut canvas = Canvas::new(1280, 800, 1.).unwrap();
    app.menu_item(HELP_MENU, HELP_GUIDE);
    app.key(&Key::Character("k".into()), true, false);
    app.key(&Key::Character("ML Arranger".into()), false, false);
    app.key(&Key::Named(NamedKey::Enter), false, false);

    let topic = &topics()[app.state.guide.topic().unwrap()];
    assert_eq!(topic.title, "ML Arranger");
    assert!(topic.picture.is_some_and(|picture| picture.starts_with("arranger | ")));
    assert!(topic.related.contains(&"Build Arranger sections from your own beat"));
    app.paint(&mut canvas, None);
    shot(&canvas, "guide-arranger-article.png");

    click(&mut app, Hit::Picture);
    assert!(app.state.guide.picture);
    app.key(&Key::Named(NamedKey::Escape), false, false);
    let next = results("build arranger sections from your own beat")[0];
    assert_eq!(topics()[next].title, "Build Arranger sections from your own beat");
    act(&mut app, Hit::Topic(next));
    assert_eq!(app.state.guide.topic(), Some(next));
}

#[test]
fn detach_keeps_the_article_and_main_workspace_independent() {
    let mut app = App::new(None);
    let mut main = Canvas::new(1280, 800, 1.).unwrap();
    let mut detached = Canvas::new(1560, 1020, 1.5).unwrap();
    let topic = results("attach the mixer to the playlist")[0];
    open(&mut app);
    act(&mut app, Hit::Topic(topic));
    app.paint(&mut main, None);
    app.state.guide.scroll = 65.;
    let project = app.state.project.clone();
    let z = app.state.z.clone();
    click(&mut app, Hit::Detach);
    assert!(detached_open(&app.state));
    assert!(!is_open(&app.state));

    app.paint(&mut main, None);
    assert!(!app.hits.iter().any(|h| h.action == hit(Hit::Search)));
    assert!(app.hits.iter().any(|h| h.action == Action::Menu(0)));
    app.open_settings(settings::MIDI);
    assert!(!is_open(&app.state));
    assert!(detached_open(&app.state));

    let context = app.take_view_context();
    app.state.native_view = Some(Win::Guide);
    app.paint(&mut detached, None);
    assert!(app.bar(Scroll::Guide).is_some());
    assert!(app.hits.iter().any(|h| h.action == hit(Hit::Detach)));
    assert!(!app.hits.iter().any(|h| h.action == Action::Menu(0)));
    assert_eq!(app.state.guide.topic(), Some(topic));
    assert_eq!(app.state.guide.scroll, 65.);
    shot(&detached, "guide-detached-150.png");
    let height = detached_body_height(detached.size());
    scroll_detached(&mut app, 140., height);
    assert_eq!(app.state.guide.scroll, 205.);
    assert_eq!(app.state.settings.tab, settings::MIDI);
    assert_eq!(app.state.settings.scroll, 0.);
    app.restore_view_context(context);

    close_detached(&mut app);
    assert!(!detached_open(&app.state));
    open(&mut app);
    assert!(detached_open(&app.state));
    guide_act(&mut app, Hit::Detach, true);
    assert!(is_open(&app.state) && !detached_open(&app.state));
    assert_eq!(app.state.guide.topic(), Some(topic));
    assert_eq!(app.state.guide.scroll, 205.);
    assert!(app.state.project == project);
    assert_eq!(app.state.z, z);

    crate::workspace_visibility::toggle(DETACH_VISIBILITY);
    app.paint(&mut main, None);
    assert!(!app.hits.iter().any(|h| h.action == hit(Hit::Detach)));
    act(&mut app, Hit::Detach);
    assert!(!detached_open(&app.state));
}

#[test]
fn spotlight_reveals_control_and_returns_to_the_correct_window() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
    app.state.z.clear();
    let index = results("warp audio")[0];
    let mut canvas = Canvas::new(1280, 800, 1.).unwrap();
    let before = app.state.project.clone();
    for vintage in [false, true] {
        app.state.vintage_2005 = vintage;
        open(&mut app);
        act(&mut app, Hit::Topic(index));
        app.paint(&mut canvas, None);
        click(&mut app, Hit::ShowWhere);
        assert!(!is_open(&app.state));
        assert!(active(&app.state));
        assert_eq!(app.state.z.last(), Some(&Win::Playlist));
        app.paint(&mut canvas, None);
        let anchor = app
            .hits
            .iter()
            .find(|h| h.action == Action::Warp(crate::warp::Command::Toggle(0)))
            .unwrap()
            .rect;
        let x = anchor.cx().round() as u32;
        let y = (anchor.y - 3.).round() as u32;
        let ring = app.theme.colors.main();
        assert!((y.saturating_sub(1)..=y + 1).any(|y| {
            canvas
                .pixmap
                .pixel(x, y)
                .is_some_and(|p| (p.red(), p.green(), p.blue()) == (ring.r, ring.g, ring.b))
        }));
        click(&mut app, Hit::ReturnToGuide);
        assert!(is_open(&app.state) && !active(&app.state));
        assert_eq!(app.state.guide.topic(), Some(index));
        assert!(app.state.project == before);
    }

    act(&mut app, Hit::Detach);
    let scan = results("find installed plugins")[0];
    app.state.native_view = Some(Win::Guide);
    guide_act(&mut app, Hit::Topic(scan), true);
    guide_act(&mut app, Hit::ShowWhere, true);
    app.state.native_view = None;
    assert_eq!(app.state.settings.tab, settings::PLUGINS);
    assert!(active(&app.state) && detached_open(&app.state));
    app.paint(&mut canvas, None);
    click(&mut app, Hit::ReturnToGuide);
    assert!(app.state.guide.focus_window && detached_open(&app.state));
    assert_eq!(app.state.guide.topic(), Some(scan));
    assert!(!active(&app.state));
}

#[test]
fn mixer_state_article_reveals_mixer_options() {
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    let mut canvas = Canvas::new(1280, 800, 1.0).unwrap();
    let article = topics().iter().position(|topic| topic.title == "Save and load Mixer states").unwrap();
    open(&mut app);
    act(&mut app, Hit::Topic(article));
    app.paint(&mut canvas, None);
    click(&mut app, Hit::ShowWhere);
    assert!(active(&app.state));
    assert_eq!(app.state.z.last(), Some(&Win::Mixer));
    app.paint(&mut canvas, None);
    let anchor = app.hits.iter().find(|h| h.action == Action::Mix(crate::mixer::MHit::Options)).unwrap().rect;
    let x = anchor.cx().round() as u32;
    let y = (anchor.y - 3.0).round() as u32;
    let ring = app.theme.colors.main();
    assert!((y.saturating_sub(1)..=y + 1).any(|y| {
        canvas.pixmap.pixel(x, y).is_some_and(|p| (p.red(), p.green(), p.blue()) == (ring.r, ring.g, ring.b))
    }));
    click(&mut app, Hit::ReturnToGuide);
    assert_eq!(app.state.guide.topic(), Some(article));
}
