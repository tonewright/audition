//! Reference resolution shared by folder checks and hosts with decoded inventories.
use crate::{Pieces, selects, visibility_conflicts};
use stave_doc::{Id, Span};
use stave_intent::Intent;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Advice,
    Unknown,
}

/// Effect on the resolved declaration, independent of host wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    None,
    Ignored,
    EndOfChain,
}

/// The table or value a host can attach to its source map, and the precise author span.
#[derive(Debug)]
pub struct Issue {
    pub at: Id,
    pub span: Span,
    pub level: Level,
    pub effect: Effect,
    pub code: &'static str,
    pub message: String,
    pub related: Vec<Issue>,
    pub suggestion: Option<String>,
}

impl Issue {
    pub(crate) fn new(it: &Intent<'_>, at: Id, code: &'static str, message: String) -> Self {
        Self {
            at,
            span: it.tree.key_span(at),
            level: Level::Error,
            effect: Effect::None,
            code,
            message,
            related: Vec::new(),
            suggestion: None,
        }
    }

    pub(crate) fn ignored(mut self) -> Self {
        self.effect = Effect::Ignored;
        self
    }

    pub(crate) fn advice(mut self) -> Self {
        self.level = Level::Advice;
        self
    }
}

/// Prefer the sole drawing mesh, then the only mesh. With several drawing meshes,
/// a single explicit mesh declaration can disambiguate an older description.
pub fn default_mesh<'a>(
    it: &Intent<'_>,
    candidates: impl Iterator<Item = (&'a str, bool)>,
) -> Option<&'a str> {
    let mut candidates = candidates.peekable();
    let first = candidates.next()?;
    if candidates.peek().is_none() {
        return Some(first.0);
    }
    let mut draws = std::iter::once(first)
        .chain(candidates)
        .filter(|(_, draws)| *draws)
        .map(|(key, _)| key);
    let first = draws.next()?;
    let Some(second) = draws.next() else {
        return Some(first);
    };
    let declared: BTreeSet<_> = it.meshes.iter().map(|m| it.key(m.table)).collect();
    let mut matching = [first, second]
        .into_iter()
        .chain(draws)
        .filter(|key| declared.contains(key));
    let one = matching.next()?;
    matching.next().is_none().then_some(one)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Component,
    Piece,
}

/// Bind every wear site. A name shared with a part always dresses the part.
/// Unknown targets remain unbound and are reported at each use.
pub fn pieces<'a, N: std::borrow::Borrow<str> + std::hash::Hash + Eq + Clone>(
    it: &'a Intent<'_>,
    active: &BTreeMap<Id, i32>,
    inventory: Option<&Pieces<N>>,
    has_part: impl Fn(&str) -> bool,
    issues: &mut Vec<Issue>,
) -> BTreeMap<&'a str, Target> {
    let tree = &it.tree;
    let mut targets = BTreeMap::new();
    let mut shown = Vec::new();
    for o in &it.options {
        let by = it.key(o.table);
        for id in o
            .content
            .iter()
            .filter(|ch| active.contains_key(&ch.table))
            .filter_map(|ch| ch.show)
            .flat_map(|show| tree.children(show))
        {
            let Some(name) = it.string(id) else { continue };
            if inventory.is_some_and(|p| !p.known(&name)) {
                let mut issue = Issue::new(
                    it,
                    id,
                    "PIECE002",
                    format!("{by} shows `{name}`, and no piece is called that"),
                );
                issue.span = tree.span(id);
                issues.push(issue);
            }
            shown.push((name, by));
        }
    }
    for (p, option) in
        visibility_conflicts(it, shown.iter().map(|(name, opt)| (name.as_ref(), *opt)))
    {
        let name = it.key(p.table);
        issues.push(
            Issue::new(
                it,
                p.table,
                "PIECE003",
                format!(
                    "[piece.{name}] has a `when` and {option} shows it: its condition has one home"
                ),
            )
            .advice(),
        );
    }
    let Some(inventory) = inventory else {
        if let Some(at) = it
            .pieces
            .first()
            .map(|p| p.table)
            .or_else(|| it.wears().next())
            .or_else(|| {
                it.options
                    .iter()
                    .flat_map(|o| &o.content)
                    .find_map(|c| c.show)
            })
        {
            let mut issue = Issue::new(
                it,
                at,
                "pieces",
                "No component inventory to resolve piece references.".into(),
            );
            issue.level = Level::Unknown;
            issues.push(issue);
        }
        return targets;
    };
    for (at, by) in wears(it, active) {
        let name = it.key(at);
        let part = has_part(name);
        let piece = inventory.known(name);
        let target = match (part, piece) {
            (false, false) => {
                issues.push(Issue::new(
                    it,
                    at,
                    "WEAR001",
                    format!("{by} dresses `{name}`, and no component or piece is called that"),
                ));
                continue;
            }
            (false, true) => Target::Piece,
            (true, _) => Target::Component,
        };
        if targets.insert(name, target).is_none() && part && piece {
            issues.push(
                Issue::new(
                    it,
                    at,
                    "WEAR002",
                    format!("`wear.{name}` names a part and a piece, and dresses the part"),
                )
                .advice(),
            );
        }
    }
    for p in &it.pieces {
        let name = it.key(p.table);
        if !inventory.known(name) && !selects(name, &has_part) {
            issues.push(Issue::new(
                it,
                p.table,
                "PIECE001",
                format!("[piece.{name}] names no piece"),
            ));
        }
    }
    targets
}

