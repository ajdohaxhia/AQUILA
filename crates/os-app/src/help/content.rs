// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::spotlight;
use std::sync::OnceLock;

pub(super) struct Chapter {
    pub title: &'static str,
    pub intro: &'static str,
    pub topics: std::ops::Range<usize>,
}

pub(super) struct Topic {
    canonical: &'static str,
    pub chapter: usize,
    pub title: &'static str,
    pub keywords: &'static str,
    pub blocks: Vec<Block>,
    pub picture: Option<&'static str>,
    pub related: Vec<&'static str>,
    pub destination: Option<spotlight::Target>,
    index: String,
}

pub(super) enum Block {
    Paragraph(&'static str),
    Heading(&'static str),
    ListItem(&'static str, bool),
    MenuReference(Option<usize>),
}

#[derive(Default)]
struct Guide {
    chapters: Vec<Chapter>,
    topics: Vec<Topic>,
}

const ENGLISH: &str = include_str!("../../../../docs/user-guide.md");
/// The guide in the other languages it is written in, each by the tag of its language.
const OTHERS: [(&str, &str); 5] = [
    ("fr", include_str!("../../../../docs/user-guide-fr.md")),
    ("it", include_str!("../../../../docs/user-guide-it.md")),
    ("es", include_str!("../../../../docs/user-guide-es.md")),
    ("de", include_str!("../../../../docs/user-guide-de.md")),
    ("pt", include_str!("../../../../docs/user-guide-pt.md")),
];

/// Which of them is the program's; `None` where there is no translation, and the guide is in English.
fn other() -> Option<usize> {
    let tag = crate::prefs::language::Language::current().tag();
    OTHERS.iter().position(|guide| guide.0 == tag)
}
/// The guide's text in the language of the program.
fn source() -> &'static str { other().map_or(ENGLISH, |k| OTHERS[k].1) }
pub(super) fn translated() -> bool { other().is_some() }
fn english() -> &'static Guide {
    static GUIDE: OnceLock<Guide> = OnceLock::new();
    GUIDE.get_or_init(|| parse(ENGLISH))
}
fn guide() -> &'static Guide {
    static READ: [OnceLock<Guide>; OTHERS.len()] = [const { OnceLock::new() }; OTHERS.len()];
    other().map_or_else(english, |k| READ[k].get_or_init(|| parse(OTHERS[k].1)))
}
// App commands and related-article links use the stable English article order.
pub(super) fn topic_index(title: &str) -> Option<usize> {
    guide().topics.iter().position(|topic| topic.canonical == title)
}
fn parse(source: &'static str) -> Guide {
        let mut guide = Guide::default();
        for line in source
            .lines()
            .map(str::trim)
        {
            if let Some(title) = line.strip_prefix("## ") {
                let start = guide.topics.len();
                guide.chapters.push(Chapter {
                    title,
                    intro: "",
                    topics: start..start,
                });
                continue;
            }
            let Some(chapter) = guide.chapters.last_mut() else {
                continue;
            };
            if let Some(intro) = line.strip_prefix("Overview: ") {
                chapter.intro = intro;
                continue;
            }
            if let Some(title) = line.strip_prefix("### ") {
                chapter.topics.end += 1;
                guide.topics.push(Topic {
                    canonical: title,
                    chapter: guide.chapters.len() - 1,
                    title,
                    keywords: "",
                    blocks: Vec::new(),
                    picture: None,
                    related: Vec::new(),
                    destination: None,
                    index: String::new(),
                });
                continue;
            }
            let Some(topic) = guide.topics.last_mut() else {
                continue;
            };
            if line.is_empty() {
                continue;
            }
            if let Some(id) = line.strip_prefix("<!-- article-id: ").and_then(|s| s.strip_suffix(" -->")) {
                topic.canonical = id;
            } else if let Some(words) = line.strip_prefix("Keywords: ") {
                topic.keywords = words;
            } else if let Some(target) = line.strip_prefix("Guide: ") {
                topic.destination = spotlight::Target::from_key(target);
            } else if let Some(alt) = line
                .strip_prefix("![")
                .and_then(|line| line.split_once("]("))
                .map(|(alt, _)| alt)
            {
                topic.picture = Some(alt);
            } else if let Some(titles) = line.strip_prefix("Related: ") {
                topic.related = titles.split(" | ").collect();
            } else if let Some(title) = line.strip_prefix("#### ") {
                topic.blocks.push(Block::Heading(title));
            } else if let Some(item) = line.strip_prefix("- ") {
                topic.blocks.push(Block::ListItem(item, false));
            } else if line
                .split_once(". ")
                .is_some_and(|(prefix, _)| prefix.parse::<u32>().is_ok())
            {
                topic.blocks.push(Block::ListItem(line, true));
            } else if let Some(menu) = line
                .strip_prefix("<!-- menu-reference")
                .and_then(|line| line.strip_suffix("-->"))
            {
                let menu = menu.trim();
                let index = (!menu.is_empty()).then(|| {
                    crate::views::menus::VINTAGE_TITLES
                        .iter()
                        .position(|title| *title == menu)
                        .expect("bundled guide menu")
                });
                topic.blocks.push(Block::MenuReference(index));
            } else if !line.starts_with("<!--") {
                topic.blocks.push(Block::Paragraph(line));
            }
        }
        for topic in &mut guide.topics {
            let mut index = format!(
                "{} {} {}",
                guide.chapters[topic.chapter].title, topic.title, topic.keywords
            );
            for block in &topic.blocks {
                index.push(' ');
                match block {
                    Block::Paragraph(text) | Block::Heading(text) | Block::ListItem(text, _) => {
                        index.push_str(text)
                    }
                    Block::MenuReference(menu) => {
                        for (_, _, items) in menu_groups()
                            .filter(|(index, ..)| menu.is_none_or(|menu| menu == *index))
                        {
                            for item in items {
                                index.push_str(item.label);
                                index.push(' ');
                                index.push_str(item.shortcut);
                                index.push(' ');
                            }
                        }
                    }
                }
            }
            topic.index = index.to_lowercase();
        }
        guide
}

/// Materialize the same build's menu reference for the offline Helper. The
/// reader draws these registries dynamically; raw Markdown alone omits them.
pub(crate) fn helper_text() -> String {
    let mut result = String::new();
    for line in source().lines() {
        if let Some(menu) = line.trim().strip_prefix("<!-- menu-reference").and_then(|v| v.strip_suffix("-->")) {
            for (_, title, items) in menu_groups().filter(|(_, title, _)| menu.trim().is_empty() || menu.trim() == *title) {
                for item in items {
                    result.push_str(&format!("- {title} > {}", item.label));
                    if !item.shortcut.is_empty() { result.push_str(&format!(" (default shortcut: {})", item.shortcut)); }
                    result.push('\n');
                }
            }
        } else {
            result.push_str(line);
            result.push('\n');
        }
    }
    result
}

pub(super) fn menu_groups() -> impl Iterator<
    Item = (
        usize,
        &'static str,
        impl Iterator<Item = &'static crate::views::menus::Item>,
    ),
> {
    use crate::views::menus::{self, Kind};
    menus::MENUS.iter().enumerate().map(|(index, menu)| {
        (
            index,
            menus::VINTAGE_TITLES[index],
            menu.cols
                .iter()
                .flat_map(|(_, items)| *items)
                .filter(move |item| item.kind == Kind::Item && menus::works(index, item)),
        )
    })
}

pub(super) fn chapters() -> &'static [Chapter] {
    &guide().chapters
}
pub(super) fn topics() -> &'static [Topic] {
    &guide().topics
}

