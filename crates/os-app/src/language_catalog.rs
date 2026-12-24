// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::{collections::HashMap, sync::OnceLock};

pub(super) const RUSSIAN: usize = 9;
pub(super) const ITALIAN: usize = 5;

/// Italian has its own two-column table for the labels missing from the older
/// multilingual tables. `Language::text` calls this only after those tables.
pub(super) fn italian(source: &str) -> &str {
    static ITALIAN_LABELS: OnceLock<Catalog<1>> = OnceLock::new();
    ITALIAN_LABELS
        .get_or_init(|| read([include_str!("language_italian.tsv")]))
        .get(source)
        .map_or(source, |row| row[0])
}

pub(super) fn text(language: usize, source: &str) -> &str {
    if language == RUSSIAN {
        static RUSSIAN_LABELS: OnceLock<Catalog<1>> = OnceLock::new();
        return RUSSIAN_LABELS.get_or_init(|| read([include_str!("language_russian.tsv")]))
            .get(source).map_or(source, |row| row[0]);
    }
    static WORKFLOWS: OnceLock<Catalog<8>> = OnceLock::new();
    static ASIAN: OnceLock<Catalog<3>> = OnceLock::new();
    if let Some(text) = WORKFLOWS.get_or_init(|| read([
        include_str!("language_project.tsv"),
        include_str!("language_production.tsv"),
        include_str!("language_editing.tsv"),
    ]))
        .get(source).and_then(|row| row.get(language - 1))
    {
        return text;
    }
    if let Some(index) = language.checked_sub(6) {
        return ASIAN.get_or_init(|| read([include_str!("language_asian.tsv")]))
            .get(source).and_then(|row| row.get(index)).copied().unwrap_or(source);
    }
    source
}

type Catalog<const N: usize> = HashMap<&'static str, [&'static str; N]>;

fn read<const N: usize>(sources: impl IntoIterator<Item = &'static str>) -> Catalog<N> {
    let mut catalog = HashMap::new();
    for line in sources.into_iter().flat_map(str::lines) {
        if line.is_empty() || line.starts_with('#') || line.starts_with("English source\t") {
            continue;
        }
        let mut fields = line.split('\t');
        let source = fields.next().expect("English label");
        let translations = std::array::from_fn(|_| fields.next().expect("Translated label"));
        debug_assert!(fields.next().is_none(), "{source}");
        catalog.entry(source).or_insert(translations);
    }
    catalog
}