pub(crate) enum By<'a> {
    Option(&'a str),
    Rule(usize),
}
impl std::fmt::Display for By<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Option(key) => f.write_str(key),
            Self::Rule(n) => write!(f, "[[rule]] {n}"),
        }
    }
}

pub(crate) fn wears<'a>(
    it: &'a Intent<'_>,
    active: &'a BTreeMap<Id, i32>,
) -> impl Iterator<Item = (Id, By<'a>)> {
    let options = it.options.iter().flat_map(move |o| {
        o.content
            .iter()
            .filter(|c| active.contains_key(&c.table))
            .flat_map(|c| &c.wear)
            .map(move |&id| (id, By::Option(it.key(o.table))))
    });
    options.chain(
        it.rules
            .iter()
            .enumerate()
            .flat_map(|(i, r)| r.wear.iter().map(move |&id| (id, By::Rule(i + 1)))),
    )
}

/// Validate claims against the original mesh namespace, before the host
/// creates any synthetic removal meshes.
pub fn underlayer(
    it: &Intent<'_>,
    claim: &stave_intent::Claim,
    exported: impl FnOnce(&str) -> bool,
) -> Result<(), Issue> {
    let Some(at) = claim.underlayer else {
        return Ok(());
    };
    let key = it.key(claim.table);
    let why = if claim.mesh.is_some() || claim.replaces.is_some() {
        format!("[remove.{key}] names an underlayer and a mesh: it is one or the other")
    } else if exported(key) {
        format!("[remove.{key}] names an underlayer and its export has a mesh called {key}")
    } else {
        return Ok(());
    };
    Err(Issue::new(it, at, "REMOVE001", why))
}
/// Check the mesh namespace, including explicit assignments, the default
/// removal target and names recorded by the host for generated underlayers.
pub fn meshes(
    it: &Intent<'_>,
    names: Option<&BTreeSet<&str>>,
    only: Option<&str>,
    issues: &mut Vec<Issue>,
) {
    let tree = &it.tree;
    let mut suggested = BTreeMap::new();
    let mut check = |at: Id, id: Option<Id>, name: &str| {
        if names.is_some_and(|set| set.contains(name)) {
            return;
        }
        let mut issue = Issue::new(
            it,
            at,
            "REF004",
            format!("[mesh.{name}] names a mesh its export does not have"),
        );
        if let Some(value) = id {
            issue.span = tree.span(value);
            issue.message = format!("Unknown mesh {name:?}.");
        }
        if let Some(set) = names {
            issue.suggestion = suggested
                .entry(name.to_owned())
                .or_insert_with(|| {
                    stave_schema::correction(name, set.iter().copied()).map(str::to_owned)
                })
                .clone();
        } else {
            issue.level = Level::Unknown
        }
        issues.push(issue);
    };
    for m in &it.meshes {
        check(m.table, None, it.key(m.table))
    }
    for a in &it.adjusts {
        if let Some(id) = a.mesh
            && let Some(s) = it.string(id)
        {
            check(a.table, Some(id), &s)
        }
    }
    for &id in it
        .options
        .iter()
        .flat_map(|o| &o.stated)
        .chain(it.looks.iter().flat_map(|l| &l.stated))
        .filter(|&&id| tree.key(id) == "drawn")
    {
        for (at, name) in it.listed(id) {
            check(at, Some(at), &name)
        }
    }
    for p in &it.components {
        if let Some(id) = p.mesh
            && let Some(name) = it.string(id)
        {
            check(p.table, Some(id), &name)
        }
    }
    for r in it.removes.iter().filter(|r| r.underlayer.is_none()) {
        let mesh = r.mesh.and_then(|id| it.string(id));
        if names.is_none() && mesh.is_none() {
            continue;
        }
        if names.is_some_and(|names| {
            mesh.as_deref()
                .or(only)
                .is_some_and(|name| names.contains(name))
        }) {
            continue;
        }
        let key = it.key(r.table);
        let mut issue = Issue::new(
            it,
            r.table,
            "REF004",
            format!("[remove.{key}] names no mesh its export has"),
        );
        if let Some(id) = r.mesh {
            issue.span = tree.span(id)
        }
        if names.is_none() {
            issue.level = Level::Unknown
        }
        issues.push(issue);
    }
}
