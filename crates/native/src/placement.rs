//! Match selectors against the inventory available to the reader.
use crate::references::{Issue, Level};
use stave_doc::{Id, Shape};
use stave_intent::Intent;
use stave_piece_names::{PartRef, Reference};

/// Parse one authored spelling once for all candidate parts.
pub struct Selector<'s> {
    on: &'s str,
    reference: Reference<'s>,
}
impl<'s> Selector<'s> {
    pub fn new(on: &'s str) -> Self {
        Self {
            on,
            reference: Reference::of(on),
        }
    }
    fn whole(&self, part: PartRef<'_>) -> bool {
        part.is(self.on) || self.reference.whole(part)
    }

    pub fn runs<'a>(
        &'a self,
        part: PartRef<'a>,
        runs: impl Iterator<Item = Option<&'a str>> + 'a,
    ) -> impl Iterator<Item = usize> + 'a {
        let whole = self.whole(part);
        runs.enumerate().filter_map(move |(i, label)| {
            (whole || label.is_some_and(|label| self.reference.selects(part, label))).then_some(i)
        })
    }

    /// The outer option denotes a match. A match with no run covers the whole part.
    pub fn select<'a>(
        &self,
        part: PartRef<'_>,
        runs: impl Iterator<Item = Option<&'a str>>,
    ) -> Option<Option<usize>> {
        if self.whole(part) {
            return Some(None);
        }
        runs.enumerate().find_map(|(i, name)| {
            name.filter(|label| self.reference.selects(part, label))
                .map(|_| Some(i))
        })
    }
}

pub fn names(it: &Intent<'_>, at: Id) -> Option<Vec<String>> {
    let tree = &it.tree;
    let name = |id| it.string(id).map(|s| s.into_owned());
    match tree.shape(at) {
        Shape::String => name(at).map(|s| vec![s]),
        Shape::Array if tree.len(at) > 0 => tree.children(at).map(name).collect(),
        _ => None,
    }
}

fn cardinality(on: &str, count: usize, single: bool) -> Result<(), String> {
    match count {
        0 => Err(format!("is on `{on}`, which names no part or piece")),
        1 => Ok(()),
        _ if single => Err(format!("is on `{on}`, which names {count} parts or pieces")),
        _ => Ok(()),
    }
}
pub fn required<T>(on: &str, matched: Vec<T>) -> Result<Vec<T>, String> {
    cardinality(on, matched.len(), false)?;
    Ok(matched)
}

pub fn layer<T>(on: &str, mut matched: Vec<T>) -> Result<T, String> {
    cardinality(on, matched.len(), true)?;
    Ok(matched.swap_remove(0))
}

pub fn slider(it: &Intent<'_>, key: &str, name: &str) -> Result<(), String> {
    if it.declares_value(name) {
        return Ok(());
    }
    Err(format!(
        "`{key}` names `{name}`, which no [slider.{}] declares",
        stave_doc::toml_key(name)
    ))
}

/// Evidence from a single exported component, before any renderer-specific placement.
pub struct Part<'a> {
    pub key: Option<String>,
    pub number: u32,
    pub pieces: Vec<std::borrow::Cow<'a, str>>,
}

pub fn check(it: &Intent<'_>, parts: Option<&[Part<'_>]>, issues: &mut Vec<Issue>) {
    let t = &it.tree;
    let mut incomplete = false;
    let tables = it
        .layers
        .iter()
        .map(|l| ("layer", l.table, l.on))
        .chain(
            it.finishes
                .iter()
                .map(|&at| ("finish", at, t.get(at, "on"))),
        )
        .chain(it.tears.iter().map(|&at| ("tear", at, t.get(at, "on"))))
        .chain(it.passes.iter().map(|p| ("pass", p.table, p.runs)))
        .chain(
            it.renders
                .iter()
                .filter(|r| r.draws.is_some())
                .map(|r| ("render", r.table, r.draws)),
        );
    for (kind, table, on) in tables {
        if kind == "finish" {
            for key in ["strength", "mirror"] {
                if let Some(at) = t.get(table, key)
                    && let Some(name) = it.string(at)
                    && let Err(why) = slider(it, key, &name)
                {
                    let mut issue = Issue::new(it, at, "FINISH001", why);
                    issue.span = t.span(at);
                    issues.push(issue);
                }
            }
        }
        if kind == "tear"
            && let Err((id, why)) = crate::tear::read(it, table)
        {
            let mut issue = Issue::new(it, id, "TEAR001", why);
            if id != table {
                issue.span = t.span(id);
            }
            issues.push(issue);
        }
        let (at, names) = match on {
            Some(at) if kind == "pass" => {
                let Ok(name) = crate::resources::run_target(it, at) else {
                    continue;
                };
                (at, vec![name])
            }
            Some(at) => {
                let Some(names) = names(it, at) else { continue };
                (at, names)
            }
            None if kind == "finish" => (table, vec!["*".into()]),
            None => continue,
        };
        let Some(parts) = parts else {
            if !incomplete {
                let mut issue = Issue::new(
                    it,
                    at,
                    "placement",
                    "No component inventory to resolve placement targets.".into(),
                );
                issue.level = Level::Unknown;
                issues.push(issue);
                incomplete = true;
            }
            continue;
        };
        let mut ids = t.children(at);
        let mut drawing = Drawing::default();
        for name in names {
            let id = if on.is_some() {
                ids.next().unwrap_or(at)
            } else {
                at
            };
            let selector = Selector::new(&name);
            let single = kind == "layer";
            let mut selected = parts.iter().enumerate().filter_map(|(i, p)| {
                selector
                    .select(
                        PartRef::numbered(p.key.as_deref(), p.number),
                        p.pieces.iter().map(|s| Some(s.as_ref())),
                    )
                    .map(|_| i)
            });
            let checked = match kind {
                "render" => drawing.add(&name, selected),
                "pass" => pass_target(&name, &mut selected).map(|_| ()),
                _ => cardinality(
                    &name,
                    if single {
                        selected.count()
                    } else {
                        usize::from(selected.next().is_some())
                    },
                    single,
                ),
            };
            if let Err(why) = checked {
                let mut issue =
                    Issue::new(it, id, "ON001", format!("[{kind}.{}] {why}", it.key(table)));
                if on.is_some() {
                    issue.span = t.span(id);
                }
                issues.push(issue)
            }
        }
    }
}

pub fn pass_target<T>(name: &str, mut matches: impl Iterator<Item = T>) -> Result<T, String> {
    matches
        .next()
        .ok_or_else(|| format!("`runs` names `{name}`, which no piece of the mod is"))
}

/// A drawing can collect several selectors but only one part supplies its runs.
#[derive(Default)]
pub struct Drawing<T = usize> {
    first: Option<T>,
    mixed: bool,
}
impl<T: PartialEq> Drawing<T> {
    pub fn add(&mut self, name: &str, mut parts: impl Iterator<Item = T>) -> Result<(), String> {
        let Some(part) = parts.next() else {
            return Err(format!("names `{name}`, which no piece of the mod is"));
        };
        let different = self.first.as_ref().is_some_and(|first| *first != part);
        let first = self.first.get_or_insert(part);
        if !self.mixed && (different || parts.any(|part| *first != part)) {
            self.mixed = true;
            return Err(
                "names pieces of more than one part, where only the first part's are drawn into it"
                    .into(),
            );
        }
        Ok(())
    }
    pub fn first(&self) -> Option<&T> {
        self.first.as_ref()
    }
}
