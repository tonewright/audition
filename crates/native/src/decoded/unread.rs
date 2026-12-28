// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use stave_doc::{FaultKind, Id, Made, Tree};
use stave_intent::Intent;
use stave_schema::Fault;

use super::{Found, Host, Report};

const MAX_DIAGNOSTIC_EXCERPT_CHARS: usize = 60;

pub fn of<H: Host>(
    text: &str,
    intent: &Intent<'_>,
    line_of: impl Fn(usize) -> usize,
) -> Vec<Report<H>> {
    let tree = &intent.tree;
    let mut out = Vec::with_capacity(intent.unread.len() + tree.faults().len());
    for u in &intent.unread {
        let line = line_of(tree.key_span(*u).from as usize);
        let fault = match headed(tree, *u) {
            Some(name) => Fault::UnknownHeader { line, name },
            None => Fault::UnknownKey {
                line,
                header: tree.parent(*u).map(|p| tree.dotted(p)).unwrap_or_default(),
                key: tree.key(*u).to_string(),
            },
        };
        out.push(Report {
            line,
            found: Found::Fault(fault),
        });
    }
    for fault in tree.faults() {
        let said: String = fault
            .span
            .of(text)
            .chars()
            .take(MAX_DIAGNOSTIC_EXCERPT_CHARS)
            .collect();
        let what = match fault.kind {
            FaultKind::KeyTwice => format!("`{said}` is stated twice here, and the first is read"),
            FaultKind::TableTwice => format!("[{said}] is stated twice"),
            FaultKind::NotATable => format!("`{said}` holds a value, and is used here as a table"),
            FaultKind::BadValue => format!("`{said}` is not a value TOML reads"),
            FaultKind::BadKey => format!("`{said}` is not a key TOML reads"),
            FaultKind::Stray => String::from("this line is not a key, a table or a comment"),
        };
        out.push(Report {
            line: line_of(fault.span.from as usize),
            found: Found::Toml { what },
        });
    }
    out
}

fn headed(tree: &Tree<'_>, at: Id) -> Option<String> {
    match (tree.is_table(at), tree.made(at)) {
        (true, Made::Header) => Some(tree.dotted(at)),
        (true, Made::Implicit) => tree.children(at).find_map(|c| headed(tree, c)),
        _ => None,
    }
}
