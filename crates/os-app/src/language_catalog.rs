// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::{collections::HashMap, sync::OnceLock};

pub(super) const RUSSIAN: usize = 9;
#[cfg(any(test, feature = "shots"))]
pub(super) const ITALIAN: usize = 5;

/// French, Spanish, German, Brazilian Portuguese and Italian have a table of their own, for what the tables with all
/// languages don't have. `Language::text` asks here only after those.
const OWN: [&str; 5] = [
    include_str!("language_french.tsv"),
    include_str!("language_spanish.tsv"),
    include_str!("language_german.tsv"),
    include_str!("language_portuguese.tsv"),
    include_str!("language_italian.tsv"),
];

pub(super) fn own(language: usize, source: &str) -> &str {
    static LABELS: [OnceLock<Catalog<1>>; 5] = [const { OnceLock::new() }; 5];
    let Some(k) = language.checked_sub(1).filter(|k| *k < OWN.len()) else { return source };
    LABELS[k].get_or_init(|| read([OWN[k]])).get(source).map_or(source, |row| row[0])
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

/// A translation row containing `{}` or named `{key}` placeholders.
struct Template {
    literals: Vec<&'static str>,
    placeholders: Vec<&'static str>,
    target: &'static str,
    literal_len: usize,
}

fn parse_template(source: &'static str, target: &'static str) -> Option<Template> {
    if !source.contains('{') || !source.contains('}') {
        return None;
    }
    let mut literals = Vec::new();
    let mut placeholders = Vec::new();
    let mut rest = source;
    while let Some(open) = rest.find('{') {
        if rest[open..].starts_with("{{") {
            return None;
        }
        let close = open + rest[open..].find('}')?;
        let token = &rest[open..=close];
        if token[1..token.len() - 1].contains('{') {
            return None;
        }
        literals.push(&rest[..open]);
        placeholders.push(token);
        rest = &rest[close + 1..];
    }
    literals.push(rest);
    if literals[0].starts_with([' ', ':', ',', '.']) {
        return None;
    }
    // Skip overly generic templates (such as "{label}: {}") so untranslated text is never rewritten.
    let letters: usize = literals.iter().flat_map(|s| s.chars()).filter(|c| c.is_ascii_alphabetic()).count();
    if letters < 3 {
        return None;
    }
    let literal_len = literals.iter().map(|s| s.len()).sum();
    Some(Template { literals, placeholders, target, literal_len })
}

fn match_template<'a>(tpl: &Template, input: &'a str) -> Option<Vec<&'a str>> {
    let first = tpl.literals[0];
    let last = *tpl.literals.last()?;
    if !input.starts_with(first) || !input.ends_with(last) || input.len() < first.len() + last.len() {
        return None;
    }
    let mut rest = &input[first.len()..input.len() - last.len()];
    let mut captures = Vec::with_capacity(tpl.placeholders.len());
    for sep in &tpl.literals[1..tpl.literals.len() - 1] {
        let pos = rest.find(sep)?;
        let cap = &rest[..pos];
        if cap.is_empty() {
            return None;
        }
        captures.push(cap);
        rest = &rest[pos + sep.len()..];
    }
    if rest.is_empty() {
        return None;
    }
    captures.push(rest);
    Some(captures)
}

fn render_template(tpl: &Template, captures: &[&str]) -> String {
    let mut out = String::with_capacity(tpl.target.len() + captures.iter().map(|c| c.len()).sum::<usize>());
    let mut rest = tpl.target;
    let mut next_anon = 0usize;
    while let Some(open) = rest.find('{') {
        let Some(rel_close) = rest[open..].find('}') else { break };
        let close = open + rel_close;
        out.push_str(&rest[..open]);
        let token = &rest[open..=close];
        let value = if token == "{}" || token.starts_with("{:") {
            let mut found = None;
            for (i, ph) in tpl.placeholders.iter().enumerate().skip(next_anon) {
                if *ph == "{}" || ph.starts_with("{:") {
                    found = captures.get(i).copied();
                    next_anon = i + 1;
                    break;
                }
            }
            found
        } else {
            tpl.placeholders.iter().position(|ph| *ph == token).and_then(|i| captures.get(i).copied())
        };
        match value {
            Some(v) => out.push_str(v),
            None => out.push_str(token),
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

fn compile_templates(sources: impl IntoIterator<Item = &'static str>, col: usize) -> Vec<Template> {
    let mut out = Vec::new();
    for line in sources.into_iter().flat_map(str::lines) {
        if line.is_empty() || line.starts_with('#') || line.starts_with("English source\t") {
            continue;
        }
        let mut fields = line.split('\t');
        let Some(source) = fields.next() else { continue };
        let Some(target) = fields.nth(col) else { continue };
        if let Some(tpl) = parse_template(source, target) {
            out.push(tpl);
        }
    }
    // Prefer the most specific literal match first (e.g. "Audio input: {e}" before "Audio: {e}").
    out.sort_by_key(|tpl| std::cmp::Reverse(tpl.literal_len));
    out
}

fn apply_templates(templates: &[Template], input: &str) -> Option<String> {
    for tpl in templates {
        if let Some(captures) = match_template(tpl, input) {
            return Some(render_template(tpl, &captures));
        }
    }
    None
}

/// Matches a finished sentence against placeholder templates in the active language's TSV tables.
pub(super) fn format(language: usize, source: &str) -> Option<String> {
    if language == RUSSIAN {
        static RUSSIAN_TPLS: OnceLock<Vec<Template>> = OnceLock::new();
        return apply_templates(RUSSIAN_TPLS.get_or_init(|| compile_templates([include_str!("language_russian.tsv")], 0)), source);
    }
    static TEMPLATES: [OnceLock<Vec<Template>>; 5] = [const { OnceLock::new() }; 5];
    let k = language.checked_sub(1).filter(|k| *k < OWN.len())?;
    apply_templates(TEMPLATES[k].get_or_init(|| compile_templates([OWN[k]], 0)), source)
}
