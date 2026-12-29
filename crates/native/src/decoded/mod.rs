// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Preflight for hosts that already own a native reader, typed game data and I/O.
mod assets;
pub use assets::Bindings;
mod check;
pub use check::{Check, render, rig};
mod names;
mod report;
mod unread;
mod words;
pub use names::doubted;
pub use report::{Found, Host, KeptOff, Report};
pub use words::foreign;

use crate::runtime::{Evidence, Issue};
use stave_intent::Intent;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// This check requires only a current description, even if its export is missing.
pub fn identity<H: Host>(
    intent: &Intent<'_>,
    line: impl FnOnce(usize) -> usize,
) -> Option<Report<H>> {
    let span = crate::missing_id(intent)?;
    Some(Report {
        line: line(span.from as usize),
        found: Found::Doubt {
            what: format!("{}: {}", crate::ID_CODE, crate::ID_MESSAGE),
        },
    })
}

pub fn passed<H: Host>(intent: &Intent<'_>, line: impl Fn(usize) -> usize) -> Vec<Report<H>> {
    let mut out = unread::of(intent.tree.source(), intent, &line);
    out.extend(words::ahead(intent, line));
    out
}

/// The first condition variable that has no producer in this plan.
pub fn unbound<'a>(
    writes: impl Iterator<Item = &'a str>,
    reads: impl Iterator<Item = &'a str>,
    external: &str,
) -> Option<&'a str> {
    let held: BTreeSet<_> = writes.map(str::to_ascii_lowercase).collect();
    reads
        .into_iter()
        .find(|v| *v != external && !held.contains(&v.to_ascii_lowercase()))
}

/// Locate unresolved layer draws in the original export. Never apply an
/// offset from the host's rewritten text to a different source record.
pub fn unclaimed_layers<'a, H: Host>(
    plan: &crate::geometry::Plan,
    export: &str,
    orphans: impl Iterator<Item = &'a crate::layer::Orphan>,
) -> Vec<Report<H>> {
    let lines = std::cell::LazyCell::new(|| stave_doc::Lines::of(export));
    orphans
        .map(|orphan| {
            let what = orphan.message();
            match plan.layers.get(&orphan.0) {
                Some(at) => Report {
                    line: lines.at(at.from as usize) as usize + 1,
                    found: Found::Export {
                        code: crate::layer::Orphan::CODE,
                        what,
                    },
                },
                None => Report {
                    line: 1,
                    found: Found::UncheckedExport {
                        check: "layer_location",
                        what: format!("Cannot locate the corresponding export row. {what}"),
                    },
                },
            }
        })
        .collect()
}

pub fn finish<H: Host>(mut out: Vec<Report<H>>) -> Vec<Report<H>> {
    out.sort_by_key(|r| r.line);
    let mut seen = BTreeSet::new();
    let mut last = None;
    out.retain(|r| {
        if last != Some(r.line) {
            seen.clear();
            last = Some(r.line)
        }
        seen.insert(r.found.to_string())
    });
    out
}

fn runtime<H: Host>(
    intent: &Intent<'_>,
    export: &str,
    mut facts: Evidence,
    lints: bool,
    locations: impl FnOnce(&mut Evidence),
    line: impl Fn(usize) -> usize,
) -> Vec<Report<H>> {
    let review = facts.review(&crate::fingerprint(intent.tree.source(), export), lints);
    let mut out = Vec::new();
    for (section, why) in review.skipped {
        out.push(Report {
            line: 1,
            found: Found::Unresolved {
                what: format!("Could not check {section}: {why}"),
            },
        });
    }
    if review.issues.iter().any(|issue| {
        matches!(
            issue,
            Issue::Plan(
                crate::plan::Finding::RunNeverLive { .. }
                    | crate::plan::Finding::SheetsNeverLive { .. }
                    | crate::plan::Finding::SheetsOnNothing { .. }
                    | crate::plan::Finding::ConditionNamesNothing { .. }
            )
        )
    }) {
        locations(&mut facts);
    }
    let sites = crate::runtime::Locations::new(&facts, intent, &review.issues);
    for issue in review.issues {
        let offset = sites.offset(&issue).unwrap_or_default();
        if !intent.tree.source().is_char_boundary(offset) {
            out.push(Report {
                line: 1,
                found: Found::Unresolved {
                    what: "Invalid runtime source offset.".into(),
                },
            });
            continue;
        }
        let primary = line(offset);
        let related = sites.related(&issue);
        let found = match issue {
            Issue::Plan(f) => Found::Lint(f),
            Issue::Observed(what) => Found::Levels { what },
            Issue::Pull { slider, why } => Found::Unpulled { slider, why },
            Issue::Texture { object, word } => {
                let mut related: Vec<_> = related
                    .iter()
                    .map(|&offset| line(offset))
                    .filter(|&n| n != primary)
                    .collect();
                related.dedup();
                Found::Unworded {
                    word,
                    object,
                    related,
                }
            }
        };
        out.push(Report {
            line: primary,
            found,
        });
    }
    out
}

