// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use stave_doc::Id;
use stave_intent::Intent;
use stave_locale::Locale;
use stave_wording::Wording;

use super::{Found, Host, Report};

const ONE_TEXT: [&str; 4] = ["name", "author", "about", "link"];

#[derive(PartialEq)]
enum Teller {
    Here,
    Lowering,
}

pub fn doubted<H: Host>(
    intent: &Intent<'_>,
    named: impl Fn(Id, &str) -> Option<i32>,
    line_of: impl Fn(usize) -> usize,
) -> Vec<Report<H>> {
    let tree = &intent.tree;
    let mut out: Vec<(Id, String)> = Vec::new();
    for (key, at) in tree
        .entries(tree.root())
        .filter(|(key, at)| ONE_TEXT.contains(key) && tree.is_table(*at))
    {
        out.push((
            at,
            format!("`{key}` takes one text, and a text a language is not read"),
        ));
    }
    for o in &intent.options {
        let stated = |key: &str| o.stated.iter().copied().find(|at| intent.key(*at) == key);
        stated("name")
            .into_iter()
            .for_each(|at| worded(intent, at, Teller::Lowering, &mut out));
        o.content
            .iter()
            .filter_map(|choice| choice.hint)
            .for_each(|at| worded(intent, at, Teller::Lowering, &mut out));
        let mut called: BTreeMap<i32, &str> = BTreeMap::new();
        for (key, at) in stated("names")
            .into_iter()
            .flat_map(|names| tree.entries(names))
        {
            worded(intent, at, Teller::Lowering, &mut out);
            let Some(value) = named(o.table, key) else {
                continue;
            };
            if let Some(first) = called.insert(value, key) {
                out.push((
                    at,
                    format!("`names` calls `{first}` already, which is this choice, and is shown"),
                ));
                called.insert(value, first);
            }
        }
    }
    intent
        .pieces
        .iter()
        .filter_map(|p| p.name)
        .for_each(|at| worded(intent, at, Teller::Here, &mut out));
    intent
        .looks
        .iter()
        .filter_map(|look| look.hint)
        .for_each(|at| worded(intent, at, Teller::Lowering, &mut out));
    for slider in &intent.sliders {
        ["name", "hint"]
            .iter()
            .filter_map(|key| tree.get(*slider, key))
            .for_each(|at| worded(intent, at, Teller::Lowering, &mut out));
    }
    intent
        .card
        .iter()
        .flat_map(|card| &card.sections)
        .filter_map(|one| one.title)
        .for_each(|at| worded(intent, at, Teller::Here, &mut out));
    out.into_iter()
        .map(|(at, what)| Report {
            line: line_of(tree.key_span(at).from as usize),
            found: Found::Doubt { what },
        })
        .collect()
}

fn worded(intent: &Intent<'_>, at: Id, no_text: Teller, out: &mut Vec<(Id, String)>) {
    let tree = &intent.tree;
    let mut by_locale: BTreeMap<u32, Vec<&str>> = BTreeMap::new();
    for (tag, said) in tree.entries(at).filter(|_| tree.is_table(at)) {
        if tree
            .string(said)
            .map_or(no_text == Teller::Here, |said| said.trim().is_empty())
        {
            out.push((
                said,
                format!("`{tag}` gives no text, and is read as not there"),
            ));
            continue;
        }
        match Locale::named(tag) {
            Some(locale) => by_locale.entry(locale.index()).or_default().push(tag),
            None => out.push((
                said,
                format!("`{tag}` is no language Overtone speaks, and is kept without being shown"),
            )),
        }
    }
    let name = Wording::read(tree, at);
    for (locale, tags) in by_locale.into_iter().filter(|(_, tags)| tags.len() > 1) {
        let shown = name.shown(Locale::at(locale)).and_then(|shown| {
            name.by_language()
                .find(|(tag, said)| tags.contains(tag) && *said == shown)
        });
        let tags: Vec<String> = tags.into_iter().map(|tag| format!("`{tag}`")).collect();
        out.push((
            at,
            format!(
                "{} are one language, and `{}` is shown",
                tags.join(" and "),
                shown.map_or("", |(tag, _)| tag)
            ),
        ));
    }
}
