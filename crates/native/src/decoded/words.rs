// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use stave_intent::Intent;
use texture_words::TextureWord;

use super::{Found, Host, Report};

pub fn ahead<H: Host>(intent: &Intent<'_>, line_of: impl Fn(usize) -> usize) -> Vec<Report<H>> {
    let tree = &intent.tree;
    intent
        .ahead
        .iter()
        .map(|at| Report {
            line: line_of(tree.key_span(*at).from as usize),
            found: Found::Unknown {
                word: tree.key(*at).to_string(),
                nearest: TextureWord::nearest(tree.key(*at)),
            },
        })
        .collect()
}

pub fn foreign<H: Host>(
    intent: &Intent<'_>,
    has_role: impl Fn(&str) -> bool,
    line_of: impl Fn(usize) -> usize,
) -> Vec<Report<H>> {
    let tree = &intent.tree;
    let worn = intent
        .wears()
        .flat_map(|w| tree.entries(w))
        .map(|(_, at)| at);
    let named = intent
        .components
        .iter()
        .flat_map(|c| &c.roles)
        .chain(intent.materials.iter().flat_map(|m| &m.roles))
        .copied()
        .chain(worn);
    let foreign =
        named.filter(|at| TextureWord::of_key(tree.key(*at)).is_some() && !has_role(tree.key(*at)));
    foreign
        .map(|at| Report {
            line: line_of(tree.key_span(at).from as usize),
            found: Found::Foreign {
                word: tree.key(at).to_string(),
            },
        })
        .collect()
}