pub fn object<H: Host>(
    stated: Option<String>,
    known: impl Fn(&str) -> bool,
    named: Option<&str>,
    weapon: impl Fn(&str) -> bool,
    armed: impl Fn(&str, &str) -> bool,
) -> Option<Found<H>> {
    let stated = stated?;
    if !known(&stated) {
        return Some(Found::Object { name: stated });
    }
    let named = named.filter(|n| *n != stated)?;
    let armed = armed(&stated, named);
    if !armed && weapon(named) {
        return None;
    }
    Some(Found::ObjectMoved {
        stated,
        named: named.to_string(),
        armed,
    })
}

pub enum FaceKey {
    Bound,
    Lacks,
    Outside,
    Unmade,
}
pub fn expression(
    key: FaceKey,
    object: &str,
    known: bool,
    tongue: impl FnOnce() -> bool,
    regions: impl FnOnce() -> Vec<String>,
) -> Option<KeptOff> {
    match key {
        FaceKey::Lacks => Some(KeptOff::Lacking {
            object: object.to_string(),
        }),
        FaceKey::Outside => Some(KeptOff::Regionless { starts: regions() }),
        FaceKey::Unmade if known && !tongue() => Some(KeptOff::Tongue),
        _ => None,
    }
}

pub fn unheld<'a>(
    keys: impl Iterator<Item = &'a str>,
    held: impl Fn(&str) -> bool,
) -> impl Iterator<Item = &'a str> {
    keys.collect::<BTreeSet<_>>()
        .into_iter()
        .filter(move |key| !held(key))
}

/// Only a single file supplying both shader stages needs an implicit vertex stage.
pub fn vertex<'a>(
    vertex: Option<&'a Path>,
    pixel: Option<&Path>,
    error: impl FnOnce(&Path) -> Option<String>,
) -> Option<(&'a Path, String)> {
    let file = vertex.filter(|file| Some(*file) == pixel)?;
    Some((file, error(file)?))
}

#[derive(Default)]
pub struct Files(HashMap<String, Option<u64>>);
pub enum ReadError<R> {
    Refused(R),
    Io(std::io::Error),
}
enum Probe<R> {
    Missing,
    Empty,
    Refused(R),
    Io(std::io::Error),
}

fn file_issue<H: Host>(path: &str, empty: bool) -> Found<H> {
    let (code, what) = crate::file_diagnostic(path, empty);
    Found::Export { code, what }
}

impl Files {
    // None marks a failure that was already reported by a previous use.
    fn probe<R>(
        &mut self,
        path: &str,
        stat: impl FnOnce() -> Result<Option<u64>, ReadError<R>>,
    ) -> Result<Option<u64>, Probe<R>> {
        if let Some(size) = self.0.get(path) {
            return Ok(*size);
        }
        let result = match stat() {
            Ok(Some(0)) => Err(Probe::Empty),
            Ok(None) => Err(Probe::Missing),
            Ok(size) => Ok(size),
            Err(ReadError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(Probe::Missing)
            }
            Err(ReadError::Io(e)) => Err(Probe::Io(e)),
            Err(ReadError::Refused(why)) => Err(Probe::Refused(why)),
        };
        self.0
            .insert(path.into(), result.as_ref().ok().copied().flatten());
        result
    }

