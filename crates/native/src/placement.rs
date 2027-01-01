//! Match selectors against the inventory available to the reader.
use crate::references::{Issue, Level};
use crate::scene::{self, Wears};
use crate::{layer, selection::Index};
use stave_doc::{Id, Shape};
use stave_intent::Intent;
use std::collections::{BTreeMap, BTreeSet};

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

#[derive(Default)]
pub struct Inventory {
    pub index: Index<usize>,
    pub worn: BTreeSet<String>,
    pub owned: BTreeMap<usize, BTreeMap<String, bool>>,
}

#[derive(Clone, Copy)]
enum Kind<'a> {
    Layer(&'a stave_intent::Layer),
    Finish,
    Tear,
    Pass,
    Render,
}
impl Kind<'_> {
    fn table(self) -> &'static str {
        match self {
            Self::Layer(_) => "layer",
            Self::Finish => "finish",
            Self::Tear => "tear",
            Self::Pass => "pass",
            Self::Render => "render",
        }
    }
}

/// Return accepted layer wearers and claimed sets of exported triangles.
#[derive(Default)]
pub struct Resolved {
    pub passes: BTreeMap<Id, usize>,
    pub worn: Vec<(usize, String)>,
    pub claimed: BTreeSet<(usize, String)>,
}

pub fn check(
    it: &Intent<'_>,
    materials: &crate::materials::Materials,
    inventory: Option<&Inventory>,
    issues: &mut Vec<Issue>,
) -> Resolved {
    let mut resolved = Resolved::default();
    let t = &it.tree;
    let mut incomplete = false;
    let mut used = BTreeSet::new();
    let mut wears = BTreeMap::new();
    if !it.layers.is_empty() {
        wears = scene::worn(it, materials);
        let blended = crate::materials::blends(it, materials);
        for l in &it.layers {
            if let Some(material) = l.material.and_then(|id| it.string(id)) {
                if l.vertices.is_none() {
                    used.insert(material.clone());
                }
                if let Some(at) = l.opacity {
                    let blends = blended.contains(material.as_ref());
                    if let Err(why) = layer::opacity(it, at, &material, blends) {
                        let mut issue =
                            Issue::new(it, at, if blends { "LAYER001" } else { "OPACITY001" }, why);
                        issue.span = t.span(at);
                        issues.push(issue);
                    }
                }
            }
        }
    }
    if let Some(inv) = inventory
        && !inv.worn.is_empty()
    {
        // A part or piece that names the material is reported where it does.
        let parts = it.components.iter().filter_map(|p| p.material);
        let stated = parts.chain(it.pieces.iter().filter_map(|p| p.material));
        let stated: BTreeSet<_> = stated.filter_map(|id| it.string(id)).collect();
        for name in scene::reading(it, materials) {
            if inv.worn.contains(name)
                && !stated.contains(name)
                && let Err(why) = scene::wear(
                    name,
                    false,
                    Wears {
                        reads_scene: true,
                        ..Wears::default()
                    },
                )
            {
                let why = format!("An exported run {why}");
                issues.push(Issue::new(it, materials[name].table, "LAYER001", why));
            }
        }
    }
    let tables = it
        .layers
        .iter()
        .map(|l| (Kind::Layer(l), l.table, l.on))
        .chain(
            it.finishes
                .iter()
                .map(|&at| (Kind::Finish, at, t.get(at, "on"))),
        )
        .chain(it.tears.iter().map(|&at| (Kind::Tear, at, t.get(at, "on"))))
        .chain(it.passes.iter().map(|p| (Kind::Pass, p.table, p.runs)))
        .chain(
            it.renders
                .iter()
                .filter(|r| r.draws.is_some())
                .map(|r| (Kind::Render, r.table, r.draws)),
        );
    for (kind, table, on) in tables {
        if let Kind::Layer(l) = kind
            && let Err((id, why)) = layer::geometry(it, l)
        {
            let mut issue = Issue::new(it, id, "LAYER001", why);
            issue.span = t.span(id);
            issues.push(issue);
            continue;
        }
        if let Kind::Layer(l) = kind
            && let Some(at) = l.material
            && let Some(material) = it.string(at)
            && let Some(&worn) = wears.get(material.as_ref())
        {
            let worn = Wears {
                at_both: worn.at_both && l.vertices.is_some(),
                ..worn
            };
            if let Err(why) = scene::wear(&material, l.after.is_some(), worn) {
                let why = format!("[layer.{}] {why}", it.key(table));
                let mut issue = Issue::new(it, at, "LAYER001", why);
                issue.span = t.span(at);
                issues.push(issue);
                continue;
            }
        }
        if matches!(kind, Kind::Finish) {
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
        if matches!(kind, Kind::Tear)
            && let Err((id, why)) = crate::tear::read(it, table)
        {
            let mut issue = Issue::new(it, id, "TEAR001", why);
            if id != table {
                issue.span = t.span(id);
            }
            issues.push(issue);
        }
        let (at, names) = match on {
            Some(at) if matches!(kind, Kind::Pass) => {
                let Ok(name) = crate::resources::run_target(it, at) else {
                    continue;
                };
                (at, vec![name])
            }
            Some(at) => {
                let Some(names) = names(it, at) else { continue };
                (at, names)
            }
            None if matches!(kind, Kind::Finish) => (table, vec!["*".into()]),
            None => continue,
        };
        let Some(inv) = inventory else {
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
            let selected = inv.index.targets(&name);
            let mut code = "ON001";
            let checked = match kind {
                Kind::Render => drawing.add(&name, selected.into_iter().map(|(i, _)| i)),
                Kind::Pass => pass_target(&name, selected.into_iter()).map(|(part, _)| {
                    resolved.passes.insert(table, part);
                }),
                Kind::Layer(l) => layer(&name, selected).and_then(|(part, run)| {
                    let Some(material) = l.material.and_then(|id| it.string(id)) else {
                        return Ok(());
                    };
                    code = "LAYER001";
                    let label = it.key(table);
                    let own = inv.owned.get(&part).and_then(|m| m.get(label)).copied();
                    if own.is_some() {
                        resolved.claimed.insert((part, label.to_owned()));
                    }
                    layer::surface(
                        &name,
                        run.is_some(),
                        l.vertices.is_some(),
                        own,
                        &material,
                        || used.contains(&material) || inv.worn.contains(material.as_ref()),
                    )
                    .map(|_| resolved.worn.push((part, material.into_owned())))
                }),
                Kind::Finish | Kind::Tear => cardinality(&name, selected.len(), false),
            };
            if let Err(why) = checked {
                let mut issue = Issue::new(
                    it,
                    id,
                    code,
                    format!("[{}.{}] {why}", kind.table(), it.key(table)),
                );
                if on.is_some() {
                    issue.span = t.span(id);
                }
                issues.push(issue)
            }
        }
    }
    resolved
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