pub(super) fn results(query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    let mut terms: Vec<_> = query
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| {
            !word.is_empty()
                && !matches!(
                    *word,
                    "how" | "do" | "i" | "can" | "to" | "the" | "a" | "an" | "my" | "in" | "and"
                    | "why" | "is" | "are" | "it" | "but" | "when" | "does" | "of" | "with" | "still"
                    | "please" | "me" | "le" | "la" | "les" | "un" | "une" | "de" | "des" | "du" | "à" | "et" | "je" | "dans"
                )
        })
        .collect();
    terms.sort_unstable();
    terms.dedup();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut matches: Vec<_> = topics()
        .iter()
        .enumerate()
        .filter_map(|(index, topic)| {
            let hits = terms.iter().filter(|term| topic.index.contains(**term)).count();
            let title = topic.title.to_lowercase();
            let keywords = topic.keywords.to_lowercase();
            let rank: usize = terms
                .iter()
                .map(|term| {
                    if title.contains(term) {
                        5
                    } else if keywords.contains(term) {
                        3
                    } else {
                        0
                    }
                })
                .sum();
            let exact = hits == terms.len();
            // Fall back to the main terms of a symptom or long question. Require
            // some title/keyword evidence so body-only coincidences stay out.
            if exact || (hits >= 2 && hits * 3 >= terms.len() * 2 && rank >= 6) {
                Some((index, exact, hits, rank))
            } else {
                None
            }
        })
        .collect();
    let exact = matches.iter().any(|entry| entry.1);
    matches.retain(|entry| !exact || entry.1);
    matches.sort_by_key(|&(index, _, hits, rank)| {
        (std::cmp::Reverse(hits), std::cmp::Reverse(rank), index)
    });
    matches.into_iter().map(|(index, ..)| index).collect()
}

#[cfg(test)]
#[test]
fn the_translated_guides_preserve_all_topics_links_and_destinations() {
    let source = english();
    let others = OTHERS.map(|guide| parse(guide.1));
    for other in &others {
    assert_eq!(source.chapters.len(),other.chapters.len());
    for (a,b) in source.topics.iter().zip(&other.topics) {
        assert_eq!(a.canonical,b.canonical);
        assert_eq!(a.chapter,b.chapter);
        assert_eq!(a.related,b.related);
        assert_eq!(a.picture.map(|s| s.split(" | ").next()),b.picture.map(|s| s.split(" | ").next()));
        assert_eq!(a.destination.as_ref().map(std::mem::discriminant),b.destination.as_ref().map(std::mem::discriminant));
        assert_eq!(a.blocks.len(),b.blocks.len(),"{}",a.title);
    }
    assert_eq!(source.topics.len(),other.topics.len());
    }
    let i=topic_index("Draw MIDI dynamics and expression").unwrap();
    assert_eq!(others[0].topics[i].title,"Dessiner la dynamique et l’expression MIDI");
    for other in &others { assert_ne!(other.topics[i].title, source.topics[i].title); }
}