    /// Review the original export with this snapshot's file cache. The caller
    /// provides usable byte lengths and additional vertex slots for its game.
    pub fn export<H: Host>(
        &mut self,
        plan: &crate::geometry::Plan,
        export: &str,
        vertex: impl Fn(&str) -> bool,
        mut stat: impl FnMut(&str) -> Result<Option<u64>, ReadError<H::Refused>>,
    ) -> Vec<Report<H>> {
        use crate::geometry::Kind;
        let lines = std::cell::LazyCell::new(|| stave_doc::Lines::of(export));
        let line = |at: stave_doc::Span| lines.at(at.from as usize) as usize + 1;
        let mut out = Vec::new();
        let mut problems = std::collections::BTreeMap::<String, (Found<H>, Vec<usize>)>::new();
        plan.review(
            |path, at| {
                let found = match self.probe(path, || stat(path)) {
                    Ok(Some(bytes)) => return Some(bytes),
                    Ok(None) => {
                        if let Some((_, sites)) = problems.get_mut(path) {
                            sites.push(line(at));
                        }
                        return None;
                    }
                    Err(Probe::Missing) => file_issue(path, false),
                    Err(Probe::Empty) => file_issue(path, true),
                    Err(Probe::Refused(why)) => Found::Export {
                        code: "PATH001",
                        what: format!("{path} is not read: {why}"),
                    },
                    Err(Probe::Io(e)) => Found::UncheckedExport {
                        check: "file",
                        what: format!("Cannot inspect {path:?} ({e})."),
                    },
                };
                problems.insert(path.to_owned(), (found, vec![line(at)]));
                None
            },
            vertex,
            |issue| {
                let code = issue.code;
                let what = issue.message;
                let found = match issue.kind {
                    Kind::Unchecked => Found::UncheckedExport { check: code, what },
                    Kind::Warning => Found::ExportWarning { code, what },
                    Kind::Error | Kind::WrongSize { .. } => Found::Export { code, what },
                };
                out.push(Report {
                    line: line(issue.at),
                    found,
                });
            },
        );
        for (mut found, mut sites) in problems.into_values() {
            sites.sort_unstable();
            sites.dedup();
            if sites.len() > 1
                && let Found::Export { what, .. } | Found::UncheckedExport { what, .. } = &mut found
            {
                let related = sites[1..]
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                what.push_str(&format!(" Also referenced on {related}."));
            }
            out.push(Report {
                line: sites[0],
                found,
            });
        }
        out
    }

    pub fn inspect<H: Host>(
        &mut self,
        path: &str,
        layout: Option<(u32, u32)>,
        stat: impl FnOnce() -> Result<Option<u64>, ReadError<H::Refused>>,
    ) -> Option<Found<H>> {
        use crate::FileProblem;
        let size = match self.probe(path, stat) {
            Ok(Some(bytes)) => Some(bytes),
            Ok(None) => return None,
            Err(Probe::Missing) => None,
            Err(Probe::Empty) => Some(0),
            Err(Probe::Refused(why)) => {
                return Some(Found::Refused {
                    path: path.into(),
                    why,
                });
            }
            Err(Probe::Io(e)) => {
                return Some(Found::Unresolved {
                    what: format!("{path} cannot be checked: {e}"),
                });
            }
        };
        Some(match crate::file_problem(size, layout)? {
            FileProblem::Missing => Found::Missing { path: path.into() },
            FileProblem::Empty => Found::Empty { path: path.into() },
            FileProblem::Size {
                bytes,
                vertices,
                stride,
            } => Found::Size {
                path: path.into(),
                bytes,
                vertices,
                stride,
            },
        })
    }
}
pub fn tested(text: &str, name: &str) -> Option<usize> {
    let (text, name) = (text.to_ascii_lowercase(), name.to_ascii_lowercase());
    let word = |c: Option<char>| {
        c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '\\' | '$'))
    };
    let line = |at: usize| &text[text[..at].rfind('\n').map_or(0, |n| n + 1)..];
    let hits: Vec<usize> = text
        .match_indices(&name)
        .map(|(at, _)| at)
        .filter(|&at| {
            !word(text[..at].chars().next_back()) && !word(text[at + name.len()..].chars().next())
        })
        .filter(|&at| !line(at).trim_start().starts_with('#'))
        .collect();
    hits.iter()
        .find(|&&at| line(at).trim_start().starts_with("when"))
        .or(hits.first())
        .copied()
}
